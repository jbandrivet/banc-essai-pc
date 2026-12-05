//! Mise à jour automatique depuis la page GitHub du programme.
//!
//! Au démarrage, on lit la dernière version publiée (par curl, pour ne pas alourdir le programme).
//! Quand le programme a été installé par le paquet .deb, la nouvelle version est installée en silence
//! par /usr/libexec/banc-essai-pc/auto-maj (pkexec, permis sans mot de passe à la personne devant
//! l'ordinateur) — mais jamais pendant un essai, pour ne pas fausser les mesures.
//! L'exécutable portable, lui, signale seulement la nouvelle version.

use std::path::Path;
use std::process::{Command, Stdio};

pub const PAGE: &str = "github.com/jbandrivet/banc-essai-pc";
const URL_DERNIERE: &str = "https://api.github.com/repos/jbandrivet/banc-essai-pc/releases/latest";
const AUTO_MAJ: &str = "/usr/libexec/banc-essai-pc/auto-maj";
const ACTION: &str = "org.bancessaipc.automaj";

/// Le programme lancé est-il celui installé par le paquet (et donc capable de se mettre à jour) ?
pub fn installe_par_paquet() -> bool {
    Path::new(AUTO_MAJ).exists() && std::env::current_exe().is_ok_and(|e| e == Path::new("/usr/bin/banc-essai-pc"))
}

pub fn version_valide(v: &str) -> bool {
    !v.is_empty() && !v.starts_with('.') && v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub fn plus_recente(a: &str, b: &str) -> bool {
    let lire = |v: &str| -> Vec<u64> { v.split('.').map(|x| x.parse().unwrap_or(0)).collect() };
    let (mut a, mut b) = (lire(a), lire(b));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Numéro de la dernière version publiée sur GitHub, sans le « v ».
pub fn derniere_version() -> Option<String> {
    let sortie = Command::new("curl")
        .args(["-fsSL", "-m", "10", "--proto", "=https", "-H", "Accept: application/vnd.github+json", "-A"])
        .arg(concat!("banc-essai-pc/", env!("CARGO_PKG_VERSION")))
        .arg(URL_DERNIERE)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !sortie.status.success() {
        return None;
    }
    version_dans(&String::from_utf8_lossy(&sortie.stdout))
}

/// Lit « "tag_name": "v1.2.0" » dans la réponse de GitHub.
fn version_dans(json: &str) -> Option<String> {
    let reste = &json[json.find("\"tag_name\"")? + "\"tag_name\"".len()..];
    let reste = &reste[reste.find('"')? + 1..];
    let v = reste[..reste.find('"')?].trim_start_matches('v').to_owned();
    version_valide(&v).then_some(v)
}

fn permise() -> bool {
    Command::new("pkcheck")
        .args(["--action-id", ACTION, "--process", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Installe la version donnée (à appeler hors du fil de l'interface).
pub fn installer(version: &str) -> Result<(), String> {
    if !permise() {
        return Err("droits refusés".into());
    }
    let sortie = Command::new("pkexec").args([AUTO_MAJ, version]).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if sortie.status.success() {
        return Ok(());
    }
    let erreur = String::from_utf8_lossy(&sortie.stderr);
    Err(erreur.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("échec").trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparaison_des_versions() {
        assert!(plus_recente("1.3.0", "1.2.0"));
        assert!(plus_recente("1.10.0", "1.9.3"));
        assert!(plus_recente("2", "1.9.9"));
        assert!(!plus_recente("1.2.0", "1.2.0"));
        assert!(!plus_recente("1.2", "1.2.0"));
        assert!(!plus_recente("1.1.1", "1.2.0"));
    }

    #[test]
    fn versions_refusees() {
        assert!(version_valide("1.2.0"));
        assert!(!version_valide(""));
        assert!(!version_valide("1.2.0;rm"));
        assert!(!version_valide("-1"));
        assert!(!version_valide(".1"));
    }

    #[test]
    fn lecture_de_la_reponse() {
        let json = r#"{"url":"x","tag_name": "v1.3.0","name":"Banc d'essai PC 1.3.0"}"#;
        assert_eq!(version_dans(json).as_deref(), Some("1.3.0"));
        assert_eq!(version_dans(r#"{"tag_name":"v1.3.0;rm -rf"}"#), None);
        assert_eq!(version_dans("{}"), None);
    }
}
