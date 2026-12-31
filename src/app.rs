//! Fenêtre principale : onglets Essais, Verdict, Chauffe et Ordinateur.

use crate::chauffe::{self, Echantillon};
use crate::cpu::{self, ResCpu};
use crate::disque::{self, ResDisque};
use crate::gpu::{self, Chrono, Gpu, Res2d, Res3d};
use crate::gpu_extreme::{self, Extreme, ResResol, RESOLUTIONS};
use crate::infos;
use crate::memoire::{self, ResRam};
use crate::reseau::{self, ResReseau};
use crate::theme::{self, bouton, Icone, BLANC, BORD, FOND, GRIS, LIGNE_PAIRE, TEXTE};
use crate::verdict::{self, Avis};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use crate::rapport::{NOM, VERSION};
use crate::rapport::{phrase_chauffe, virgule, Donnees, Essai, Ton, ESSAIS};

impl Essai {
    fn icone(self) -> Icone {
        match self {
            Essai::Cpu => Icone::Materiel,
            Essai::Ram => Icone::Memoire,
            Essai::Disque => Icone::Disque,
            Essai::G2d | Essai::Resol => Icone::Ecran,
            Essai::G3d | Essai::G3x => Icone::Cube,
            Essai::Reseau => Icone::Reseau,
            Essai::Chauffe => Icone::Thermo,
        }
    }
    /// Durée approximative en secondes (pour l'annonce)
    fn duree(self, chauffe: u64) -> u64 {
        match self {
            Essai::Cpu => 15,
            Essai::Ram => 12,
            Essai::Disque => 20,
            Essai::G2d => 9,
            Essai::G3d => 8,
            Essai::G3x => 10,
            Essai::Resol => 20,
            Essai::Reseau => 30,
            Essai::Chauffe => chauffe,
        }
    }
}

enum Msg {
    Progres(f32, String),
    Cpu(ResCpu),
    Ram(ResRam),
    Disque(ResDisque),
    Reseau(ResReseau),
    Echantillon(Echantillon),
    Fin(Option<String>),
    /// une version plus récente est publiée sur GitHub
    MajDispo(String),
    MajFaite(String, Result<(), String>),
}

struct Travail {
    essai: Essai,
    progres: f32,
    texte: String,
    debut: Instant,
}

/// Mesure de la carte graphique, menée image après image dans la boucle de l'interface.
struct MesureGpu {
    essai: Essai,
    phase: u8,
    debut_phase: Instant,
    chrono: Chrono,
    sprites: f64,
    /// essai Résolutions : images par seconde déjà mesurées (étape = phase / 2)
    resol: ResResol,
}

pub struct Appli {
    d: Donnees,
    onglet: usize,
    travail: Option<Travail>,
    file: VecDeque<Essai>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    gpu: Option<Result<Gpu, String>>,
    /// scène extrême, créée au premier essai (≈ 600 Mo d'images 4K sur la carte)
    gpu_x: Option<Result<Extreme, String>>,
    mesure_gpu: Option<MesureGpu>,
    apercu: Option<TextureHandle>,
    apercu_t: Instant,
    dossiers: Vec<(PathBuf, String)>,
    dossier: usize,
    duree_chauffe: u64,
    chauffe_gpu: bool,
    charge_gpu: (u64, f64),
    par_image_chauffe: f64,
    message: Option<(bool, String)>,
    a_propos: bool,
    /// « Tout tester » en cours : on montrera le verdict à la fin
    tout: bool,
    /// Fenêtre passée en plein écran pour les essais de la carte graphique
    plein_ecran: bool,
    /// version plus récente à installer dès qu'aucun essai ne tourne
    maj_dispo: Option<String>,
    maj_en_cours: bool,
}

impl Appli {
    pub fn nouveau(cc: &eframe::CreationContext<'_>) -> Self {
        theme::installer(&cc.egui_ctx);
        let (tx, rx) = channel();
        let dossiers = infos::emplacements();
        for (d, _) in &dossiers {
            disque::effacer_reste(d);
        }
        let mut a = Appli {
            d: Donnees { infos: infos::collecter(), gl: cc.gl.as_deref().map(gpu::info), ..Default::default() },
            onglet: 0,
            travail: None,
            file: VecDeque::new(),
            tx,
            rx,
            stop: Arc::new(AtomicBool::new(false)),
            gpu: None,
            gpu_x: None,
            mesure_gpu: None,
            apercu: None,
            apercu_t: Instant::now(),
            dossiers,
            dossier: 0,
            duree_chauffe: 120,
            chauffe_gpu: true,
            charge_gpu: (0, 0.0),
            par_image_chauffe: 0.02,
            message: None,
            a_propos: false,
            tout: false,
            plein_ecran: false,
            maj_dispo: None,
            maj_en_cours: false,
        };
        a.auto();
        // nouvelle version sur GitHub ? (pas pendant les essais automatiques)
        if std::env::var_os("BANC_AUTO").is_none() {
            let (tx, ctx) = (a.tx.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || {
                if let Some(v) = crate::maj::derniere_version() {
                    if crate::maj::plus_recente(&v, VERSION) {
                        let _ = tx.send(Msg::MajDispo(v));
                        ctx.request_repaint();
                    }
                }
            });
        }
        a
    }

    /// Essais : BANC_AUTO=cpu,ram,disque,2d,3d,chauffe lance ces essais au démarrage ; BANC_ONGLET=n ouvre l'onglet n ;
    /// BANC_CHAUFFE=s règle la durée de chauffe.
    fn auto(&mut self) {
        if let Some(n) = std::env::var("BANC_ONGLET").ok().and_then(|v| v.parse().ok()) {
            self.onglet = n;
        }
        if let Some(n) = std::env::var("BANC_CHAUFFE").ok().and_then(|v| v.parse().ok()) {
            self.duree_chauffe = n;
        }
        if let Ok(l) = std::env::var("BANC_AUTO") {
            for m in l.split(',') {
                let e = match m.trim() {
                    "cpu" => Essai::Cpu,
                    "ram" => Essai::Ram,
                    "disque" => Essai::Disque,
                    "2d" => Essai::G2d,
                    "3d" => Essai::G3d,
                    "3dx" => Essai::G3x,
                    "resol" => Essai::Resol,
                    "connexion" => Essai::Reseau,
                    "chauffe" => Essai::Chauffe,
                    _ => continue,
                };
                self.file.push_back(e);
            }
            self.tout = self.file.len() == ESSAIS.len();
            self.suivant();
        }
    }

    fn occupe(&self) -> bool {
        self.travail.is_some()
    }

    fn tout_tester(&mut self) {
        self.file = ESSAIS.iter().copied().collect();
        self.tout = true;
        self.message = None;
        self.suivant();
    }

    fn lancer_un(&mut self, e: Essai) {
        self.file.clear();
        self.file.push_back(e);
        self.message = None;
        self.suivant();
    }

    fn arreter(&mut self) {
        self.file.clear();
        self.tout = false;
        self.stop.store(true, Ordering::Relaxed);
        if self.mesure_gpu.take().is_some() {
            self.travail = None;
        }
    }

    fn suivant(&mut self) {
        if self.occupe() {
            return;
        }
        let Some(e) = self.file.pop_front() else { return };
        self.stop = Arc::new(AtomicBool::new(false));
        self.d.erreurs.retain(|(x, _)| *x != e);
        self.travail = Some(Travail { essai: e, progres: 0.0, texte: "Démarrage…".into(), debut: Instant::now() });
        let tx = self.tx.clone();
        let stop = self.stop.clone();
        let progres = {
            let tx = tx.clone();
            move |f: f32, t: String| {
                let _ = tx.send(Msg::Progres(f, t));
            }
        };
        match e {
            Essai::Cpu => {
                std::thread::spawn(move || {
                    match cpu::essai(&progres, &stop) {
                        Some(r) => {
                            let _ = tx.send(Msg::Cpu(r));
                        }
                        None => {}
                    }
                    let _ = tx.send(Msg::Fin(None));
                });
            }
            Essai::Ram => {
                std::thread::spawn(move || {
                    if let Some(r) = memoire::essai(&progres, &stop) {
                        let _ = tx.send(Msg::Ram(r));
                    }
                    let _ = tx.send(Msg::Fin(None));
                });
            }
            Essai::Disque => {
                let d = self.dossiers.get(self.dossier).map(|x| x.0.clone()).unwrap_or_else(|| PathBuf::from("/tmp"));
                std::thread::spawn(move || {
                    let fin = match disque::essai(&d, &progres, &stop) {
                        Ok(Some(r)) => {
                            let _ = tx.send(Msg::Disque(r));
                            None
                        }
                        Ok(None) => None,
                        Err(e) => Some(e),
                    };
                    let _ = tx.send(Msg::Fin(fin));
                });
            }
            Essai::Reseau => {
                std::thread::spawn(move || {
                    let fin = match reseau::essai(&progres, &stop) {
                        Ok(Some(r)) => {
                            let _ = tx.send(Msg::Reseau(r));
                            None
                        }
                        Ok(None) => None,
                        Err(e) => Some(e),
                    };
                    let _ = tx.send(Msg::Fin(fin));
                });
            }
            Essai::Chauffe => {
                self.d.echantillons.clear();
                self.d.res.chauffe = None;
                self.charge_gpu = (0, 0.0);
                self.onglet = 2;
                let duree = Duration::from_secs(self.duree_chauffe);
                let avec_gpu = self.chauffe_gpu;
                std::thread::spawn(move || {
                    let tx2 = tx.clone();
                    let t0 = Instant::now();
                    chauffe::essai(duree, avec_gpu, &stop, &|e| {
                        let f = (t0.elapsed().as_secs_f64() / duree.as_secs_f64()) as f32;
                        let _ = tx2.send(Msg::Progres(f, format!("{:.0} s sur {}", e.t, duree.as_secs())));
                        let _ = tx2.send(Msg::Echantillon(e));
                    });
                    let _ = tx.send(Msg::Fin(None));
                });
            }
            Essai::G2d | Essai::G3d | Essai::G3x | Essai::Resol => {
                self.mesure_gpu = Some(MesureGpu { essai: e, phase: 0, debut_phase: Instant::now(), chrono: Chrono::default(), sprites: 0.0, resol: ResResol::default() });
            }
        }
    }

    fn recevoir(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Progres(f, t) => {
                    if let Some(tr) = &mut self.travail {
                        tr.progres = f;
                        tr.texte = t;
                    }
                }
                Msg::Cpu(r) => self.d.res.cpu = Some(r),
                Msg::Ram(r) => self.d.res.ram = Some(r),
                Msg::Disque(r) => self.d.res.disque = Some(r),
                Msg::Reseau(r) => self.d.res.reseau = Some(r),
                Msg::Echantillon(mut e) => {
                    if self.chauffe_gpu && self.charge_gpu.1 > 0.0 {
                        e.gpu = Some(self.charge_gpu.0 as f64 / self.charge_gpu.1);
                    }
                    self.charge_gpu = (0, 0.0);
                    self.d.echantillons.push(e);
                }
                Msg::MajDispo(v) => self.maj_dispo = Some(v),
                Msg::MajFaite(v, r) => {
                    self.maj_en_cours = false;
                    self.message = Some(match r {
                        Ok(()) => (true, format!("Version {v} installée : elle servira au prochain lancement.")),
                        Err(e) => (false, format!("Version {v} disponible sur {}, mais pas installée ({e}).", crate::maj::PAGE)),
                    });
                }
                Msg::Fin(err) => {
                    if let Some(tr) = self.travail.take() {
                        if tr.essai == Essai::Chauffe {
                            self.d.res.chauffe = chauffe::bilan(&self.d.echantillons);
                        }
                        if let Some(e) = err {
                            self.d.erreurs.push((tr.essai, e));
                        }
                    }
                    if self.stop.load(Ordering::Relaxed) {
                        self.file.clear();
                    }
                    if self.file.is_empty() && self.travail.is_none() {
                        if self.tout && !self.stop.load(Ordering::Relaxed) {
                            // tout est fini : on montre le verdict
                            self.onglet = 1;
                        }
                        self.tout = false;
                        if let Some(c) = std::env::var_os("BANC_RAPPORT") {
                            let _ = std::fs::write(&c, self.d.texte());
                            let _ = std::fs::write(std::path::Path::new(&c).with_extension("pdf"), crate::pdf::rapport(&self.d));
                        }
                    }
                    self.suivant();
                }
            }
        }
    }

    /// Installe la nouvelle version en silence, mais jamais pendant un essai (ça fausserait les mesures).
    fn lancer_maj(&mut self, ctx: &Context) {
        if self.occupe() || self.maj_en_cours {
            return;
        }
        let Some(v) = self.maj_dispo.take() else { return };
        if !crate::maj::installe_par_paquet() {
            self.message = Some((true, format!("Version {v} disponible sur {}", crate::maj::PAGE)));
            return;
        }
        self.maj_en_cours = true;
        self.message = Some((true, format!("Mise à jour vers la version {v}…")));
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = crate::maj::installer(&v);
            let _ = tx.send(Msg::MajFaite(v, r));
            ctx.request_repaint();
        });
    }

    /// Avance la mesure de la carte graphique d'un lot (≈ 50 ms) ; appelé à chaque image de l'interface.
    fn avancer_gpu(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let charge_chauffe = self.travail.as_ref().is_some_and(|t| t.essai == Essai::Chauffe) && self.chauffe_gpu;
        if self.mesure_gpu.is_none() && !charge_chauffe {
            return;
        }
        let Some(gl) = frame.gl().cloned() else {
            self.erreur_gpu("OpenGL indisponible dans cette fenêtre".into());
            return;
        };
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::creer(&gl));
        }
        let est_x = self.mesure_gpu.as_ref().is_some_and(|m| matches!(m.essai, Essai::G3x | Essai::Resol));
        if est_x && self.gpu_x.is_none() {
            self.gpu_x = Some(Extreme::creer(&gl));
        }
        // résolution voulue pour la scène extrême : 4K, ou celle de l'étape de l'essai Résolutions
        if let (Some(m), Some(Ok(x))) = (self.mesure_gpu.as_mut(), self.gpu_x.as_mut()) {
            let etape = (m.phase / 2) as usize;
            let voulu = match m.essai {
                Essai::G3x => Some((gpu_extreme::LARGEUR, gpu_extreme::HAUTEUR)),
                Essai::Resol => RESOLUTIONS.get(etape).map(|r| (r.1, r.2)),
                _ => None,
            };
            if let Some((l, h)) = voulu {
                let avant = x.taille();
                match x.redimensionner(&gl, l, h) {
                    Ok(()) if avant != (l, h) => {
                        // on garde le rythme de la taille précédente, corrigé du nombre de pixels
                        let k = (l as f64 * h as f64) / (avant.0 as f64 * avant.1 as f64);
                        m.chrono = Chrono { par_image: m.chrono.par_image * k.max(1.0), ..Default::default() };
                    }
                    Ok(()) => {}
                    Err(e) if m.essai == Essai::Resol => {
                        // trop grand pour cette carte : on le note et on passe à la suivante
                        m.resol.noter(Err(e));
                        m.phase = (etape as u8 + 1) * 2;
                        m.debut_phase = Instant::now();
                        if etape + 1 >= RESOLUTIONS.len() {
                            self.d.res.resol = Some(m.resol.clone());
                            self.fin_gpu();
                        }
                        ctx.request_repaint();
                        return;
                    }
                    Err(e) => {
                        self.erreur_gpu(e);
                        return;
                    }
                }
            }
        }
        let gx = match &self.gpu_x {
            Some(Ok(x)) if est_x => Some(x),
            Some(Err(e)) if est_x => {
                let e = e.clone();
                self.erreur_gpu(e);
                return;
            }
            _ => None,
        };
        let g = match self.gpu.as_ref().unwrap() {
            Ok(g) => g,
            Err(e) => {
                let e = e.clone();
                self.erreur_gpu(e);
                return;
            }
        };
        ctx.request_repaint();

        if charge_chauffe && self.mesure_gpu.is_none() {
            let c = Chrono { par_image: self.par_image_chauffe, ..Default::default() };
            let n = c.lot().min(200);
            let t0 = Instant::now();
            g.lot_3d(&gl, n);
            let t = t0.elapsed().as_secs_f64();
            self.par_image_chauffe = t / n as f64;
            self.charge_gpu.0 += n as u64;
            self.charge_gpu.1 += t;
            self.rafraichir_apercu(ctx, &gl);
            return;
        }

        let m = self.mesure_gpu.as_mut().unwrap();
        let (echauffe, duree) = match (m.essai, m.phase) {
            (Essai::G2d, 0) | (Essai::G2d, 2) => (true, 0.5),
            (Essai::G2d, 1) => (false, 4.0),
            (Essai::G2d, _) => (false, 3.0),
            (Essai::Resol, p) if p % 2 == 0 => (true, 0.5),
            (Essai::Resol, _) => (false, 2.5),
            (_, 0) => (true, 1.0),
            _ => (false, 6.0),
        };
        let n = m.chrono.lot();
        let t0 = Instant::now();
        match (m.essai, m.phase) {
            (Essai::G2d, 0 | 1) => g.lot_2d(&gl, n, false),
            (Essai::G2d, _) => g.lot_2d(&gl, n, true),
            (Essai::G3x | Essai::Resol, _) => gx.expect("scène extrême créée plus haut").lot(&gl, n),
            _ => g.lot_3d(&gl, n),
        }
        m.chrono.compter(n, t0.elapsed().as_secs_f64());
        if echauffe {
            // seules les images après l'échauffement comptent
            let par_image = m.chrono.par_image;
            if m.debut_phase.elapsed().as_secs_f64() >= duree || par_image > 1.5 {
                m.phase += 1;
                m.debut_phase = Instant::now();
                m.chrono = Chrono { par_image, ..Default::default() };
            }
        } else if m.debut_phase.elapsed().as_secs_f64() >= duree || (m.chrono.par_image > 1.5 && m.chrono.images >= 2) {
            let ips = m.chrono.ips();
            match (m.essai, m.phase) {
                (Essai::G2d, 1) => {
                    m.sprites = ips * Gpu::n_sprites() as f64;
                    m.phase = 2;
                    m.debut_phase = Instant::now();
                    m.chrono = Chrono::default();
                }
                (Essai::G2d, _) => {
                    let dessins = ips * Gpu::n_dessins() as f64;
                    let sprites = m.sprites;
                    let score = gpu::points_2d(sprites, dessins);
                    self.d.res.g2d = Some(Res2d { sprites_s: sprites, dessins_s: dessins, score });
                    self.fin_gpu();
                }
                (Essai::Resol, p) => {
                    let controle = gx.map_or(Ok(()), |x| x.verifier(&gl));
                    m.resol.noter(controle.map(|()| ips));
                    if ((p / 2) as usize) + 1 < RESOLUTIONS.len() {
                        m.phase = p + 1;
                        m.debut_phase = Instant::now();
                    } else {
                        self.d.res.resol = Some(m.resol.clone());
                        self.fin_gpu();
                    }
                }
                (Essai::G3x, _) => {
                    if let Some(Err(e)) = gx.map(|x| x.verifier(&gl)) {
                        self.erreur_gpu(e);
                        return;
                    }
                    let tri = ips * gx.map(|x| x.triangles_image()).unwrap_or(0.0);
                    self.d.res.g3x = Some(Res3d { ips, triangles_s: tri, score: gpu_extreme::points(ips) });
                    self.fin_gpu();
                }
                _ => {
                    let tri = ips * Gpu::n_objets() as f64 * g.triangles_objet as f64;
                    self.d.res.g3d = Some(Res3d { ips, triangles_s: tri, score: gpu::points_3d(ips) });
                    self.fin_gpu();
                }
            }
        }
        if let Some(m) = &self.mesure_gpu {
            let (base, part) = match (m.essai, m.phase) {
                (Essai::G2d, 0) => (0.0, 0.06),
                (Essai::G2d, 1) => (0.06, 0.5),
                (Essai::G2d, 2) => (0.56, 0.04),
                (Essai::G2d, _) => (0.6, 0.4),
                (Essai::Resol, p) => {
                    let (n, e) = (RESOLUTIONS.len() as f32, (p / 2) as f32);
                    if p % 2 == 0 {
                        (e / n, 0.15 / n)
                    } else {
                        ((e + 0.15) / n, 0.85 / n)
                    }
                }
                (_, 0) => (0.0, 0.14),
                _ => (0.14, 0.86),
            };
            let f = base + part * (m.debut_phase.elapsed().as_secs_f32() / duree as f32).min(1.0);
            let texte = match (m.essai, m.phase) {
                (Essai::G2d, 0 | 1) => format!("Images transparentes : {:.0} écrans par seconde", m.chrono.ips()),
                (Essai::G2d, _) => format!("Petits dessins séparés : {:.0} écrans par seconde", m.chrono.ips()),
                (Essai::G3x, _) => format!("Scène 3D extrême : {:.2} images par seconde", m.chrono.ips()),
                (Essai::Resol, p) => {
                    let r = RESOLUTIONS[((p / 2) as usize).min(RESOLUTIONS.len() - 1)];
                    format!("{} ({} × {}) : {:.1} images par seconde", r.0, r.1, r.2, m.chrono.ips())
                }
                _ => format!("Scène 3D : {:.1} images par seconde", m.chrono.ips()),
            };
            if let Some(t) = &mut self.travail {
                t.progres = f;
                t.texte = texte;
            }
        } else if let Some(Ok(x)) = self.gpu_x.as_mut() {
            // essai fini : on rend la mémoire des grandes images (8K = 1,6 Go) en revenant en 4K
            let _ = x.redimensionner(&gl, gpu_extreme::LARGEUR, gpu_extreme::HAUTEUR);
        }
    }

    /// Essais 2D/3D : l'image dessinée par la carte occupe tout l'écran, avec les images par seconde par-dessus.
    fn vue_plein_ecran(&mut self, ui: &mut Ui) {
        let Some(m) = &self.mesure_gpu else { return };
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.arreter();
            return;
        }
        let fps_instant = 1.0 / m.chrono.par_image.max(1e-6);
        let fps_moyen = m.chrono.ips();
        let mise_en_route = matches!((m.essai, m.phase), (Essai::G2d, 0 | 2) | (Essai::G3d | Essai::G3x, 0)) || (m.essai == Essai::Resol && m.phase % 2 == 0);
        let (titre, partie): (String, String) = match (m.essai, m.phase) {
            (Essai::G2d, 0 | 1) => ("Carte graphique 2D".into(), "Partie 1 sur 2 : 30 000 images transparentes par écran".into()),
            (Essai::G2d, _) => ("Carte graphique 2D".into(), "Partie 2 sur 2 : 2 000 petits dessins séparés par écran".into()),
            (Essai::G3x, _) => (
                "Carte graphique 3D extrême".into(),
                "3840 × 2160 : 1 600 objets, 79 millions de triangles par image, ombres douces, 48 lampes, brume éclairée".into(),
            ),
            (Essai::Resol, p) => {
                let k = ((p / 2) as usize).min(RESOLUTIONS.len() - 1);
                let (nom, l, h) = RESOLUTIONS[k];
                (
                    format!("Résolution {nom} ({l} × {h})"),
                    format!("Étape {} sur {} : la scène extrême en {nom}, soit {} millions de pixels par image", k + 1, RESOLUTIONS.len(), virgule(&format!("{:.1}", l as f64 * h as f64 / 1e6))),
                )
            }
            _ => ("Carte graphique 3D".into(), "1920 × 1080 : 300 objets, 3,7 millions de triangles, 6 lampes, halo lumineux".into()),
        };
        let progres = self.travail.as_ref().map(|t| t.progres).unwrap_or(0.0);
        // image à montrer et sa taille
        let (fbo, il, ih) = if matches!(m.essai, Essai::G3x | Essai::Resol) {
            let x = self.gpu_x.as_ref().and_then(|g| g.as_ref().ok());
            let (l, h) = x.map(|x| x.taille()).unwrap_or((gpu_extreme::LARGEUR, gpu_extreme::HAUTEUR));
            (x.map(|x| x.image_finale()), l, h)
        } else {
            (self.gpu.as_ref().and_then(|g| g.as_ref().ok()).map(|g| g.image_finale()), gpu::LARGEUR, gpu::HAUTEUR)
        };

        egui::CentralPanel::default().frame(Frame::new().fill(Color32::BLACK)).show(ui, |ui| {
            let zone = ui.max_rect();
            // l'image (1920 × 1080 ou 4K) mise à la taille de l'écran, proportions gardées
            if let Some(fbo) = fbo {
                ui.painter().add(egui::PaintCallback {
                    rect: zone,
                    callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
                        use eframe::glow::HasContext;
                        let v = info.viewport_in_pixels();
                        let (l, h) = (v.width_px as f32, v.height_px as f32);
                        let k = (l / il as f32).min(h / ih as f32);
                        let (sl, sh) = ((il as f32 * k) as i32, (ih as f32 * k) as i32);
                        let x0 = v.left_px + (v.width_px - sl) / 2;
                        let y0 = v.from_bottom_px + (v.height_px - sh) / 2;
                        let gl = painter.gl();
                        unsafe {
                            gl.bind_framebuffer(eframe::glow::READ_FRAMEBUFFER, Some(fbo));
                            gl.bind_framebuffer(eframe::glow::DRAW_FRAMEBUFFER, painter.intermediate_fbo());
                            gl.blit_framebuffer(
                                0,
                                0,
                                il,
                                ih,
                                x0,
                                y0,
                                x0 + sl,
                                y0 + sh,
                                eframe::glow::COLOR_BUFFER_BIT,
                                eframe::glow::LINEAR,
                            );
                            gl.bind_framebuffer(eframe::glow::FRAMEBUFFER, painter.intermediate_fbo());
                        }
                    })),
                });
            }

            // les cadres sont posés sur l'image, pas sur les bandes noires d'un écran qui n'est pas en 16/9
            let k = (zone.width() / il as f32).min(zone.height() / ih as f32);
            let zone = Rect::from_center_size(zone.center(), vec2(il as f32 * k, ih as f32 * k));
            // cadre des images par seconde, en haut à gauche
            let p = ui.painter();
            let fond = Color32::from_rgba_unmultiplied(0, 0, 0, 170);
            let cadre = Rect::from_min_size(zone.min + vec2(24.0, 24.0), vec2(330.0, 150.0));
            p.rect_filled(cadre, CornerRadius::same(6), fond);
            let x = cadre.left() + 16.0;
            p.text(pos2(x, cadre.top() + 12.0), Align2::LEFT_TOP, titre, theme::police_gras(15.0), BLANC);
            let fps_txt = if fps_instant < 10.0 { virgule(&format!("{fps_instant:.1}")) } else { format!("{fps_instant:.0}") };
            let fps = p.layout_no_wrap(fps_txt, theme::police_gras(54.0), theme::SEL);
            let lf = fps.size().x;
            p.galley(pos2(x, cadre.top() + 34.0), fps, theme::SEL);
            p.text(pos2(x + lf + 8.0, cadre.top() + 80.0), Align2::LEFT_BOTTOM, "FPS", theme::police_gras(20.0), BLANC);
            let moyenne = if mise_en_route { "Mise en route, la mesure va commencer".to_string() } else { virgule(&format!("Moyenne : {fps_moyen:.1} images par seconde")) };
            p.text(pos2(x, cadre.top() + 104.0), Align2::LEFT_TOP, moyenne, theme::police(13.0), BLANC);
            // barre d'avancement
            let barre = Rect::from_min_size(pos2(x, cadre.bottom() - 18.0), vec2(cadre.width() - 32.0, 6.0));
            p.rect_filled(barre, CornerRadius::same(3), Color32::from_gray(70));
            let mut fait = barre;
            fait.set_width(barre.width() * progres.clamp(0.0, 1.0));
            p.rect_filled(fait, CornerRadius::same(3), theme::SEL);

            // en bas : ce qui est dessiné, et comment arrêter
            let bas = Rect::from_min_max(pos2(zone.left() + 24.0, zone.bottom() - 58.0), pos2(zone.right() - 24.0, zone.bottom() - 24.0));
            p.rect_filled(bas, CornerRadius::same(6), fond);
            p.text(pos2(bas.left() + 16.0, bas.center().y), Align2::LEFT_CENTER, partie, theme::police(13.0), BLANC);
            p.text(
                pos2(bas.right() - 16.0, bas.center().y),
                Align2::RIGHT_CENTER,
                "Échap : arrêter l'essai",
                theme::police(13.0),
                Color32::from_gray(200),
            );
        });
    }

    fn rafraichir_apercu(&mut self, ctx: &Context, gl: &eframe::glow::Context) {
        if self.apercu.is_some() && self.apercu_t.elapsed() < Duration::from_millis(400) {
            return;
        }
        if let Some(Ok(g)) = &self.gpu {
            let px = g.apercu(gl);
            let img = egui::ColorImage::from_rgba_unmultiplied([gpu::APERCU_L, gpu::APERCU_H], &px);
            match &mut self.apercu {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.apercu = Some(ctx.load_texture("apercu", img, TextureOptions::LINEAR)),
            }
            self.apercu_t = Instant::now();
        }
    }

    fn fin_gpu(&mut self) {
        self.mesure_gpu = None;
        let _ = self.tx.send(Msg::Fin(None));
    }

    fn erreur_gpu(&mut self, e: String) {
        if self.mesure_gpu.take().is_some() {
            let _ = self.tx.send(Msg::Fin(Some(e)));
        } else {
            // pendant la chauffe : on continue sans la carte graphique
            self.chauffe_gpu = false;
        }
    }

    // -----------------------------------------------------------------------
    //  Onglet Essais
    // -----------------------------------------------------------------------
    fn vue_essais(&mut self, ui: &mut Ui) {
        let total: u64 = ESSAIS.iter().map(|e| e.duree(self.duree_chauffe)).sum();
        ui.horizontal(|ui| {
            theme::icone(ui, Icone::Info, 18.0);
            ui.label(
                RichText::new(format!(
                    "Fermez les autres programmes pendant les essais. Tout tester dure environ {} minutes.{}",
                    total.div_ceil(60),
                    if self.d.infos.sur_batterie { "  Ordinateur sur batterie : branchez-le, sinon les résultats seront plus bas." } else { "" }
                ))
                .color(GRIS),
            );
        });
        ui.add_space(6.0);
        let mut defil = egui::ScrollArea::vertical().auto_shrink([false, false]);
        // essais : BANC_BAS montre le bas de la liste (pour les captures)
        if std::env::var_os("BANC_BAS").is_some() {
            defil = defil.vertical_scroll_offset(std::env::var("BANC_BAS").ok().and_then(|v| v.parse().ok()).unwrap_or(500.0));
        }
        defil.show(ui, |ui| {
            theme::cadre_blanc().show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (i, e) in ESSAIS.iter().enumerate() {
                    self.ligne_essai(ui, *e, i);
                }
            });
        });
    }

    fn ligne_essai(&mut self, ui: &mut Ui, e: Essai, rang: usize) {
        let fond = if rang % 2 == 1 { LIGNE_PAIRE } else { BLANC };
        let en_cours = self.travail.as_ref().is_some_and(|t| t.essai == e);
        let fond = if en_cours { theme::SEL_CLAIR } else { fond };
        Frame::new().fill(fond).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::icone(ui, e.icone(), 36.0);
                ui.add_space(4.0);
                let largeur_texte = (ui.available_width() - 330.0).max(200.0);
                ui.allocate_ui_with_layout(vec2(largeur_texte, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(largeur_texte);
                    ui.label(RichText::new(e.nom()).font(theme::police_gras(13.5)));
                    ui.label(RichText::new(e.detail()).color(GRIS).size(11.5));
                    ui.add_space(2.0);
                    if let (true, Some(t)) = (en_cours, &self.travail) {
                        theme::barre_progression(ui, Some(t.progres.clamp(0.0, 1.0)));
                        ui.label(RichText::new(&t.texte).color(GRIS).size(11.5));
                    } else if let Some((_, err)) = self.d.erreurs.iter().find(|(x, _)| *x == e) {
                        ui.label(RichText::new(err).color(theme::ROUGE));
                    } else {
                        for l in self.lignes_resultat(e) {
                            ui.label(l);
                        }
                    }
                    match e {
                        Essai::Disque => self.choix_dossier(ui),
                        Essai::Chauffe => self.choix_chauffe(ui),
                        _ => {}
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if en_cours {
                        if bouton(ui, Some(Icone::Arreter), "Arrêter", true, false).clicked() {
                            self.arreter();
                        }
                    } else if bouton(ui, Some(Icone::Lancer), "Lancer", !self.occupe() && !self.maj_en_cours, false).clicked() {
                        self.lancer_un(e);
                    }
                    ui.add_space(8.0);
                    let gpu_en_cours = en_cours && matches!(e, Essai::G2d | Essai::G3d | Essai::G3x | Essai::Resol);
                    if gpu_en_cours {
                        if let Some(t) = &self.apercu {
                            ui.add(egui::Image::new((t.id(), vec2(176.0, 99.0))).corner_radius(CornerRadius::same(2)));
                        }
                    } else if let Some(p) = self.d.points(e) {
                        jauge(ui, p, 200.0);
                    } else if e == Essai::Chauffe {
                        if let Some(c) = &self.d.res.chauffe {
                            pastille_chauffe(ui, c.stabilite());
                        }
                    } else if e == Essai::Reseau {
                        if let Some(r) = &self.d.res.reseau {
                            let ic = match r.niveau() {
                                "Connexion faible" => Icone::Erreur,
                                "Connexion moyenne" => Icone::Attention,
                                _ if !r.alertes().is_empty() => Icone::Attention,
                                _ => Icone::AJour,
                            };
                            theme::icone(ui, ic, 22.0);
                        }
                    }
                });
            });
        });
    }

    fn lignes_resultat(&self, e: Essai) -> Vec<RichText> {
        self.d
            .lignes_resultat(e)
            .into_iter()
            .map(|(l, ton)| match ton {
                Ton::Normal => RichText::new(l).color(TEXTE),
                Ton::Gris => RichText::new(l).color(GRIS).size(11.5),
                Ton::Alerte => RichText::new(l).color(Color32::from_rgb(0xCE, 0x5C, 0x00)).size(11.5),
                Ton::Vide => RichText::new(l).color(theme::GRIS_CLAIR).italics(),
            })
            .collect()
    }

    fn choix_dossier(&mut self, ui: &mut Ui) {
        if self.dossiers.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Essayer le disque de :").color(GRIS).size(11.5));
            let actuel = self.dossiers.get(self.dossier).map(|d| d.1.clone()).unwrap_or_default();
            ui.add_enabled_ui(!self.occupe(), |ui| {
                egui::ComboBox::from_id_salt("dossier").selected_text(actuel).width(300.0).show_ui(ui, |ui| {
                    for (i, (_, nom)) in self.dossiers.iter().enumerate() {
                        ui.selectable_value(&mut self.dossier, i, nom);
                    }
                });
            });
        });
    }

    fn choix_chauffe(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.occupe(), |ui| {
                ui.label(RichText::new("Durée :").color(GRIS).size(11.5));
                let txt = |s: u64| format!("{} min", s / 60);
                egui::ComboBox::from_id_salt("duree").selected_text(txt(self.duree_chauffe)).width(80.0).show_ui(ui, |ui| {
                    for s in [60, 120, 300, 600] {
                        ui.selectable_value(&mut self.duree_chauffe, s, txt(s));
                    }
                });
                ui.add_space(8.0);
                theme::case(ui, &mut self.chauffe_gpu, "Faire chauffer aussi la carte graphique");
            });
        });
    }

    // -----------------------------------------------------------------------
    //  Onglet Verdict
    // -----------------------------------------------------------------------
    fn vue_verdict(&mut self, ui: &mut Ui) {
        let avis = self.d.avis();
        Frame::new()
            .fill(theme::BULLE)
            .stroke(Stroke::new(1.0, Color32::from_rgb(0xC4, 0xA0, 0x00)))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::icone(ui, Icone::Info, 24.0);
                    ui.add(egui::Label::new(RichText::new(verdict::resume(&avis)).font(theme::police_gras(13.5))).wrap());
                });
            });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::cadre_blanc().show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (i, a) in avis.iter().enumerate() {
                    let fond = if i % 2 == 1 { LIGNE_PAIRE } else { BLANC };
                    Frame::new().fill(fond).inner_margin(Margin::symmetric(10, 9)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            theme::icone(ui, a.usage.icone(), 40.0);
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(a.usage.nom()).font(theme::police_gras(14.5)));
                                    ui.label(RichText::new(format!("— {}", a.usage.detail())).color(GRIS).size(11.5));
                                });
                                ui.horizontal(|ui| {
                                    note_visuelle(ui, a);
                                });
                                if !a.manque.is_empty() {
                                    ui.label(RichText::new(format!("Essais à faire : {}", a.manque.join(", "))).color(GRIS).italics());
                                }
                                ui.add_space(2.0);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.spacing_mut().interact_size.y = 16.0;
                                for (bon, r) in &a.raisons {
                                    ui.horizontal(|ui| {
                                        theme::icone(ui, if *bon { Icone::AJour } else { Icone::Attention }, 13.0);
                                        ui.label(RichText::new(virgule(r)).size(12.0));
                                    });
                                }
                            });
                        });
                    });
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Les points comparent cet ordinateur à un PC de jeu milieu de gamme récent (processeur 6 cœurs de 2023, carte graphique \
                     de la gamme RTX 4060, SSD NVMe), qui vaut 1000 points. La note sur 10 vaut 7 quand l'ordinateur a juste ce qu'il faut pour l'usage.",
                )
                .color(GRIS)
                .size(11.0),
            );
        });
    }

    // -----------------------------------------------------------------------
    //  Onglet Chauffe
    // -----------------------------------------------------------------------
    fn vue_chauffe(&mut self, ui: &mut Ui) {
        let en_cours = self.travail.as_ref().is_some_and(|t| t.essai == Essai::Chauffe);
        ui.horizontal(|ui| {
            if en_cours {
                if bouton(ui, Some(Icone::Arreter), "Arrêter", true, false).clicked() {
                    self.arreter();
                }
                if let Some(t) = &self.travail {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("Essai de chauffe en cours : {}", t.texte)).color(GRIS));
                }
            } else {
                if bouton(ui, Some(Icone::Lancer), "Lancer l'essai de chauffe", !self.occupe(), true).clicked() {
                    self.lancer_un(Essai::Chauffe);
                }
                ui.add_space(6.0);
                self.choix_chauffe(ui);
            }
        });
        ui.add_space(6.0);
        if let Some(c) = &self.d.res.chauffe {
            ui.horizontal(|ui| {
                pastille_chauffe(ui, c.stabilite());
                ui.label(RichText::new(phrase_chauffe(c)).font(theme::police_gras(13.0)));
            });
            ui.add_space(4.0);
        }
        if let Some(e) = self.d.echantillons.last() {
            let mut s = Vec::new();
            if let Some(f) = e.freq {
                s.push(format!("Fréquence : {:.2} GHz", f / 1000.0));
            }
            if let Some(t) = e.temp_cpu {
                s.push(format!("Processeur : {t:.0} °C"));
            }
            if let Some(t) = e.temp_gpu {
                s.push(format!("Carte graphique : {t:.0} °C"));
            }
            if let Some(g) = e.gpu {
                s.push(format!("Scène 3D : {g:.1} images/s"));
            }
            ui.label(RichText::new(virgule(&s.join("     "))).color(GRIS));
        }
        let e = &self.d.echantillons;
        let tmax = e.last().map(|x| x.t).unwrap_or(0.0).max(self.duree_chauffe as f64);
        let [puissance, temperature] = crate::rapport::graphes_chauffe(e);
        let h = ((ui.available_height() - 60.0) / 2.0).max(150.0);
        graphique(ui, &puissance, h, tmax, e.len() < 2);
        ui.add_space(6.0);
        graphique(ui, &temperature, h, tmax, e.len() < 2);
    }

    // -----------------------------------------------------------------------
    //  Onglet Ordinateur
    // -----------------------------------------------------------------------
    fn vue_ordinateur(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::cadre_blanc().show(ui, |ui| {
                ui.set_width(ui.available_width());
                Frame::new().inner_margin(Margin::same(10)).show(ui, |ui| {
                    egui::Grid::new("infos").num_columns(2).spacing(vec2(18.0, 7.0)).striped(true).show(ui, |ui| {
                        for (k, v) in self.d.lignes_infos() {
                            ui.label(RichText::new(k).font(theme::police_gras(12.5)).color(theme::BRUN_FONCE));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                });
            });
        });
    }

    // -----------------------------------------------------------------------
    //  Rapport
    // -----------------------------------------------------------------------
    fn enregistrer_rapport(&mut self) {
        let dossier = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .filter(|p| !p.starts_with("/usr") && !p.starts_with("/opt"))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        self.message = Some(match crate::pdf::enregistrer(&self.d, &dossier) {
            Ok(chemin) => {
                // ouvre le PDF avec le lecteur habituel
                let _ = std::process::Command::new("xdg-open").arg(&chemin).spawn();
                (true, format!("Rapport enregistré : {}", chemin.display()))
            }
            Err(e) => (false, format!("Impossible d'enregistrer le rapport : {e}")),
        });
    }

    fn fenetre_a_propos(&mut self, ctx: &Context) {
        let cadre = Frame::window(&ctx.global_style()).inner_margin(Margin::same(18)).fill(FOND);
        let mut fermer = false;
        egui::Modal::new(Id::unique("a_propos")).frame(cadre).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.vertical_centered(|ui| {
                theme::icone(ui, Icone::Thermo, 56.0);
                ui.label(RichText::new(format!("{NOM} {VERSION}")).font(theme::police_gras(16.0)));
                ui.label("Mesure la puissance de l'ordinateur et dit à quoi il est bon.");
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Les points comparent à un PC de jeu milieu de gamme récent (1000 points). \
                         Les essais de la carte graphique utilisent OpenGL dans une image cachée de 1920 × 1080. \
                         L'essai du disque écrit un fichier temporaire, effacé à la fin. \
                         L'essai de la connexion échange des données sans signification avec les serveurs de mesure de Cloudflare (ou d'OVH en secours).",
                    )
                    .color(GRIS),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("© 2026 Jean-Baptiste Andrivet — licence GPL 3 ou ultérieure").color(GRIS));
                ui.add_space(10.0);
                if bouton(ui, Some(Icone::Fermer), "Fermer", true, true).clicked() {
                    fermer = true;
                }
            });
        });
        if fermer {
            self.a_propos = false;
        }
    }
}

// ---------------------------------------------------------------------------
//  Petits dessins
// ---------------------------------------------------------------------------

/// Jauge de points de 0 à 2000, avec un repère à 1000 (la référence).
fn jauge(ui: &mut Ui, points: f64, largeur: f32) {
    let (rect, rep) = ui.allocate_exact_size(vec2(largeur, 38.0), Sense::hover());
    let p = ui.painter();
    let barre = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(largeur, 18.0));
    theme::degrade(p, barre, Color32::from_rgb(0xD6, 0xCF, 0xC6), Color32::from_rgb(0xEC, 0xE8, 0xE2), 3);
    p.rect_stroke(barre, 3, Stroke::new(1.0, BORD), StrokeKind::Inside);
    let f = (points / 2000.0).clamp(0.0, 1.0) as f32;
    let int = barre.shrink(2.0);
    let plein = Rect::from_min_size(int.min, vec2(int.width() * f, int.height()));
    if plein.width() > 1.0 {
        theme::degrade(p, plein, Color32::from_rgb(0xF6, 0xA5, 0x5C), Color32::from_rgb(0xC9, 0x5F, 0x12), 2);
        p.rect_stroke(plein, 2, Stroke::new(1.0, Color32::from_rgb(0xA3, 0x4A, 0x0B)), StrokeKind::Inside);
    }
    let x = barre.left() + barre.width() * 0.5;
    p.line_segment([pos2(x, barre.top() - 2.0), pos2(x, barre.bottom() + 2.0)], Stroke::new(1.5, theme::BRUN_FONCE));
    p.text(pos2(barre.left(), barre.bottom() + 3.0), Align2::LEFT_TOP, format!("{points:.0} points"), theme::police_gras(12.0), TEXTE);
    p.text(pos2(barre.right(), barre.bottom() + 4.0), Align2::RIGHT_TOP, "réf. 1000", theme::police(10.5), GRIS);
    rep.on_hover_text("1000 points = PC de jeu milieu de gamme récent");
}

fn pastille_chauffe(ui: &mut Ui, s: f64) {
    let ic = if s >= 0.95 {
        Icone::AJour
    } else if s >= 0.7 {
        Icone::Attention
    } else {
        Icone::Erreur
    };
    theme::icone(ui, ic, 22.0);
}

/// Note sur 10 : étiquette colorée et cinq barres.
fn note_visuelle(ui: &mut Ui, a: &Avis) {
    let Some(n) = a.note else {
        ui.label(RichText::new(a.niveau()).color(theme::GRIS_CLAIR).italics());
        return;
    };
    let coul = if n >= 7.0 {
        theme::VERT
    } else if n >= 5.5 {
        Color32::from_rgb(0x73, 0x8A, 0x05)
    } else if n >= 4.0 {
        Color32::from_rgb(0xCE, 0x5C, 0x00)
    } else {
        theme::ROUGE
    };
    let (rect, _) = ui.allocate_exact_size(vec2(10.0 * 13.0, 16.0), Sense::hover());
    let p = ui.painter();
    for k in 0..10 {
        let r = Rect::from_min_size(pos2(rect.left() + k as f32 * 13.0, rect.top() + 2.0), vec2(11.0, 12.0));
        let rempli = (n - k as f64).clamp(0.0, 1.0) as f32;
        p.rect_filled(r, 2, Color32::from_rgb(0xE2, 0xDC, 0xD4));
        if rempli > 0.0 {
            let rr = Rect::from_min_size(r.min, vec2(r.width() * rempli, r.height()));
            theme::degrade(p, rr, theme::melange(coul, BLANC, 0.35), coul, 2);
        }
        p.rect_stroke(r, 2, Stroke::new(1.0, BORD), StrokeKind::Inside);
    }
    ui.label(RichText::new(virgule(&format!("{}  {:.1}/10", a.niveau(), n))).font(theme::police_gras(13.0)).color(coul));
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Un graphique de l'essai de chauffe (titre, explication, légende, courbes).
fn graphique(ui: &mut Ui, g: &crate::rapport::Graphe, hauteur: f32, tmax: f64, vide: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(g.titre).font(theme::police_gras(13.5)).color(theme::BRUN_FONCE));
        ui.label(RichText::new(g.aide).color(GRIS).size(11.5));
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), hauteur), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 2, BLANC);
    p.rect_stroke(rect, 2, Stroke::new(1.0, BORD), StrokeKind::Inside);
    let zone = Rect::from_min_max(rect.min + vec2(52.0, 26.0), rect.max - vec2(16.0, 26.0));
    let tmax = tmax.max(10.0);
    let px = |t: f64| zone.left() + (t / tmax) as f32 * zone.width();
    let py = |v: f64| zone.bottom() - ((v - g.min) / (g.max - g.min)).clamp(0.0, 1.0) as f32 * zone.height();
    if let Some((seuil, texte)) = g.alerte {
        if seuil < g.max {
            let r = Rect::from_min_max(pos2(zone.left(), py(g.max)), pos2(zone.right(), py(seuil)));
            p.rect_filled(r, 0, Color32::from_rgb(0xFB, 0xE3, 0xE3));
            p.text(pos2(zone.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, texte, theme::police(10.5), Color32::from_rgb(0xA4, 0x00, 0x00));
        }
    }
    let mut v = g.min;
    while v <= g.max - g.pas * 0.5 + 1e-9 || v == g.min {
        let y = py(v);
        p.line_segment([pos2(zone.left(), y), pos2(zone.right(), y)], Stroke::new(1.0, Color32::from_rgb(0xEE, 0xEA, 0xE4)));
        p.text(pos2(zone.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{v:.0} {}", g.unite), theme::police(10.5), GRIS);
        v += g.pas;
    }
    let pas = if tmax > 300.0 { 60.0 } else if tmax > 120.0 { 30.0 } else { 10.0 };
    let mut t = 0.0;
    while t <= tmax + 0.1 {
        let x = px(t);
        p.line_segment([pos2(x, zone.bottom()), pos2(x, zone.bottom() + 4.0)], Stroke::new(1.0, BORD));
        p.text(pos2(x, zone.bottom() + 6.0), Align2::CENTER_TOP, format!("{t:.0} s"), theme::police(10.5), GRIS);
        t += pas;
    }
    p.rect_stroke(zone, 0, Stroke::new(1.0, BORD), StrokeKind::Outside);
    // légende
    let mut x = zone.left();
    for s in &g.series {
        p.line_segment([pos2(x, rect.top() + 13.0), pos2(x + 18.0, rect.top() + 13.0)], Stroke::new(3.0, c32(s.couleur)));
        let gal = p.layout_no_wrap(s.nom.to_string(), theme::police(11.0), TEXTE);
        let l = gal.size().x;
        p.galley(pos2(x + 23.0, rect.top() + 13.0 - gal.size().y / 2.0), gal, TEXTE);
        x += l + 44.0;
    }
    if vide {
        p.text(zone.center(), Align2::CENTER_CENTER, "La courbe apparaîtra pendant l'essai de chauffe", theme::police(13.0), theme::GRIS_CLAIR);
        return;
    }
    if g.series.is_empty() {
        p.text(zone.center(), Align2::CENTER_CENTER, "Aucun capteur de température lisible sur cet ordinateur", theme::police(13.0), theme::GRIS_CLAIR);
    }
    for s in &g.series {
        let pts: Vec<egui::Pos2> = s.points.iter().map(|(t, v)| pos2(px(*t), py(*v))).collect();
        if pts.len() >= 2 {
            p.add(Shape::line(pts, Stroke::new(2.2, c32(s.couleur))));
        }
    }
}

impl eframe::App for Appli {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::capture_essai(&ctx);
        self.recevoir();
        self.lancer_maj(&ctx);
        // plein écran pendant les essais 2D et 3D (entre les deux, l'essai suivant démarre avant ce test : pas de clignotement)
        let voulu = self.mesure_gpu.is_some();
        if voulu != self.plein_ecran {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(voulu));
            self.plein_ecran = voulu;
        }
        self.avancer_gpu(&ctx, frame);
        if self.occupe() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.mesure_gpu.is_some() {
            self.vue_plein_ecran(ui);
            return;
        }

        egui::Panel::top("bandeau").frame(Frame::new().fill(FOND)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            theme::bandeau(ui, NOM, "Mesure la puissance de l'ordinateur et dit à quoi il est bon", Icone::Materiel);
            ui.add_space(10.0);
            theme::onglets(
                ui,
                &mut self.onglet,
                &[("Essais", Icone::Lancer), ("Verdict", Icone::AJour), ("Chauffe", Icone::Thermo), ("Ordinateur", Icone::Station)],
            );
        });
        egui::Panel::bottom("pied")
            .frame(Frame::new().fill(theme::FOND2).inner_margin(Margin::symmetric(12, 7)).stroke(Stroke::new(1.0, BORD)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.occupe() {
                        if bouton(ui, Some(Icone::Arreter), "Arrêter les essais", true, true).clicked() {
                            self.arreter();
                        }
                    } else if bouton(ui, Some(Icone::Lancer), "Tout tester", !self.maj_en_cours, true).clicked() {
                        self.tout_tester();
                    }
                    let a_des_res = self.d.a_des_resultats();
                    if bouton(ui, Some(Icone::Enregistrer), "Rapport PDF", a_des_res, false).clicked() {
                        self.enregistrer_rapport();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if bouton(ui, Some(Icone::Fermer), "Fermer", true, false).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if bouton(ui, Some(Icone::Info), "À propos", true, false).clicked() {
                            self.a_propos = true;
                        }
                    });
                });
                if let Some((ok, m)) = &self.message {
                    ui.label(RichText::new(m).color(if *ok { theme::VERT } else { theme::ROUGE }).size(11.5));
                } else if let Some(t) = &self.travail {
                    let restants: Vec<&str> = self.file.iter().map(|e| e.nom()).collect();
                    let mut s = format!("En cours : {} ({:.0} s)", t.essai.nom(), t.debut.elapsed().as_secs_f32());
                    if !restants.is_empty() {
                        s.push_str(&format!(" — ensuite : {}", restants.join(", ")));
                    }
                    ui.label(RichText::new(s).color(GRIS).size(11.5));
                }
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(FOND).inner_margin(Margin { left: 14, right: 14, top: 12, bottom: 8 }))
            .show(ui, |ui| match self.onglet {
                1 => self.vue_verdict(ui),
                2 => self.vue_chauffe(ui),
                3 => self.vue_ordinateur(ui),
                _ => self.vue_essais(ui),
            });

        if self.a_propos {
            self.fenetre_a_propos(&ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(300));
        for (d, _) in &self.dossiers {
            disque::effacer_reste(d);
        }
    }
}

pub fn lancer() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(NOM)
            .with_inner_size([1000.0, 760.0])
            .with_min_inner_size([820.0, 600.0])
            .with_app_id("banc-essai-pc"),
        ..Default::default()
    };
    eframe::run_native(NOM, options, Box::new(|cc| Ok(Box::new(Appli::nouveau(cc)))))
}
