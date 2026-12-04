//! Essai du processeur : cinq petits travaux typiques, sur un cœur puis sur tous.

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

pub const NOYAUX: [&str; 5] = ["Nombres premiers", "Compression", "Tri de données", "Calcul de matrices", "Fractale"];

/// Vitesse de référence de chaque travail (unités/s) : PC de jeu milieu de gamme récent = 1000 points.
/// Calées le 2026-12-04 sur un i7-12700KF mesuré (même vitesse sur un cœur que la référence,
/// 1,13 fois plus rapide sur tous les cœurs, d'après les écarts habituels avec un Ryzen 5 7600).
pub const REF_UN: [f64; 5] = [4265.0, 4743.0, 978.0, 4304.0, 1281.0];
pub const REF_TOUS: [f64; 5] = [35620.0, 39870.0, 10470.0, 38330.0, 9850.0];

#[derive(Clone, Debug, Default)]
pub struct ResCpu {
    pub un: [f64; 5],
    pub tous: [f64; 5],
    pub score_un: f64,
    pub score_tous: f64,
    pub fils: usize,
    pub avx2: bool,
}

impl ResCpu {
    /// Combien de cœurs « pleins » le travail sur tous les cœurs représente.
    pub fn gain(&self) -> f64 {
        moyenne_geo(&std::array::from_fn::<f64, 5, _>(|k| self.tous[k] / self.un[k].max(1e-9)))
    }
}

pub fn moyenne_geo(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    (v.iter().map(|x| x.max(1e-12).ln()).sum::<f64>() / v.len() as f64).exp()
}

pub fn avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Mémoire de travail d'un fil d'exécution.
pub struct Atelier {
    crible: Vec<u8>,
    tri: Vec<u32>,
    a: Vec<f64>,
    b: Vec<f64>,
    c: Vec<f64>,
    octets: Vec<u64>,
    graine: u64,
    avx2: bool,
}

const N_CRIBLE: usize = 300_000;
const N_TRI: usize = 100_000;
const N_MAT: usize = 128;
const N_OCTETS: usize = 128 * 1024; // 1 Mo de mots de 64 bits

fn alea(g: &mut u64) -> u64 {
    *g ^= *g << 13;
    *g ^= *g >> 7;
    *g ^= *g << 17;
    *g
}

impl Atelier {
    pub fn nouveau(graine: u64) -> Self {
        let mut g = graine | 1;
        let a = (0..N_MAT * N_MAT).map(|_| (alea(&mut g) % 1000) as f64 / 1000.0).collect();
        let b = (0..N_MAT * N_MAT).map(|_| (alea(&mut g) % 1000) as f64 / 1000.0).collect();
        let octets = (0..N_OCTETS).map(|_| alea(&mut g)).collect();
        Atelier {
            crible: vec![0; N_CRIBLE],
            tri: vec![0; N_TRI],
            a,
            b,
            c: vec![0.0; N_MAT * N_MAT],
            octets,
            graine: g,
            avx2: avx2(),
        }
    }

    pub fn unite(&mut self, k: usize) -> u64 {
        match k {
            0 => self.premiers(),
            1 => self.hachage(),
            2 => self.trier(),
            3 => self.matrices(),
            _ => self.fractale(),
        }
    }

    fn premiers(&mut self) -> u64 {
        let c = &mut self.crible;
        c.fill(1);
        c[0] = 0;
        c[1] = 0;
        let mut i = 2;
        while i * i < N_CRIBLE {
            if c[i] != 0 {
                let mut j = i * i;
                while j < N_CRIBLE {
                    c[j] = 0;
                    j += i;
                }
            }
            i += 1;
        }
        black_box(c.iter().map(|&x| x as u64).sum())
    }

    /// Empreinte sur 4 voies, comme un compresseur ou un contrôle d'intégrité.
    fn hachage(&mut self) -> u64 {
        const P1: u64 = 0x9E37_79B1_85EB_CA87;
        const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
        let mut h = [self.graine, P1, P2, 0x1656_67B1_9E37_79F9];
        for _ in 0..4 {
            for m in self.octets.chunks_exact(4) {
                for l in 0..4 {
                    h[l] = (h[l] ^ m[l].wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
                }
            }
        }
        black_box(h[0] ^ h[1].rotate_left(7) ^ h[2].rotate_left(12) ^ h[3].rotate_left(18))
    }

    fn trier(&mut self) -> u64 {
        let mut g = self.graine;
        for x in self.tri.iter_mut() {
            *x = alea(&mut g) as u32;
        }
        self.graine = g;
        self.tri.sort_unstable();
        black_box(self.tri[N_TRI / 2] as u64)
    }

    fn matrices(&mut self) -> u64 {
        #[cfg(target_arch = "x86_64")]
        if self.avx2 {
            unsafe { matmul_avx2(&self.a, &self.b, &mut self.c) };
            return black_box(self.c[N_MAT + 3].to_bits());
        }
        matmul(&self.a, &self.b, &mut self.c);
        black_box(self.c[N_MAT + 3].to_bits())
    }

    fn fractale(&mut self) -> u64 {
        #[cfg(target_arch = "x86_64")]
        if self.avx2 {
            return black_box(unsafe { mandel_avx2() });
        }
        black_box(mandel())
    }
}

#[inline(always)]
fn matmul_corps(a: &[f64], b: &[f64], c: &mut [f64], fma: bool) {
    let n = N_MAT;
    c.fill(0.0);
    for i in 0..n {
        let ci = &mut c[i * n..(i + 1) * n];
        for k in 0..n {
            let aik = a[i * n + k];
            let bk = &b[k * n..(k + 1) * n];
            if fma {
                for (x, y) in ci.iter_mut().zip(bk) {
                    *x = aik.mul_add(*y, *x);
                }
            } else {
                for (x, y) in ci.iter_mut().zip(bk) {
                    *x += aik * y;
                }
            }
        }
    }
}

fn matmul(a: &[f64], b: &[f64], c: &mut [f64]) {
    matmul_corps(a, b, c, false)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn matmul_avx2(a: &[f64], b: &[f64], c: &mut [f64]) {
    matmul_corps(a, b, c, true)
}

#[inline(always)]
fn mandel_corps() -> u64 {
    let (l, h, max) = (160, 120, 200u32);
    let mut total = 0u64;
    for py in 0..h {
        let ci = -1.2 + 2.4 * py as f64 / h as f64;
        // 8 points à la fois pour laisser le compilateur vectoriser
        for px0 in (0..l).step_by(8) {
            let mut zr = [0.0f64; 8];
            let mut zi = [0.0f64; 8];
            let mut n = [0u32; 8];
            let cr: [f64; 8] = std::array::from_fn(|j| -2.2 + 3.2 * (px0 + j) as f64 / l as f64);
            for _ in 0..max {
                let mut actif = false;
                for j in 0..8 {
                    let r2 = zr[j] * zr[j];
                    let i2 = zi[j] * zi[j];
                    let dedans = r2 + i2 <= 4.0;
                    let nzi = 2.0 * zr[j] * zi[j] + ci;
                    let nzr = r2 - i2 + cr[j];
                    zr[j] = if dedans { nzr } else { zr[j] };
                    zi[j] = if dedans { nzi } else { zi[j] };
                    n[j] += dedans as u32;
                    actif |= dedans;
                }
                if !actif {
                    break;
                }
            }
            total += n.iter().map(|&x| x as u64).sum::<u64>();
        }
    }
    total
}

fn mandel() -> u64 {
    mandel_corps()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn mandel_avx2() -> u64 {
    mandel_corps()
}

/// Lance l'essai complet. `progres(fraction, texte)` ; `stop` arrête au plus vite.
pub fn essai(progres: &dyn Fn(f32, String), stop: &AtomicBool) -> Option<ResCpu> {
    let fils = crate::infos::fils();
    let mut r = ResCpu { fils, avx2: avx2(), ..Default::default() };
    let (d_un, d_tous) = (Duration::from_millis(900), Duration::from_millis(1400));
    let total = 10.0;
    let mut etape = 0.0;

    // Sur un seul cœur
    let mut at = Atelier::nouveau(0x1234_5678);
    for k in 0..5 {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        progres(etape / total, format!("Un seul cœur : {}", NOYAUX[k]));
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_millis(150) {
            at.unite(k);
        }
        let t0 = Instant::now();
        let mut n = 0u64;
        while t0.elapsed() < d_un {
            at.unite(k);
            n += 1;
        }
        r.un[k] = n as f64 / t0.elapsed().as_secs_f64();
        etape += 1.0;
    }

    // Sur tous les cœurs
    for k in 0..5 {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        progres(etape / total, format!("Tous les cœurs ({fils} fils) : {}", NOYAUX[k]));
        r.tous[k] = tous_les_coeurs(k, fils, d_tous);
        etape += 1.0;
    }
    r.score_un = 1000.0 * moyenne_geo(&std::array::from_fn::<f64, 5, _>(|k| r.un[k] / REF_UN[k]));
    r.score_tous = 1000.0 * moyenne_geo(&std::array::from_fn::<f64, 5, _>(|k| r.tous[k] / REF_TOUS[k]));
    progres(1.0, "Terminé".into());
    Some(r)
}

fn tous_les_coeurs(k: usize, fils: usize, duree: Duration) -> f64 {
    let fin = Arc::new(AtomicBool::new(false));
    let mesure = Arc::new(AtomicBool::new(false));
    let compte = Arc::new(AtomicU64::new(0));
    let depart = Arc::new(Barrier::new(fils + 1));
    let mut h = Vec::new();
    for f in 0..fils {
        let (fin, mesure, compte, depart) = (fin.clone(), mesure.clone(), compte.clone(), depart.clone());
        h.push(std::thread::spawn(move || {
            let mut at = Atelier::nouveau(0xABCD + f as u64 * 7919);
            depart.wait();
            while !fin.load(Ordering::Relaxed) {
                at.unite(k);
                if mesure.load(Ordering::Relaxed) {
                    compte.fetch_add(1, Ordering::Relaxed);
                }
            }
        }));
    }
    depart.wait();
    std::thread::sleep(Duration::from_millis(250));
    let t0 = Instant::now();
    mesure.store(true, Ordering::Relaxed);
    std::thread::sleep(duree);
    let n = compte.load(Ordering::Relaxed);
    let t = t0.elapsed().as_secs_f64();
    fin.store(true, Ordering::Relaxed);
    for x in h {
        let _ = x.join();
    }
    n as f64 / t
}

/// Charge tous les cœurs jusqu'à `stop` (essai de chauffe). Chaque unité terminée ajoute 1 au compteur.
pub fn charger(stop: Arc<AtomicBool>, compteur: Arc<AtomicU64>, fils: usize) -> Vec<std::thread::JoinHandle<()>> {
    (0..fils.max(1))
        .map(|f| {
            let (stop, compteur) = (stop.clone(), compteur.clone());
            std::thread::spawn(move || {
                let mut at = Atelier::nouveau(0x5151 + f as u64 * 104_729);
                while !stop.load(Ordering::Relaxed) {
                    at.unite(3);
                    compteur.fetch_add(1, Ordering::Relaxed);
                }
            })
        })
        .collect()
}
