//! Verdict par usage, à partir des points mesurés (1000 points = PC de jeu milieu de gamme récent).

use crate::cpu::ResCpu;
use crate::disque::ResDisque;
use crate::gpu::{InfoGl, Res2d, Res3d};
use crate::infos::Infos;
use crate::memoire::ResRam;
use crate::theme::Icone;

#[derive(Clone, Debug, Default)]
pub struct ResChauffe {
    /// performance de fin / performance du début (1 = aucune baisse)
    pub stabilite_cpu: f64,
    pub stabilite_gpu: Option<f64>,
    pub temp_max: Option<f64>,
    pub temp_gpu_max: Option<f64>,
    pub freq_debut: Option<f64>,
    pub freq_fin: Option<f64>,
    pub duree_s: f64,
}

impl ResChauffe {
    /// La plus mauvaise des deux stabilités (processeur, carte graphique).
    pub fn stabilite(&self) -> f64 {
        self.stabilite_cpu.min(self.stabilite_gpu.unwrap_or(1.0))
    }
}

#[derive(Default, Clone)]
pub struct Resultats {
    pub cpu: Option<ResCpu>,
    pub ram: Option<ResRam>,
    pub disque: Option<ResDisque>,
    pub g2d: Option<Res2d>,
    pub g3d: Option<Res3d>,
    /// scène 3D extrême (4K), facultative : quand elle est faite, elle compte pour moitié dans la note de jeu
    pub g3x: Option<Res3d>,
    pub resol: Option<crate::gpu_extreme::ResResol>,
    /// connexion Internet : donne des raisons en plus, sans changer la note (elle dépend de la box, pas de l'ordinateur)
    pub reseau: Option<crate::reseau::ResReseau>,
    pub chauffe: Option<ResChauffe>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Usage {
    Jeu,
    Station,
    Serveur,
    Multimedia,
    Bureautique,
}

pub const USAGES: [Usage; 5] = [Usage::Jeu, Usage::Station, Usage::Serveur, Usage::Multimedia, Usage::Bureautique];

impl Usage {
    pub fn nom(self) -> &'static str {
        match self {
            Usage::Jeu => "Jeux vidéo",
            Usage::Station => "Station de travail",
            Usage::Serveur => "Serveur",
            Usage::Multimedia => "Multimédia",
            Usage::Bureautique => "Bureautique",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Usage::Jeu => "Jeux récents en 3D, en Full HD",
            Usage::Station => "CAO, 3D, calcul, programmation, machines virtuelles",
            Usage::Serveur => "Partage de fichiers, sites, machines virtuelles, allumé jour et nuit",
            Usage::Multimedia => "Films, retouche photo, montage vidéo",
            Usage::Bureautique => "Internet, courrier, traitement de texte, tableur",
        }
    }
    pub fn icone(self) -> Icone {
        match self {
            Usage::Jeu => Icone::Jeu,
            Usage::Station => Icone::Station,
            Usage::Serveur => Icone::Serveur,
            Usage::Multimedia => Icone::Multimedia,
            Usage::Bureautique => Icone::Bureautique,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Avis {
    pub usage: Usage,
    pub note: Option<f64>,
    pub manque: Vec<&'static str>,
    pub raisons: Vec<(bool, String)>,
}

impl Avis {
    pub fn niveau(&self) -> &'static str {
        match self.note {
            None => "Pas encore testé",
            Some(n) if n >= 8.5 => "Excellent",
            Some(n) if n >= 7.0 => "Très bien",
            Some(n) if n >= 5.5 => "Bien",
            Some(n) if n >= 4.0 => "Juste",
            Some(_) => "Pas adapté",
        }
    }
}

/// Images par seconde d'une carte de 1000 points (classe RTX 4060) dans les jeux récents en réglages élevés,
/// d'après les essais publiés de ces jeux. Les réglages bas donnent environ deux fois plus d'images.
const JEUX_REF: [(&str, f64); 5] = [("720p", 95.0), ("1080p", 65.0), ("1440p", 47.0), ("4K", 25.0), ("8K", 7.0)];

/// En quelle résolution on peut jouer aux jeux récents, estimé à partir des points 3D.
pub fn estimation_jeux(points_3d: f64) -> Vec<(bool, String)> {
    let ips: Vec<f64> = JEUX_REF.iter().map(|(_, r)| r * points_3d / 1000.0).collect();
    let jusqua = |seuil: f64, facteur: f64| ips.iter().zip(JEUX_REF).filter(|(i, _)| **i * facteur >= seuil).map(|(_, r)| r.0).last();
    let (phrase, bon) = match (jusqua(60.0, 1.0), jusqua(30.0, 1.0)) {
        (Some(f), Some(j)) if f == j => (format!("en réglages élevés, fluide (60 images/s) jusqu'en {f}"), true),
        (Some(f), Some(j)) => (format!("en réglages élevés, fluide (60 images/s) jusqu'en {f}, jouable (30 images/s) jusqu'en {j}"), true),
        (None, Some(j)) => (format!("en réglages élevés, jouable (30 images/s) jusqu'en {j}, jamais fluide"), true),
        _ => match jusqua(30.0, 2.0) {
            Some(j) => (format!("trop lourds en réglages élevés ; en réglages bas, jouable jusqu'en {j}"), false),
            None => ("trop lourds même en réglages bas : seulement des jeux simples ou anciens".into(), false),
        },
    };
    let detail: Vec<String> = ips
        .iter()
        .zip(JEUX_REF)
        .take(4)
        .map(|(i, (nom, _))| if *i < 10.0 { format!("{nom} ≈ {}", format!("{i:.1}").replace('.', ",")) } else { format!("{nom} ≈ {i:.0}") })
        .collect();
    vec![
        (bon, format!("Jeux récents (estimation) : {phrase}")),
        (bon, format!("Images par seconde estimées en réglages élevés : {}", detail.join(", "))),
    ]
}

/// Première lettre en minuscule (« Fluide … 4K » → « fluide … 4K »).
fn minuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|p| p.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// Note d'un critère : 7/10 quand on atteint la cible, 10 au-delà de trois fois la cible.
fn note_critere(r: f64) -> f64 {
    if r < 1.0 {
        7.0 * r.max(0.0)
    } else {
        (10.0 - 3.0 / r).min(10.0)
    }
}

fn appreciation(r: f64) -> &'static str {
    if r >= 1.6 {
        "très au-dessus du nécessaire"
    } else if r >= 1.0 {
        "suffisant"
    } else if r >= 0.65 {
        "un peu juste"
    } else if r >= 0.35 {
        "insuffisant"
    } else {
        "très insuffisant"
    }
}

struct Calcul {
    somme: f64,
    poids: f64,
    plafond: f64,
    malus: f64,
    raisons: Vec<(bool, String)>,
    manque: Vec<&'static str>,
}

impl Calcul {
    fn nouveau() -> Self {
        Calcul { somme: 0.0, poids: 0.0, plafond: 10.0, malus: 0.0, raisons: Vec::new(), manque: Vec::new() }
    }
    fn critere(&mut self, poids: f64, valeur: f64, cible: f64, texte: String) {
        let r = valeur / cible;
        self.somme += poids * note_critere(r);
        self.poids += poids;
        self.raisons.push((r >= 1.0, format!("{texte} : {}", appreciation(r))));
    }
    fn plafonner(&mut self, max: f64, texte: String) {
        self.plafond = self.plafond.min(max);
        self.raisons.push((false, texte));
    }
}

pub fn juger(u: Usage, i: &Infos, gl: Option<&InfoGl>, r: &Resultats) -> Avis {
    let mut c = Calcul::nouveau();
    let besoin_cpu = true;
    let besoin_disque = true;
    let besoin_3d = matches!(u, Usage::Jeu | Usage::Station | Usage::Multimedia);
    let besoin_2d = matches!(u, Usage::Multimedia | Usage::Bureautique);
    let besoin_ram = matches!(u, Usage::Station);
    if besoin_cpu && r.cpu.is_none() {
        c.manque.push("Processeur");
    }
    if besoin_ram && r.ram.is_none() {
        c.manque.push("Mémoire");
    }
    if besoin_disque && r.disque.is_none() {
        c.manque.push("Disque");
    }
    if besoin_3d && r.g3d.is_none() {
        c.manque.push("Carte graphique 3D");
    }
    if besoin_2d && r.g2d.is_none() {
        c.manque.push("Carte graphique 2D");
    }
    if !c.manque.is_empty() {
        return Avis { usage: u, note: None, manque: c.manque, raisons: Vec::new() };
    }
    let cpu = r.cpu.as_ref().unwrap();
    let dq = r.disque.as_ref().unwrap();
    let ram_go = i.ram_installee_go;
    let logiciel = gl.is_some_and(|g| g.logiciel);
    let rotatif = dq.disque.as_ref().is_some_and(|d| d.rotatif);
    let ram_txt = |cible: f64| format!("Mémoire : {:.0} Go (il en faut {:.0} Go)", ram_go, cible);

    match u {
        Usage::Jeu => {
            let g3 = r.g3d.as_ref().unwrap();
            let s3 = match &r.g3x {
                Some(x) => {
                    let s = crate::cpu::moyenne_geo(&[g3.score, x.score]);
                    c.critere(0.5, s, 1000.0, format!("Carte graphique 3D ({:.0} points, scène normale {:.0} et extrême {:.0})", s, g3.score, x.score));
                    s
                }
                None => {
                    c.critere(0.5, g3.score, 1000.0, format!("Carte graphique 3D ({:.0} points)", g3.score));
                    g3.score
                }
            };
            if !logiciel {
                c.raisons.extend(estimation_jeux(s3));
            }
            if let Some(rs) = &r.resol {
                let (p, bon) = rs.phrase();
                c.raisons.push((bon, format!("Essai Résolutions, scène très lourde : {}", minuscule(&p))));
            }
            c.critere(0.2, cpu.score_un, 900.0, format!("Processeur sur un cœur ({:.0} points)", cpu.score_un));
            c.critere(0.1, cpu.score_tous, 700.0, format!("Processeur sur tous les cœurs ({:.0} points)", cpu.score_tous));
            c.critere(0.1, ram_go, 16.0, ram_txt(16.0));
            c.critere(0.1, dq.score, 300.0, format!("Disque ({:.0} points)", dq.score));
            if logiciel {
                c.plafonner(1.0, "Pas d'accélération 3D : l'image est calculée par le processeur (pilote graphique absent ?)".into());
            } else if g3.score < 150.0 {
                c.plafonner(3.0, "Seulement de petits jeux simples ou anciens".into());
            }
            if ram_go < 7.5 {
                c.plafonner(4.0, "Moins de 8 Go de mémoire : la plupart des jeux récents refusent de tourner".into());
            }
        }
        Usage::Station => {
            let ram = r.ram.as_ref().unwrap();
            let g3 = r.g3d.as_ref().unwrap();
            c.critere(0.4, cpu.score_tous, 1100.0, format!("Processeur sur tous les cœurs ({:.0} points)", cpu.score_tous));
            c.critere(0.15, cpu.score_un, 900.0, format!("Processeur sur un cœur ({:.0} points)", cpu.score_un));
            c.critere(0.2, ram_go, 32.0, ram_txt(32.0));
            c.critere(0.05, ram.score, 900.0, format!("Vitesse de la mémoire ({:.0} points)", ram.score));
            c.critere(0.1, dq.score, 700.0, format!("Disque ({:.0} points)", dq.score));
            c.critere(0.1, g3.score, 500.0, format!("Carte graphique 3D pour la CAO ({:.0} points)", g3.score));
            if ram_go < 15.0 {
                c.plafonner(5.0, "Moins de 16 Go de mémoire : vite à court pour de gros projets".into());
            }
            if logiciel {
                c.plafonner(4.0, "Pas d'accélération 3D : la CAO et la 3D seront très lentes".into());
            }
        }
        Usage::Serveur => {
            c.critere(0.3, cpu.score_tous, 700.0, format!("Processeur sur tous les cœurs ({:.0} points)", cpu.score_tous));
            c.critere(0.3, ram_go, 32.0, ram_txt(32.0));
            c.critere(0.25, dq.score, 400.0, format!("Disque ({:.0} points, {:.0} petites lectures/s)", dq.score, dq.iops));
            c.critere(0.15, i.coeurs as f64, 8.0, format!("{} cœurs (8 conseillés pour plusieurs machines virtuelles)", i.coeurs));
            if rotatif {
                c.plafonner(6.0, "Disque dur classique : lent dès qu'il y a beaucoup de petits fichiers".into());
            }
            c.raisons.push((true, "La carte graphique ne compte pas pour un serveur".into()));
        }
        Usage::Multimedia => {
            let g2 = r.g2d.as_ref().unwrap();
            let g3 = r.g3d.as_ref().unwrap();
            c.critere(0.3, cpu.score_tous, 800.0, format!("Processeur sur tous les cœurs ({:.0} points)", cpu.score_tous));
            c.critere(0.2, g2.score, 200.0, format!("Carte graphique 2D ({:.0} points)", g2.score));
            c.critere(0.15, g3.score, 200.0, format!("Carte graphique 3D, effets vidéo ({:.0} points)", g3.score));
            c.critere(0.15, ram_go, 16.0, ram_txt(16.0));
            c.critere(0.2, dq.score, 300.0, format!("Disque ({:.0} points)", dq.score));
            if ram_go < 7.5 {
                c.plafonner(4.0, "Moins de 8 Go de mémoire : la retouche et le montage seront pénibles".into());
            }
            if logiciel {
                c.plafonner(4.5, "Pas d'accélération graphique : les vidéos en haute définition peuvent saccader".into());
            }
        }
        Usage::Bureautique => {
            let g2 = r.g2d.as_ref().unwrap();
            c.critere(0.35, cpu.score_un, 450.0, format!("Processeur sur un cœur ({:.0} points)", cpu.score_un));
            c.critere(0.25, ram_go, 8.0, ram_txt(8.0));
            c.critere(0.25, dq.score, 150.0, format!("Disque ({:.0} points)", dq.score));
            c.critere(0.15, g2.score, 100.0, format!("Carte graphique 2D ({:.0} points)", g2.score));
            if rotatif {
                c.plafonner(6.0, "Disque dur classique : démarrage et ouverture des logiciels lents".into());
            }
            if ram_go < 3.5 {
                c.plafonner(3.0, "Moins de 4 Go de mémoire : un navigateur Internet récent suffit à la remplir".into());
            }
        }
    }

    if let Some(n) = &r.reseau {
        c.raisons.extend(raisons_connexion(u, n));
    }

    // Baisse de puissance quand l'ordinateur chauffe
    if let Some(ch) = &r.chauffe {
        // jeux et multimédia sollicitent la carte graphique ; les autres usages surtout le processeur
        let (s, quoi) = match (u, ch.stabilite_gpu) {
            (Usage::Jeu | Usage::Multimedia, Some(g)) if g < ch.stabilite_cpu => (g, "La carte graphique perd"),
            _ => (ch.stabilite_cpu, "Le processeur perd"),
        };
        let poids = match u {
            Usage::Station => 1.5,
            Usage::Jeu | Usage::Serveur | Usage::Multimedia => 1.0,
            Usage::Bureautique => 0.3,
        };
        if s < 0.9 {
            c.malus += ((0.9 - s) * 10.0 * poids).min(2.5);
            c.raisons.push((false, format!("{quoi} {:.0} % de sa puissance en chauffant", (1.0 - s) * 100.0)));
        } else if s < 0.97 {
            c.raisons.push((true, format!("{quoi} seulement {:.0} % en chauffant", (1.0 - s) * 100.0)));
        } else {
            c.raisons.push((true, "Garde toute sa puissance en chauffant".into()));
        }
        if let Some(t) = ch.temp_max {
            if t >= 95.0 && u != Usage::Bureautique {
                c.malus += 0.5;
                c.raisons.push((false, format!("Processeur très chaud en charge ({t:.0} °C) : ventilation à vérifier")));
            }
        }
    } else if !matches!(u, Usage::Bureautique) {
        c.raisons.push((false, "Essai de chauffe pas fait : la tenue dans la durée n'est pas vérifiée".into()));
    }

    let note = ((c.somme / c.poids.max(1e-9)) - c.malus).clamp(0.0, c.plafond);
    // les bons points d'abord
    c.raisons.sort_by_key(|(bon, _)| !*bon);
    Avis { usage: u, note: Some((note * 10.0).round() / 10.0), manque: Vec::new(), raisons: c.raisons }
}

/// Ce que la connexion Internet change pour un usage (sans compter dans la note).
fn raisons_connexion(u: Usage, n: &crate::reseau::ResReseau) -> Vec<(bool, String)> {
    let ping = n.internet.as_ref().map(|p| p.moyenne).unwrap_or(999.0);
    let perte = n.internet.as_ref().map(|p| p.perte).unwrap_or(0.0);
    let d = n.reception;
    let mut v = Vec::new();
    match u {
        Usage::Jeu => {
            if ping < 50.0 && perte < 2.0 {
                v.push((true, format!("Connexion : {ping:.0} ms de temps de réponse, bien pour les jeux en ligne")));
            } else {
                v.push((false, format!("Connexion : {ping:.0} ms de temps de réponse{}, gênant pour les jeux en ligne", if perte >= 2.0 { format!(" et {perte:.0} % perdus") } else { String::new() })));
            }
            if let Some(ch) = n.charge_max() {
                if ch > ping + 80.0 {
                    v.push((false, format!("Le temps de réponse monte à {ch:.0} ms quand quelqu'un télécharge dans la maison")));
                }
            }
            let h = 100e9 * 8.0 / (d.max(0.01) * 1e6) / 3600.0;
            let duree = if h < 1.0 { format!("{:.0} minutes", (h * 60.0).max(1.0)) } else { format!("{h:.1} heures") };
            v.push((h <= 3.0, format!("Un jeu de 100 Go se télécharge en {duree} environ")));
        }
        Usage::Multimedia => v.push(if d >= 25.0 {
            (true, format!("Connexion ({d:.0} Mbit/s) : assez pour les films en 4K"))
        } else if d >= 5.0 {
            (false, format!("Connexion ({d:.0} Mbit/s) : assez pour les films en HD, pas pour la 4K"))
        } else {
            (false, format!("Connexion ({d:.1} Mbit/s) : trop lente pour les films en HD"))
        }),
        Usage::Bureautique => v.push(if d >= 8.0 && n.envoi.unwrap_or(f64::INFINITY) >= 2.0 && ping < 150.0 {
            (true, "Connexion suffisante pour Internet, le courrier et les appels vidéo".into())
        } else {
            (false, "Connexion trop juste : pages lentes et appels vidéo qui saccadent".into())
        }),
        Usage::Serveur => {
            if let Some(e) = n.envoi {
                v.push((
                    e >= 50.0,
                    format!("Envoi {e:.0} Mbit/s : {} pour un serveur joignable depuis Internet", if e >= 50.0 { "bien" } else if e >= 10.0 { "juste" } else { "trop lent" }),
                ));
            }
        }
        Usage::Station => {}
    }
    v
}

/// Phrase de résumé : à quoi l'ordinateur est le plus adapté.
pub fn resume(avis: &[Avis]) -> String {
    let notes: Vec<&Avis> = avis.iter().filter(|a| a.note.is_some()).collect();
    if notes.is_empty() {
        return "Lancez les essais (bouton « Tout tester ») pour obtenir le verdict.".into();
    }
    let bons: Vec<&str> = notes.iter().filter(|a| a.note.unwrap() >= 5.5).map(|a| a.usage.nom()).collect();
    let mut s = if bons.is_empty() {
        "Cet ordinateur n'est vraiment bien pour aucun des usages testés.".to_string()
    } else {
        format!("Cet ordinateur convient bien pour : {}.", bons.join(", "))
    };
    let justes: Vec<&str> = notes
        .iter()
        .filter(|a| (4.0..5.5).contains(&a.note.unwrap()))
        .map(|a| a.usage.nom())
        .collect();
    if !justes.is_empty() {
        s.push_str(&format!(" Juste pour : {}.", justes.join(", ")));
    }
    if notes.len() < avis.len() {
        s.push_str(" Certains usages attendent encore des essais.");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeux_par_resolution() {
        for p in [180.0, 1000.0, 2300.0] {
            for (_, l) in estimation_jeux(p) {
                println!("{p:>6} : {l}");
            }
        }
        let iris = estimation_jeux(180.0);
        assert!(!iris[0].0 && iris[0].1.contains("en réglages bas, jouable jusqu'en 720p"));
        let rtx4060 = estimation_jeux(1000.0);
        assert!(rtx4060[0].1.contains("fluide (60 images/s) jusqu'en 1080p, jouable (30 images/s) jusqu'en 1440p"));
        let rtx5070ti = estimation_jeux(2300.0);
        assert!(rtx5070ti[0].1.contains("fluide (60 images/s) jusqu'en 1440p, jouable (30 images/s) jusqu'en 4K"));
        assert_eq!(minuscule("Fluide jusqu'en 4K"), "fluide jusqu'en 4K");
    }
}
