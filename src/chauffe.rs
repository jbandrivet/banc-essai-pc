//! Essai de chauffe : tous les cœurs à fond pendant plusieurs minutes, une mesure par seconde.
//! Si l'ordinateur chauffe trop, il baisse sa fréquence et la puissance mesurée descend.

use crate::infos;
use crate::verdict::ResChauffe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Echantillon {
    pub t: f64,
    /// unités de calcul par seconde, tous cœurs
    pub cpu: f64,
    pub freq: Option<f64>,
    pub temp_cpu: Option<f64>,
    pub temp_gpu: Option<f64>,
    /// images 3D par seconde (si la carte graphique chauffe aussi)
    pub gpu: Option<f64>,
}

/// Fait tourner l'essai ; `envoyer` reçoit un échantillon par seconde.
/// `garder_un_coeur` : laisse un cœur libre pour nourrir la carte graphique (comme un jeu).
pub fn essai(duree: Duration, garder_un_coeur: bool, stop: &AtomicBool, envoyer: &dyn Fn(Echantillon)) {
    let fin = Arc::new(AtomicBool::new(false));
    let compteur = Arc::new(AtomicU64::new(0));
    let n = infos::fils();
    let fils = crate::cpu::charger(fin.clone(), compteur.clone(), if garder_un_coeur && n > 1 { n - 1 } else { n });
    let sonde = infos::sonde_processeur();
    let sonde_g = infos::sonde_graphique();
    let nvidia = sonde_g.is_none() && infos::a_nvidia_smi();
    let t0 = Instant::now();
    let mut avant = (Instant::now(), 0u64);
    let mut n = 0u32;
    while t0.elapsed() < duree && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(1000).saturating_sub(avant.0.elapsed()));
        let maintenant = Instant::now();
        let c = compteur.load(Ordering::Relaxed);
        let cpu = (c - avant.1) as f64 / maintenant.duration_since(avant.0).as_secs_f64();
        avant = (maintenant, c);
        n += 1;
        let temp_gpu = match &sonde_g {
            Some(p) => infos::lire_temp(p),
            None if nvidia && n % 2 == 0 => infos::temp_nvidia(),
            None => None,
        };
        envoyer(Echantillon {
            t: t0.elapsed().as_secs_f64(),
            cpu,
            freq: infos::freq_moyenne(),
            temp_cpu: sonde.as_deref().and_then(infos::lire_temp),
            temp_gpu,
            gpu: None,
        });
    }
    fin.store(true, Ordering::Relaxed);
    for f in fils {
        let _ = f.join();
    }
}

fn moyenne(v: impl Iterator<Item = f64>) -> Option<f64> {
    let (s, n) = v.fold((0.0, 0), |(s, n), x| (s + x, n + 1));
    (n > 0).then(|| s / n as f64)
}

/// Rapport fin / début : meilleure moyenne sur 3 s dans le premier tiers, contre la moyenne du dernier quart.
fn stabilite(v: &[f64]) -> Option<f64> {
    if v.len() < 8 {
        return None;
    }
    let tiers = (v.len() / 3).max(3);
    let debut = v[..tiers].windows(3).map(|w| (w[0] + w[1] + w[2]) / 3.0).fold(0.0, f64::max);
    let fin = moyenne(v[v.len() - v.len() / 4..].iter().copied())?;
    (debut > 0.0).then(|| (fin / debut).min(1.0))
}

pub fn bilan(e: &[Echantillon]) -> Option<ResChauffe> {
    // la première seconde sert à démarrer les fils de calcul
    let e = if e.len() > 2 { &e[1..] } else { e };
    let cpu: Vec<f64> = e.iter().map(|x| x.cpu).collect();
    let gpu: Vec<f64> = e.iter().filter_map(|x| x.gpu).collect();
    let quart = (e.len() / 4).max(1);
    Some(ResChauffe {
        stabilite_cpu: stabilite(&cpu)?,
        stabilite_gpu: if gpu.len() * 2 > e.len() { stabilite(&gpu) } else { None },
        temp_max: e.iter().filter_map(|x| x.temp_cpu).reduce(f64::max),
        temp_gpu_max: e.iter().filter_map(|x| x.temp_gpu).reduce(f64::max),
        freq_debut: moyenne(e.iter().take(3).filter_map(|x| x.freq)),
        freq_fin: moyenne(e[e.len() - quart..].iter().filter_map(|x| x.freq)),
        duree_s: e.last().map(|x| x.t).unwrap_or(0.0),
    })
}
