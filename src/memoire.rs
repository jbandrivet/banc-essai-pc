//! Essai de la mémoire vive : lecture, écriture, copie (débit) et temps d'accès.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Références « PC de jeu milieu de gamme récent » (Go/s et ns) = 1000 points.
/// (mémoire DDR5 en double canal ; un i7-12700KF en DDR4 mesure 44 / 21 / 20 Go/s et 83 ns)
pub const REF_LECTURE: f64 = 60.0;
pub const REF_ECRITURE: f64 = 28.0;
pub const REF_COPIE: f64 = 27.0;
pub const REF_LATENCE: f64 = 85.0;

#[derive(Clone, Debug, Default)]
pub struct ResRam {
    pub lecture: f64,
    pub ecriture: f64,
    pub copie: f64,
    pub latence_ns: f64,
    pub score: f64,
    pub taille_essai_mo: usize,
}

fn decouper<'a>(v: &'a mut [u64], n: usize) -> Vec<&'a mut [u64]> {
    let t = v.len().div_ceil(n);
    v.chunks_mut(t).collect()
}

#[inline(never)]
fn somme(v: &[u64]) -> u64 {
    // 8 accumulateurs : le compilateur vectorise et la mémoire devient le seul frein
    let mut a = [0u64; 8];
    for c in v.chunks_exact(8) {
        for i in 0..8 {
            a[i] = a[i].wrapping_add(c[i]);
        }
    }
    a.iter().fold(0, |x, y| x.wrapping_add(*y))
}

/// Répète `travail` sur toutes les tranches en parallèle pendant `duree` ; renvoie Go/s.
fn debit(tranches: &mut [&mut [u64]], octets_par_passe: f64, duree: Duration, travail: &(dyn Fn(&mut [u64], usize) + Sync)) -> f64 {
    let t0 = Instant::now();
    let mut passes = 0usize;
    while t0.elapsed() < duree || passes < 2 {
        std::thread::scope(|s| {
            for (i, t) in tranches.iter_mut().enumerate() {
                s.spawn(move || travail(t, passes + i));
            }
        });
        passes += 1;
    }
    octets_par_passe * passes as f64 / t0.elapsed().as_secs_f64() / 1e9
}

pub fn essai(progres: &dyn Fn(f32, String), stop: &AtomicBool) -> Option<ResRam> {
    let dispo = crate::infos::memoire_ko("MemAvailable:").unwrap_or(2e6) * 1024.0;
    let octets = ((dispo / 5.0) as usize).clamp(64 << 20, 512 << 20);
    let mots = octets / 8;
    let fils = crate::infos::fils().min(16);
    let mut r = ResRam { taille_essai_mo: octets >> 20, ..Default::default() };
    let d = Duration::from_millis(1500);

    progres(0.0, format!("Préparation de {} Mo de mémoire", 2 * (octets >> 20)));
    let mut a: Vec<u64> = (0..mots as u64).collect();
    let mut b: Vec<u64> = vec![1; mots];
    if stop.load(Ordering::Relaxed) {
        return None;
    }

    progres(0.1, "Lecture".into());
    {
        let mut t = decouper(&mut a, fils);
        r.lecture = debit(&mut t, octets as f64, d, &|s, _| {
            std::hint::black_box(somme(s));
        });
    }
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    progres(0.3, "Écriture".into());
    {
        let mut t = decouper(&mut b, fils);
        r.ecriture = debit(&mut t, octets as f64, d, &|s, n| {
            s.fill(n as u64);
            std::hint::black_box(&s[0]);
        });
    }
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    progres(0.5, "Copie".into());
    {
        let t = a.len().div_ceil(fils);
        let t0 = Instant::now();
        let mut passes = 0usize;
        while t0.elapsed() < d || passes < 2 {
            std::thread::scope(|s| {
                for (x, y) in a.chunks(t).zip(b.chunks_mut(t)) {
                    s.spawn(move || {
                        y.copy_from_slice(x);
                        std::hint::black_box(&y[0]);
                    });
                }
            });
            passes += 1;
        }
        r.copie = octets as f64 * passes as f64 / t0.elapsed().as_secs_f64() / 1e9;
    }
    drop(b);
    if stop.load(Ordering::Relaxed) {
        return None;
    }

    progres(0.7, "Temps d'accès (sauts au hasard)".into());
    r.latence_ns = latence(&mut a);
    r.score = 1000.0
        * crate::cpu::moyenne_geo(&[
            r.lecture / REF_LECTURE,
            r.ecriture / REF_ECRITURE,
            r.copie / REF_COPIE,
            REF_LATENCE / r.latence_ns.max(1.0),
        ]);
    progres(1.0, "Terminé".into());
    Some(r)
}

/// Parcours d'une chaîne au hasard sur 128 Mo (une case par ligne de cache) : ns par saut.
fn latence(tampon: &mut [u64]) -> f64 {
    let lignes = (tampon.len() / 8).min(2 << 20); // au plus 2 M lignes de 64 octets = 128 Mo
    // permutation circulaire de Sattolo : un seul grand cycle
    let mut ordre: Vec<u32> = (0..lignes as u32).collect();
    let mut g = 0x2545_F491_4F6C_DD1Du64;
    for i in (1..lignes).rev() {
        g ^= g << 13;
        g ^= g >> 7;
        g ^= g << 17;
        let j = (g % i as u64) as usize;
        ordre.swap(i, j);
    }
    for i in 0..lignes {
        tampon[i * 8] = ordre[i] as u64 * 8;
    }
    drop(ordre);
    let mut p = 0usize;
    for _ in 0..lignes {
        p = tampon[p] as usize;
    }
    let sauts = 20_000_000usize;
    let t0 = Instant::now();
    for _ in 0..sauts {
        p = tampon[p] as usize;
    }
    let t = t0.elapsed().as_secs_f64();
    std::hint::black_box(p);
    t * 1e9 / sauts as f64
}
