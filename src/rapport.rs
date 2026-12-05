//! Données d'un passage complet (machine, résultats, verdict) et leur mise en texte,
//! communes à la fenêtre, au rapport PDF et au mode sans écran.

use crate::chauffe::Echantillon;

use crate::cpu;
use crate::gpu::InfoGl;
use crate::infos::Infos;
use crate::verdict::{self, Avis, Resultats, USAGES};

pub const NOM: &str = "Banc d'essai PC";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Essai {
    Cpu,
    Ram,
    Disque,
    G2d,
    G3d,
    G3x,
    Resol,
    Reseau,
    Chauffe,
}

pub const ESSAIS: [Essai; 9] = [Essai::Cpu, Essai::Ram, Essai::Disque, Essai::G2d, Essai::G3d, Essai::G3x, Essai::Resol, Essai::Reseau, Essai::Chauffe];

impl Essai {
    pub fn nom(self) -> &'static str {
        match self {
            Essai::Cpu => "Processeur",
            Essai::Ram => "Mémoire vive",
            Essai::Disque => "Disque",
            Essai::G2d => "Carte graphique 2D",
            Essai::G3d => "Carte graphique 3D",
            Essai::G3x => "Carte graphique 3D extrême",
            Essai::Resol => "Résolutions, de 720p à 8K",
            Essai::Reseau => "Connexion Internet",
            Essai::Chauffe => "Chauffe (baisse de puissance)",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Essai::Cpu => "Calculs typiques sur un cœur, puis sur tous les cœurs",
            Essai::Ram => "Débit en lecture, écriture, copie, et temps d'accès",
            Essai::Disque => "Gros fichier en écriture et lecture, puis petites lectures au hasard",
            Essai::G2d => "30 000 images transparentes par écran, puis 2 000 petits dessins séparés",
            Essai::G3d => "Scène de jeu en 1920 × 1080 : 300 objets texturés, 6 lampes, halo lumineux (3,7 millions de triangles)",
            Essai::G3x => "Scène très lourde en 3840 × 2160 pour les grosses cartes : 1 600 objets, ombres douces, 48 lampes, brume éclairée (79 millions de triangles par image)",
            Essai::Resol => "La scène extrême en 720p, 1080p, 1440p, 4K et 8K : jusqu'où la carte reste fluide (60 images/s) et jouable (30)",
            Essai::Reseau => "Liaison avec la box (câble ou Wi-Fi), temps de réponse, débit en réception et en envoi",
            Essai::Chauffe => "Tout à fond pendant plusieurs minutes : la puissance tient-elle ?",
        }
    }
}

/// Aspect d'une ligne de résultat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ton {
    Normal,
    Gris,
    Alerte,
    Vide,
}

#[derive(Default, Clone)]
pub struct Donnees {
    pub infos: Infos,
    pub gl: Option<InfoGl>,
    pub res: Resultats,
    pub erreurs: Vec<(Essai, String)>,
    pub echantillons: Vec<Echantillon>,
}

impl Donnees {
    pub fn points(&self, e: Essai) -> Option<f64> {
        match e {
            Essai::Cpu => self.res.cpu.as_ref().map(|r| r.score_tous),
            Essai::Ram => self.res.ram.as_ref().map(|r| r.score),
            Essai::Disque => self.res.disque.as_ref().map(|r| r.score),
            Essai::G2d => self.res.g2d.as_ref().map(|r| r.score),
            Essai::G3d => self.res.g3d.as_ref().map(|r| r.score),
            Essai::G3x => self.res.g3x.as_ref().map(|r| r.score),
            Essai::Resol | Essai::Reseau | Essai::Chauffe => None,
        }
    }

    pub fn erreur(&self, e: Essai) -> Option<&str> {
        self.erreurs.iter().find(|(x, _)| *x == e).map(|(_, m)| m.as_str())
    }

    pub fn lignes_resultat(&self, e: Essai) -> Vec<(String, Ton)> {
        let mut v = Vec::new();
        let mut t = |s: String, ton: Ton| v.push((virgule(&s), ton));
        match e {
            Essai::Cpu => {
                if let Some(r) = &self.res.cpu {
                    t(format!("Un cœur : {:.0} points    Tous les cœurs ({} fils) : {:.0} points", r.score_un, r.fils, r.score_tous), Ton::Normal);
                    t(format!("Les cœurs ensemble vont {:.1} fois plus vite qu'un seul", r.gain()), Ton::Gris);
                }
            }
            Essai::Ram => {
                if let Some(r) = &self.res.ram {
                    t(
                        format!("Lecture {:.1} Go/s   Écriture {:.1} Go/s   Copie {:.1} Go/s   Accès {:.0} ns", r.lecture, r.ecriture, r.copie, r.latence_ns),
                        Ton::Normal,
                    );
                    t(
                        format!(
                            "{:.0} Go installés, {:.0} Go libres au démarrage, essai sur {} Mo",
                            self.infos.ram_installee_go,
                            self.infos.ram_dispo_go,
                            r.taille_essai_mo * 2
                        ),
                        Ton::Gris,
                    );
                }
            }
            Essai::Disque => {
                if let Some(r) = &self.res.disque {
                    t(
                        format!(
                            "Écriture {} Mo/s   Lecture {} Mo/s   Petites lectures {} /s",
                            milliers(r.ecriture),
                            milliers(r.lecture),
                            milliers(r.iops)
                        ),
                        Ton::Normal,
                    );
                    let d = r
                        .disque
                        .as_ref()
                        .map(|d| format!("{} {} ({})", d.liaison, d.modele, if d.rotatif { "disque dur" } else { "sans pièce mobile" }))
                        .unwrap_or_default();
                    let cache = if r.direct { "" } else { "  — cache de Linux non contourné : valeurs approximatives" };
                    t(format!("{d}  — fichier de {} Mo dans {}{cache}", r.taille_mo, r.dossier), Ton::Gris);
                    if r.ecriture * 8.0 < r.lecture && !r.disque.as_ref().is_some_and(|d| d.rotatif) {
                        t(
                            "Écriture bien plus lente que la lecture : le SSD a peut-être sa mémoire rapide pleine. Refaire l'essai dans quelques minutes.".into(),
                            Ton::Alerte,
                        );
                    }
                }
            }
            Essai::G2d => {
                if let Some(r) = &self.res.g2d {
                    t(format!("{:.2} millions d'images transparentes/s   {} petits dessins/s", r.sprites_s / 1e6, milliers(r.dessins_s)), Ton::Normal);
                }
            }
            Essai::G3d => {
                if let Some(r) = &self.res.g3d {
                    t(format!("{:.1} images par seconde   {} millions de triangles/s", r.ips, milliers(r.triangles_s / 1e6)), Ton::Normal);
                }
            }
            Essai::G3x => {
                if let Some(r) = &self.res.g3x {
                    t(format!("{:.1} images par seconde   {} millions de triangles/s", r.ips, milliers(r.triangles_s / 1e6)), Ton::Normal);
                }
            }
            Essai::Resol => {
                if let Some(r) = &self.res.resol {
                    let l: Vec<String> = r
                        .ips
                        .iter()
                        .zip(crate::gpu_extreme::RESOLUTIONS)
                        .map(|(i, (nom, _, _))| match i {
                            Some(i) if *i < 10.0 => format!("{nom} : {i:.1}"),
                            Some(i) => format!("{nom} : {i:.0}"),
                            None => format!("{nom} : impossible"),
                        })
                        .collect();
                    t(format!("{}   (images par seconde)", l.join("   ")), Ton::Normal);
                    let (p, bon) = r.phrase();
                    t(p, if bon { Ton::Gris } else { Ton::Alerte });
                    for e in &r.erreurs {
                        t(e.clone(), Ton::Alerte);
                    }
                }
            }
            Essai::Reseau => {
                if let Some(r) = &self.res.reseau {
                    let ms = |v: f64| if v < 10.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") };
                    let mbits = |v: f64| if v < 10.0 { format!("{v:.1} Mbit/s") } else { format!("{} Mbit/s", milliers(v)) };
                    let internet = r.internet.as_ref().map(|p| format!("   Temps de réponse {}", ms(p.moyenne))).unwrap_or_default();
                    let envoi = r.envoi.map(mbits).unwrap_or_else(|| "non mesuré".into());
                    t(format!("Réception {}   Envoi {envoi}{internet}", mbits(r.reception)), Ton::Normal);
                    let mut l = if r.wifi {
                        let mut w = vec![format!("Wi-Fi{}", r.bande.map(|b| format!(" {b}")).unwrap_or_default())];
                        if let Some(s) = r.signal_dbm {
                            let q = if s >= -55.0 { "très bon" } else if s >= -67.0 { "bon" } else if s >= -75.0 { "moyen" } else { "faible" };
                            w.push(format!("signal {s:.0} dBm ({q})"));
                        }
                        if let Some(v) = r.liaison {
                            w.push(format!("liaison {v:.0} Mbit/s"));
                        }
                        w.join(", ")
                    } else {
                        format!("Câble{}", r.liaison.map(|v| format!(", liaison {v:.0} Mbit/s")).unwrap_or_default())
                    };
                    if let Some(b) = &r.box_ {
                        l.push_str(&format!(" — la box répond en {}", ms(b.moyenne)));
                    }
                    if let Some(p) = &r.internet {
                        if p.perte > 0.0 {
                            l.push_str(&format!(" — {:.0} % perdus", p.perte));
                        }
                    }
                    if r.serveur != "Cloudflare" {
                        l.push_str(&format!(" — réception mesurée chez {}", r.serveur));
                    }
                    t(l, Ton::Gris);
                    if let Some(m) = &r.remarque {
                        t(m.clone(), Ton::Alerte);
                    }
                    let charge: Vec<String> = [(r.charge_reception, "en réception"), (r.charge_envoi, "en envoi")]
                        .iter()
                        .filter_map(|(v, q)| v.map(|v| format!("{} {q}", ms(v))))
                        .collect();
                    if !charge.is_empty() {
                        t(format!("Temps de réponse quand la ligne est pleine : {}", charge.join(", ")), Ton::Gris);
                    }
                    for (bon, u) in r.usages() {
                        let s = if bon { format!("{}. {u}", r.niveau()) } else { u };
                        t(s, if bon { Ton::Gris } else { Ton::Alerte });
                    }
                    if !r.usages().iter().any(|(b, _)| *b) {
                        t(r.niveau().to_string(), Ton::Alerte);
                    }
                    for a in r.alertes() {
                        t(a, Ton::Alerte);
                    }
                }
            }
            Essai::Chauffe => {
                if let Some(c) = &self.res.chauffe {
                    t(phrase_chauffe(c), Ton::Normal);
                    let mut s = vec![format!("{:.0} s", c.duree_s)];
                    if let Some(tm) = c.temp_max {
                        s.push(format!("processeur jusqu'à {tm:.0} °C"));
                    }
                    if let Some(tg) = c.temp_gpu_max {
                        s.push(format!("carte graphique jusqu'à {tg:.0} °C"));
                    }
                    if let (Some(a), Some(b)) = (c.freq_debut, c.freq_fin) {
                        s.push(format!("fréquence {:.1} GHz au début, {:.1} GHz à la fin", a / 1000.0, b / 1000.0));
                    }
                    t(s.join(", "), Ton::Gris);
                }
            }
        }
        if v.is_empty() {
            v.push(("Pas encore fait".into(), Ton::Vide));
        }
        v
    }

    pub fn avis(&self) -> Vec<Avis> {
        USAGES.iter().map(|u| verdict::juger(*u, &self.infos, self.gl.as_ref(), &self.res)).collect()
    }

    pub fn lignes_infos(&self) -> Vec<(String, String)> {
        let i = &self.infos;
        let mut v = vec![
            ("Ordinateur".to_string(), format!("{}{}", i.machine, if i.portable { " (portable)" } else { "" })),
            ("Système".into(), format!("{} — noyau Linux {}", i.systeme, i.noyau)),
            (
                "Processeur".into(),
                format!(
                    "{} — {} cœurs, {} fils{}",
                    i.processeur,
                    i.coeurs,
                    i.fils,
                    i.freq_max_mhz.map(|f| virgule(&format!(", jusqu'à {:.1} GHz", f / 1000.0))).unwrap_or_default()
                ),
            ),
            ("Mémoire vive".into(), virgule(&format!("{:.0} Go ({:.1} Go utilisables)", i.ram_installee_go, i.ram_go))),
        ];
        for c in &i.cartes_graphiques {
            v.push(("Carte graphique".into(), c.clone()));
        }
        if let Some(g) = &self.gl {
            v.push(("Pilote OpenGL".into(), format!("{} — {}", g.carte, g.version)));
            if g.logiciel {
                v.push(("Attention".into(), "Affichage calculé par le processeur : aucun pilote graphique accéléré n'est actif".into()));
            }
        }
        for d in &i.disques {
            v.push((
                format!("Disque {}", d.nom),
                format!("{} — {:.0} Go, {}{}", d.modele, d.taille_go, d.liaison, if d.rotatif { ", disque dur (rotatif)" } else { "" }),
            ));
        }
        if i.portable {
            v.push(("Alimentation".into(), if i.sur_batterie { "Sur batterie".into() } else { "Sur secteur".into() }));
        }
        v
    }

    /// Rapport en texte simple (terminal).
    pub fn texte(&self) -> String {
        let mut s = format!("{NOM} {VERSION} — rapport\n{}\n\n", "=".repeat(40));
        s.push_str("ORDINATEUR\n");
        for (k, v) in self.lignes_infos() {
            s.push_str(&format!("  {k:<18} {v}\n"));
        }
        s.push_str("\nESSAIS (1000 points = PC de jeu milieu de gamme récent)\n");
        for e in ESSAIS {
            s.push_str(&format!("\n  {}\n", e.nom()));
            if let Some(err) = self.erreur(e) {
                s.push_str(&format!("    Erreur : {err}\n"));
            }
            for (l, _) in self.lignes_resultat(e) {
                s.push_str(&format!("    {l}\n"));
            }
            if let Some(p) = self.points(e) {
                s.push_str(&format!("    → {p:.0} points\n"));
            }
        }
        s.push_str("\nVERDICT\n");
        let avis = self.avis();
        s.push_str(&format!("  {}\n", verdict::resume(&avis)));
        for a in &avis {
            s.push_str(&format!("\n  {} : {}{}\n", a.usage.nom(), a.niveau(), a.note.map(|n| virgule(&format!(" ({n:.1}/10)"))).unwrap_or_default()));
            for (bon, r) in &a.raisons {
                s.push_str(&format!("    {} {r}\n", if *bon { "+" } else { "-" }));
            }
        }
        s
    }

    pub fn a_des_resultats(&self) -> bool {
        self.res.cpu.is_some() || self.res.ram.is_some() || self.res.disque.is_some() || self.res.g2d.is_some() || self.res.g3d.is_some() || self.res.g3x.is_some() || self.res.resol.is_some() || self.res.reseau.is_some()
    }
}

/// Détail du processeur pour le rapport : (travail, un cœur, tous les cœurs).
pub fn detail_cpu(r: &cpu::ResCpu) -> Vec<(&'static str, f64, f64)> {
    (0..5).map(|k| (cpu::NOYAUX[k], r.un[k], r.tous[k])).collect()
}

/// Virgule décimale française : « 2.7 GHz » → « 2,7 GHz » (seulement entre deux chiffres).
pub fn virgule(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    (0..c.len())
        .map(|i| if c[i] == '.' && i > 0 && i + 1 < c.len() && c[i - 1].is_ascii_digit() && c[i + 1].is_ascii_digit() { ',' } else { c[i] })
        .collect()
}

/// Nombre entier avec espaces entre les milliers : 6913000 → « 6 913 000 ».
pub fn milliers(x: f64) -> String {
    let n = format!("{:.0}", x.max(0.0));
    let mut s = String::new();
    for (i, ch) in n.chars().enumerate() {
        if i > 0 && (n.len() - i) % 3 == 0 {
            s.push('\u{202F}');
        }
        s.push(ch);
    }
    s
}

pub fn phrase_chauffe(c: &verdict::ResChauffe) -> String {
    let s = c.stabilite();
    let perte = (1.0 - s) * 100.0;
    let qui = match c.stabilite_gpu {
        Some(g) if g < c.stabilite_cpu => "la carte graphique",
        _ => "le processeur",
    };
    if s >= 0.95 {
        "Aucune baisse : l'ordinateur garde toute sa puissance en chauffant".into()
    } else if s >= 0.85 {
        format!("Légère baisse : {qui} perd {perte:.0} % en chauffant")
    } else if s >= 0.7 {
        format!("Baisse nette : {qui} perd {perte:.0} % en chauffant")
    } else {
        format!("Forte baisse : {qui} perd {perte:.0} % en chauffant (refroidissement insuffisant ?)")
    }
}

/// Une courbe d'un graphique de chauffe.
pub struct Serie {
    pub nom: &'static str,
    pub couleur: [u8; 3],
    pub points: Vec<(f64, f64)>,
}

/// Réglages d'un des deux graphiques de chauffe.
pub struct Graphe {
    pub titre: &'static str,
    pub aide: &'static str,
    pub unite: &'static str,
    pub min: f64,
    pub max: f64,
    pub pas: f64,
    /// zone colorée au-dessus de cette valeur (températures trop hautes)
    pub alerte: Option<(f64, &'static str)>,
    pub series: Vec<Serie>,
}

pub const C_PROC: [u8; 3] = [0xE5, 0x82, 0x2E];
pub const C_CARTE: [u8; 3] = [0x34, 0x65, 0xA4];

/// Les deux graphiques de l'essai de chauffe : puissance (%) puis température (°C).
pub fn graphes_chauffe(e: &[Echantillon]) -> [Graphe; 2] {
    let ign = if e.len() > 2 { 1 } else { 0 };
    let e2 = &e[ign.min(e.len())..];
    let m_cpu = e2.iter().map(|s| s.cpu).fold(0.0, f64::max).max(1e-9);
    let m_gpu = e2.iter().filter_map(|s| s.gpu).fold(0.0, f64::max).max(1e-9);
    let mut puissance = vec![Serie { nom: "Processeur", couleur: C_PROC, points: e2.iter().map(|s| (s.t, 100.0 * s.cpu / m_cpu)).collect() }];
    let g: Vec<(f64, f64)> = e2.iter().filter_map(|s| s.gpu.map(|v| (s.t, 100.0 * v / m_gpu))).collect();
    if !g.is_empty() {
        puissance.push(Serie { nom: "Carte graphique", couleur: C_CARTE, points: g });
    }
    let mut temp = Vec::new();
    let tc: Vec<(f64, f64)> = e.iter().filter_map(|s| s.temp_cpu.map(|v| (s.t, v))).collect();
    if !tc.is_empty() {
        temp.push(Serie { nom: "Processeur", couleur: C_PROC, points: tc });
    }
    let tg: Vec<(f64, f64)> = e.iter().filter_map(|s| s.temp_gpu.map(|v| (s.t, v))).collect();
    if !tg.is_empty() {
        temp.push(Serie { nom: "Carte graphique", couleur: C_CARTE, points: tg });
    }
    let haut = temp.iter().flat_map(|s| s.points.iter().map(|p| p.1)).fold(100.0, f64::max);
    [
        Graphe {
            titre: "Puissance",
            aide: "100 % = le meilleur moment de l'essai. Si la courbe descend, l'ordinateur ralentit parce qu'il chauffe.",
            unite: "%",
            min: 0.0,
            max: 110.0,
            pas: 20.0,
            alerte: None,
            series: puissance,
        },
        Graphe {
            titre: "Température",
            aide: "Au-delà de 95 °C, le processeur se protège en ralentissant.",
            unite: "°C",
            min: 20.0,
            max: ((haut + 5.0) / 10.0).ceil() * 10.0,
            pas: 20.0,
            alerte: Some((95.0, "très chaud")),
            series: temp,
        },
    ]
}

/// Date et heure locales, pour les noms de fichiers et l'en-tête du rapport.
pub fn date(format: &str) -> String {
    std::process::Command::new("date")
        .arg(format!("+{format}"))
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}
