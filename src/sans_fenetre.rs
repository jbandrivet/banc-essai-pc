//! Essais sans fenêtre : carte graphique par EGL (serveur sans écran, SSH) et rapport complet.

use crate::chauffe::{self, Echantillon};
use crate::gpu::{self, Chrono, Gpu, InfoGl, Res2d, Res3d};
use crate::gpu_extreme::{self, Extreme, ResResol, RESOLUTIONS};
use crate::rapport::{Donnees, Essai};
use crate::{cpu, disque, infos, memoire, reseau};
use eframe::glow;
use glutin::api::egl::{context::PossiblyCurrentContext, device::Device, display::Display};
use glutin::config::{ConfigSurfaceTypes, ConfigTemplateBuilder};
use glutin::context::{ContextApi, ContextAttributesBuilder, Version};
use glutin::prelude::*;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// Contexte OpenGL sans fenêtre ; à garder vivant tant qu'on dessine.
pub struct Egl {
    _ctx: PossiblyCurrentContext,
    pub gl: glow::Context,
    pub info: InfoGl,
}

/// Ouvre la meilleure carte graphique disponible (une vraie carte plutôt que le rendu logiciel).
pub fn ouvrir() -> Result<Egl, String> {
    let mut vus = Vec::new();
    let mut logiciel = None;
    for dev in Device::query_devices().map_err(|e| format!("EGL indisponible : {e}"))? {
        let Ok(display) = (unsafe { Display::with_device(&dev, None) }) else { continue };
        let modele = ConfigTemplateBuilder::new().with_surface_type(ConfigSurfaceTypes::empty()).build();
        let Some(config) = (unsafe { display.find_configs(modele) }).ok().and_then(|mut c| c.next()) else { continue };
        let attrs = ContextAttributesBuilder::new().with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3)))).build(None);
        let Ok(ctx) = (unsafe { display.create_context(&config, &attrs) }) else { continue };
        let Ok(ctx) = ctx.make_current_surfaceless() else { continue };
        let gl = unsafe { glow::Context::from_loader_function_cstr(|s| display.get_proc_address(s)) };
        let info = gpu::info(&gl);
        vus.push(info.carte.clone());
        let egl = Egl { _ctx: ctx, gl, info };
        if egl.info.logiciel {
            logiciel.get_or_insert(egl);
            continue;
        }
        return Ok(egl);
    }
    logiciel.ok_or_else(|| format!("Aucune carte graphique utilisable sans fenêtre ({vus:?})"))
}

/// Échauffement puis mesure ; renvoie des images par seconde.
fn mesurer(dessiner: &dyn Fn(u32), echauffe: f64, duree: f64) -> f64 {
    let mut c = Chrono::default();
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < echauffe && c.par_image < 1.5 {
        let n = c.lot();
        let t = Instant::now();
        dessiner(n);
        c.compter(n, t.elapsed().as_secs_f64());
    }
    let mut m = Chrono { par_image: c.par_image, ..Default::default() };
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < duree && !(m.par_image > 1.5 && m.images >= 2) {
        let n = m.lot();
        let t = Instant::now();
        dessiner(n);
        m.compter(n, t.elapsed().as_secs_f64());
    }
    m.ips()
}

pub fn mesure_2d(g: &Gpu, gl: &glow::Context) -> Res2d {
    let sprites = mesurer(&|n| g.lot_2d(gl, n, false), 0.5, 4.0) * Gpu::n_sprites() as f64;
    let dessins = mesurer(&|n| g.lot_2d(gl, n, true), 0.3, 3.0) * Gpu::n_dessins() as f64;
    Res2d { sprites_s: sprites, dessins_s: dessins, score: gpu::points_2d(sprites, dessins) }
}

pub fn mesure_3dx(x: &Extreme, gl: &glow::Context) -> Result<Res3d, String> {
    let ips = mesurer(&|n| x.lot(gl, n), 1.0, 6.0);
    x.verifier(gl)?;
    Ok(Res3d { ips, triangles_s: ips * x.triangles_image(), score: gpu_extreme::points(ips) })
}

/// La scène extrême à chaque résolution, puis retour en 4K.
pub fn mesure_resol(x: &mut Extreme, gl: &glow::Context, dire: &dyn Fn(f32, String)) -> ResResol {
    let mut r = ResResol::default();
    for (k, (nom, l, h)) in RESOLUTIONS.iter().enumerate() {
        dire(k as f32 / RESOLUTIONS.len() as f32, format!("{nom} ({l} × {h})"));
        let m = x.redimensionner(gl, *l, *h).and_then(|()| {
            let ips = mesurer(&|n| x.lot(gl, n), 0.5, 2.5);
            x.verifier(gl).map(|()| ips)
        });
        r.noter(m);
    }
    let _ = x.redimensionner(gl, gpu_extreme::LARGEUR, gpu_extreme::HAUTEUR);
    r
}

pub fn mesure_3d(g: &Gpu, gl: &glow::Context) -> Res3d {
    let ips = mesurer(&|n| g.lot_3d(gl, n), 1.0, 6.0);
    Res3d { ips, triangles_s: ips * Gpu::n_objets() as f64 * g.triangles_objet as f64, score: gpu::points_3d(ips) }
}

/// `--gpu` : essais de la carte graphique seulement.
pub fn mesure_gpu() -> Result<(), String> {
    let egl = ouvrir()?;
    println!("Carte graphique : {} — {}", egl.info.carte, egl.info.version);
    let g = Gpu::creer(&egl.gl)?;
    let r2 = mesure_2d(&g, &egl.gl);
    println!("2D : {:.2} M images transparentes/s, {:.0} dessins séparés/s → {:.0} points", r2.sprites_s / 1e6, r2.dessins_s, r2.score);
    let r3 = mesure_3d(&g, &egl.gl);
    println!("3D : {:.1} images/s → {:.0} points", r3.ips, r3.score);
    match Extreme::creer(&egl.gl) {
        Ok(mut x) => {
            let r = mesure_3dx(&x, &egl.gl)?;
            println!("3D extrême : {:.2} images/s → {:.0} points", r.ips, r.score);
            let rs = mesure_resol(&mut x, &egl.gl, &|_, _| {});
            for (i, (nom, l, h)) in rs.ips.iter().zip(RESOLUTIONS) {
                match i {
                    Some(i) => println!("  {nom:>5} ({l} × {h}) : {i:.1} images/s"),
                    None => println!("  {nom:>5} ({l} × {h}) : impossible"),
                }
            }
            for e in &rs.erreurs {
                println!("  {e}");
            }
            println!("  {}", rs.phrase().0);
        }
        Err(e) => println!("3D extrême : {e}"),
    }
    Ok(())
}

/// `--rapport` : tous les essais sans fenêtre, puis rapport PDF (et texte à l'écran).
pub fn rapport_complet(sortie: Option<String>, dossier: Option<String>, chauffe_s: u64) -> Result<(), String> {
    let mut d = Donnees { infos: infos::collecter(), ..Default::default() };
    let stop = AtomicBool::new(false);
    let dire = |f: f32, t: String| eprint!("\r\x1b[K  {:>3.0} %  {t}", f * 100.0);
    let titre = |s: &str| eprintln!("\n{s}");

    titre("Processeur");
    d.res.cpu = cpu::essai(&dire, &stop);
    titre("Mémoire vive");
    d.res.ram = memoire::essai(&dire, &stop);
    titre("Disque");
    let dos = dossier.map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(Into::into)).unwrap_or_else(|| ".".into());
    disque::effacer_reste(&dos);
    match disque::essai(&dos, &dire, &stop) {
        Ok(r) => d.res.disque = r,
        Err(e) => d.erreurs.push((Essai::Disque, e)),
    }

    let egl = ouvrir();
    let g = match &egl {
        Ok(e) => {
            d.gl = Some(e.info.clone());
            Gpu::creer(&e.gl).map(Some)
        }
        Err(e) => Err(e.clone()),
    };
    match (&egl, &g) {
        (Ok(e), Ok(Some(g))) => {
            titre(&format!("Carte graphique 2D ({})", e.info.carte));
            d.res.g2d = Some(mesure_2d(g, &e.gl));
            titre("Carte graphique 3D");
            d.res.g3d = Some(mesure_3d(g, &e.gl));
            titre("Carte graphique 3D extrême");
            match Extreme::creer(&e.gl) {
                Ok(mut x) => {
                    match mesure_3dx(&x, &e.gl) {
                        Ok(r) => d.res.g3x = Some(r),
                        Err(err) => d.erreurs.push((Essai::G3x, err)),
                    }
                    titre("Résolutions, de 720p à 8K");
                    d.res.resol = Some(mesure_resol(&mut x, &e.gl, &dire));
                }
                Err(err) => {
                    d.erreurs.push((Essai::Resol, err.clone()));
                    d.erreurs.push((Essai::G3x, err));
                }
            }
        }
        (_, Err(err)) => {
            d.erreurs.push((Essai::G2d, err.clone()));
            d.erreurs.push((Essai::G3d, err.clone()));
            d.erreurs.push((Essai::G3x, err.clone()));
            d.erreurs.push((Essai::Resol, err.clone()));
        }
        _ => {}
    }

    titre("Connexion Internet");
    match reseau::essai(&dire, &stop) {
        Ok(r) => d.res.reseau = r,
        Err(e) => d.erreurs.push((Essai::Reseau, e)),
    }

    if chauffe_s > 0 {
        titre(&format!("Chauffe ({chauffe_s} s)"));
        let (tx, rx) = std::sync::mpsc::channel::<Echantillon>();
        let avec_gpu = matches!(g, Ok(Some(_)));
        let fil = std::thread::spawn(move || {
            let stop = AtomicBool::new(false);
            chauffe::essai(Duration::from_secs(chauffe_s), avec_gpu, &stop, &|e| {
                let _ = tx.send(e);
            });
        });
        let mut compte = (0u64, 0.0f64);
        let mut par_image = 0.02;
        loop {
            if let (Ok(e), Ok(Some(g))) = (&egl, &g) {
                let n = Chrono { par_image, ..Default::default() }.lot().min(200);
                let t0 = Instant::now();
                g.lot_3d(&e.gl, n);
                let t = t0.elapsed().as_secs_f64();
                par_image = t / n as f64;
                compte.0 += n as u64;
                compte.1 += t;
            } else {
                std::thread::sleep(Duration::from_millis(100));
            }
            let mut fini = false;
            loop {
                match rx.try_recv() {
                    Ok(mut s) => {
                        if compte.1 > 0.0 {
                            s.gpu = Some(compte.0 as f64 / compte.1);
                        }
                        compte = (0, 0.0);
                        dire((s.t / chauffe_s as f64) as f32, format!("{:.0} s{}", s.t, s.temp_cpu.map(|t| format!(", processeur {t:.0} °C")).unwrap_or_default()));
                        d.echantillons.push(s);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        fini = true;
                        break;
                    }
                }
            }
            if fini {
                break;
            }
        }
        let _ = fil.join();
        d.res.chauffe = chauffe::bilan(&d.echantillons);
    }
    eprintln!();

    println!("{}", d.texte());
    let chemin = match sortie {
        Some(s) => {
            let p = std::path::PathBuf::from(s);
            std::fs::write(&p, crate::pdf::rapport(&d)).map_err(|e| e.to_string())?;
            p
        }
        None => crate::pdf::enregistrer(&d, &std::env::current_dir().unwrap_or_else(|_| ".".into())).map_err(|e| e.to_string())?,
    };
    println!("Rapport PDF : {}", chemin.display());
    Ok(())
}
