//! Essai du disque : écriture et lecture d'un gros fichier, puis lectures de 4 Ko au hasard.
//! Le fichier est écrit sans passer par le cache de Linux (O_DIRECT) quand c'est possible.

use std::alloc::{alloc, dealloc, Layout};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Références SSD NVMe d'un PC de jeu milieu de gamme récent = 1000 points.
pub const REF_LECTURE: f64 = 4000.0; // Mo/s
pub const REF_ECRITURE: f64 = 3000.0; // Mo/s
pub const REF_IOPS: f64 = 18000.0; // lectures de 4 Ko par seconde, une à la fois

#[derive(Clone, Debug, Default)]
pub struct ResDisque {
    pub dossier: String,
    pub disque: Option<crate::infos::Disque>,
    pub ecriture: f64,
    pub lecture: f64,
    pub iops: f64,
    pub taille_mo: usize,
    pub direct: bool,
    pub score: f64,
}

pub const NOM_FICHIER: &str = ".banc-essai-pc.tmp";

/// Tampon aligné sur 4096 octets (exigé par O_DIRECT).
struct Tampon {
    p: *mut u8,
    n: usize,
}

impl Tampon {
    fn nouveau(n: usize) -> Tampon {
        let p = unsafe { alloc(Layout::from_size_align(n, 4096).unwrap()) };
        assert!(!p.is_null());
        Tampon { p, n }
    }
    fn tranche(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.p, self.n) }
    }
}

impl Drop for Tampon {
    fn drop(&mut self) {
        unsafe { dealloc(self.p, Layout::from_size_align(self.n, 4096).unwrap()) }
    }
}

/// Supprime le fichier d'essai à la fin, même en cas d'erreur.
struct Nettoyage(PathBuf);
impl Drop for Nettoyage {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn ouvrir(chemin: &Path, ecrire: bool, direct: bool) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    if ecrire {
        o.write(true).create(true).truncate(true);
    } else {
        o.read(true);
    }
    if direct {
        o.custom_flags(libc::O_DIRECT);
    }
    o.open(chemin)
}

fn vider_cache(f: &File) {
    unsafe {
        libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
    }
}

pub fn essai(dossier: &Path, progres: &dyn Fn(f32, String), stop: &AtomicBool) -> Result<Option<ResDisque>, String> {
    let libre = crate::infos::espace_libre(dossier).ok_or("Impossible de lire l'espace libre de ce dossier")?;
    let taille: usize = if libre > 4 << 30 {
        1 << 30
    } else if libre > 2 << 30 {
        512 << 20
    } else if libre > 600 << 20 {
        128 << 20
    } else {
        return Err("Pas assez de place libre sur ce disque (il faut au moins 600 Mo)".into());
    };
    let chemin = dossier.join(NOM_FICHIER);
    let _nettoyage = Nettoyage(chemin.clone());
    let bloc = 4 << 20;
    let mut tampon = Tampon::nouveau(bloc);
    // données au hasard : certains SSD compressent les données répétitives
    let mut g = 0x9E37_79B9_7F4A_7C15u64;
    for c in tampon.tranche().chunks_exact_mut(8) {
        g ^= g << 13;
        g ^= g >> 7;
        g ^= g << 17;
        c.copy_from_slice(&g.to_le_bytes());
    }

    let mut r = ResDisque {
        dossier: dossier.display().to_string(),
        disque: crate::infos::disque_du_dossier(dossier),
        taille_mo: taille >> 20,
        ..Default::default()
    };

    // --- Écriture ---
    let (mut f, direct) = match ouvrir(&chemin, true, true) {
        Ok(f) => (f, true),
        Err(_) => (ouvrir(&chemin, true, false).map_err(|e| format!("Écriture impossible dans {} : {e}", dossier.display()))?, false),
    };
    r.direct = direct;
    let t0 = Instant::now();
    let mut ecrit = 0usize;
    while ecrit < taille {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // on change un mot par bloc pour que chaque bloc soit différent
        tampon.tranche()[..8].copy_from_slice(&(ecrit as u64).to_le_bytes());
        f.write_all(tampon.tranche()).map_err(|e| format!("Erreur d'écriture : {e}"))?;
        ecrit += bloc;
        if ecrit % (64 << 20) == 0 {
            progres(0.4 * ecrit as f32 / taille as f32, format!("Écriture d'un fichier de {} Mo", taille >> 20));
        }
    }
    f.sync_all().map_err(|e| format!("Erreur d'écriture : {e}"))?;
    r.ecriture = taille as f64 / t0.elapsed().as_secs_f64() / 1e6;
    vider_cache(&f);
    drop(f);

    // --- Lecture ---
    let mut f = ouvrir(&chemin, false, direct).map_err(|e| format!("Lecture impossible : {e}"))?;
    vider_cache(&f);
    let t0 = Instant::now();
    let mut lu = 0usize;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let n = f.read(tampon.tranche()).map_err(|e| format!("Erreur de lecture : {e}"))?;
        if n == 0 {
            break;
        }
        lu += n;
        if lu % (64 << 20) == 0 {
            progres(0.4 + 0.3 * lu as f32 / taille as f32, "Lecture du fichier".into());
        }
    }
    r.lecture = lu as f64 / t0.elapsed().as_secs_f64() / 1e6;

    // --- Petites lectures au hasard ---
    vider_cache(&f);
    progres(0.7, "Lectures de 4 Ko au hasard".into());
    let mut petit = Tampon::nouveau(4096);
    let pages = (taille / 4096) as u64;
    let t0 = Instant::now();
    let mut n = 0u64;
    let duree = Duration::from_secs(5);
    while t0.elapsed() < duree && n < 2_000_000 {
        g ^= g << 13;
        g ^= g >> 7;
        g ^= g << 17;
        let pos = (g % pages) * 4096;
        f.read_exact_at(petit.tranche(), pos).map_err(|e| format!("Erreur de lecture : {e}"))?;
        n += 1;
        if n % 2048 == 0 {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            progres(0.7 + 0.3 * (t0.elapsed().as_secs_f32() / duree.as_secs_f32()).min(1.0), "Lectures de 4 Ko au hasard".into());
        }
    }
    r.iops = n as f64 / t0.elapsed().as_secs_f64();
    drop(f);
    r.score = 1000.0 * crate::cpu::moyenne_geo(&[r.lecture / REF_LECTURE, r.ecriture / REF_ECRITURE, r.iops / REF_IOPS]);
    progres(1.0, "Terminé".into());
    Ok(Some(r))
}

/// Au cas où le logiciel aurait été fermé en plein essai.
pub fn effacer_reste(dossier: &Path) {
    let _ = std::fs::remove_file(dossier.join(NOM_FICHIER));
}
