//! Banc d'essai PC : processeur, mémoire, disque, carte graphique 2D/3D, connexion, chauffe,
//! et verdict par usage (jeu, station de travail, serveur, multimédia, bureautique).
//!
//!   banc-essai-pc              fenêtre
//!   banc-essai-pc --mesure     essais processeur, mémoire et disque sans fenêtre (valeurs brutes)
//!   banc-essai-pc --gpu        essais de la carte graphique sans fenêtre
//!   banc-essai-pc --connexion  essai de la connexion Internet
//!   banc-essai-pc --rapport    tous les essais sans fenêtre, rapport PDF

mod app;
mod chauffe;
mod cpu;
mod disque;
mod gpu;
mod gpu_extreme;
mod infos;
mod maj;
mod memoire;
mod pdf;
mod rapport;
mod reseau;
mod sans_fenetre;
mod theme;
mod verdict;

use std::sync::atomic::AtomicBool;

fn mesure_texte(dossier: Option<&String>) {
    let i = infos::collecter();
    println!("{} — {} ({} cœurs, {} fils), {:.1} Go", i.machine, i.processeur, i.coeurs, i.fils, i.ram_go);
    let stop = AtomicBool::new(false);
    let rien = |_: f32, t: String| eprintln!("  {t}");
    if let Some(c) = cpu::essai(&rien, &stop) {
        println!("Processeur : un cœur {:.0} points, tous {:.0} points (AVX2 : {})", c.score_un, c.score_tous, c.avx2);
        for k in 0..5 {
            println!("  {:<20} {:>10.1} {:>12.1}", cpu::NOYAUX[k], c.un[k], c.tous[k]);
        }
    }
    if let Some(r) = memoire::essai(&rien, &stop) {
        println!(
            "Mémoire : lecture {:.1} Go/s, écriture {:.1} Go/s, copie {:.1} Go/s, accès {:.1} ns → {:.0} points",
            r.lecture, r.ecriture, r.copie, r.latence_ns, r.score
        );
    }
    let d = dossier.map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(Into::into)).unwrap();
    match disque::essai(&d, &rien, &stop) {
        Ok(Some(r)) => println!(
            "Disque ({}) : écriture {:.0} Mo/s, lecture {:.0} Mo/s, {:.0} lectures 4 Ko/s, direct {} → {:.0} points",
            d.display(),
            r.ecriture,
            r.lecture,
            r.iops,
            r.direct,
            r.score
        ),
        Ok(None) => {}
        Err(e) => println!("Disque : {e}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--mesure") => mesure_texte(args.get(1)),
        Some("--gpu") => {
            if let Err(e) = sans_fenetre::mesure_gpu() {
                eprintln!("{e}");
            }
        }
        Some("--rapport") => {
            // --rapport [fichier.pdf] [--dossier D] [--chauffe secondes]
            let mut sortie = None;
            let mut dossier = None;
            let mut chauffe = 120;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--dossier" => {
                        dossier = args.get(i + 1).cloned();
                        i += 1;
                    }
                    "--chauffe" => {
                        chauffe = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(120);
                        i += 1;
                    }
                    a => sortie = Some(a.to_string()),
                }
                i += 1;
            }
            if let Err(e) = sans_fenetre::rapport_complet(sortie, dossier, chauffe) {
                eprintln!("Erreur : {e}");
                std::process::exit(1);
            }
        }
        Some("--connexion") => {
            let stop = AtomicBool::new(false);
            let dire = |f: f32, t: String| eprint!("\r\x1b[K  {:>3.0} %  {t}", f * 100.0);
            let r = reseau::essai(&dire, &stop);
            eprintln!();
            match r {
                Ok(Some(r)) => {
                    let d = rapport::Donnees { res: verdict::Resultats { reseau: Some(r), ..Default::default() }, ..Default::default() };
                    for (l, _) in d.lignes_resultat(rapport::Essai::Reseau) {
                        println!("{l}");
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        Some("--version") => println!("{} {}", app::NOM, app::VERSION),
        Some("-h") | Some("--help") | Some("--aide") => println!(
            "{} {}\n\n  banc-essai-pc                 fenêtre\n  banc-essai-pc --mesure [dossier]  essais processeur, mémoire, disque sans fenêtre\n  banc-essai-pc --gpu           essais de la carte graphique sans fenêtre (EGL)\n  banc-essai-pc --connexion     essai de la connexion Internet\n  banc-essai-pc --rapport [f.pdf] [--dossier D] [--chauffe s]  tous les essais sans fenêtre + rapport PDF",
            app::NOM,
            app::VERSION
        ),
        _ => {
            if let Err(e) = app::lancer() {
                eprintln!("Erreur : {e}");
                std::process::exit(1);
            }
        }
    }
}
