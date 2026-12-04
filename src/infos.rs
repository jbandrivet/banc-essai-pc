//! Ce que l'on sait de l'ordinateur sans rien mesurer : processeur, mémoire, disques, système.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Disque {
    pub nom: String,
    pub modele: String,
    pub taille_go: f64,
    pub rotatif: bool,
    pub liaison: String,
}

#[derive(Clone, Debug, Default)]
pub struct Infos {
    pub machine: String,
    pub systeme: String,
    pub noyau: String,
    pub processeur: String,
    pub coeurs: usize,
    pub fils: usize,
    pub freq_max_mhz: Option<f64>,
    /// mémoire vue par Linux (un peu moins que l'installée : une part est réservée au matériel)
    pub ram_go: f64,
    /// mémoire installée, arrondie à la taille de barrettes la plus proche
    pub ram_installee_go: f64,
    pub ram_dispo_go: f64,
    pub cartes_graphiques: Vec<String>,
    pub disques: Vec<Disque>,
    pub portable: bool,
    pub sur_batterie: bool,
}

fn lire(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn fils() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

pub fn memoire_ko(cle: &str) -> Option<f64> {
    let m = fs::read_to_string("/proc/meminfo").ok()?;
    m.lines()
        .find(|l| l.starts_with(cle))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse::<f64>().ok())
}

/// Taille installée probable : la première taille courante au-dessus de ce que voit Linux (à 12 % près).
pub fn ram_installee(vue: f64) -> f64 {
    const TAILLES: [f64; 17] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 20.0, 24.0, 32.0, 40.0, 48.0, 64.0, 96.0, 128.0, 256.0];
    TAILLES.iter().copied().find(|t| *t >= vue && *t <= vue * 1.12).unwrap_or(vue)
}

pub fn collecter() -> Infos {
    let mut i = Infos::default();
    let fabricant = lire("/sys/class/dmi/id/sys_vendor").unwrap_or_default();
    let produit = lire("/sys/class/dmi/id/product_name").unwrap_or_default();
    let version = lire("/sys/class/dmi/id/product_version").unwrap_or_default();
    let mut m = format!("{fabricant} {produit}");
    if !version.is_empty() && !version.to_lowercase().contains("default") && !version.contains("O.E.M") && version.len() < 30 {
        m = format!("{m} ({version})");
    }
    i.machine = m.trim().to_string();
    if i.machine.is_empty() || i.machine.contains("To be filled") {
        i.machine = lire("/sys/class/dmi/id/board_name").unwrap_or_else(|| "NON".into());
    }
    i.systeme = lire("/etc/os-release")
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("PRETTY_NAME="))
                .map(|l| l.trim_start_matches("PRETTY_NAME=").trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "Linux".into());
    i.noyau = lire("/proc/sys/kernel/osrelease").unwrap_or_default();

    // Processeur
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut coeurs = std::collections::HashSet::new();
    let (mut phys, mut core) = (String::new(), String::new());
    for l in cpuinfo.lines() {
        let (k, v) = match l.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => {
                if !core.is_empty() {
                    coeurs.insert((phys.clone(), core.clone()));
                }
                phys.clear();
                core.clear();
                continue;
            }
        };
        match k {
            "model name" | "Model" | "Hardware" if i.processeur.is_empty() => i.processeur = v.to_string(),
            "physical id" => phys = v.to_string(),
            "core id" => core = v.to_string(),
            _ => {}
        }
    }
    if !core.is_empty() {
        coeurs.insert((phys, core));
    }
    i.processeur = i.processeur.split_whitespace().collect::<Vec<_>>().join(" ");
    for (a, b) in [("(R)", ""), ("(TM)", ""), ("(tm)", ""), (" CPU", ""), (" Processor", "")] {
        i.processeur = i.processeur.replace(a, b);
    }
    if let Some(p) = i.processeur.find(" @ ") {
        i.processeur.truncate(p);
    }
    i.fils = fils();
    i.coeurs = if coeurs.is_empty() { i.fils } else { coeurs.len() };
    i.freq_max_mhz = lire("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|k| k / 1000.0);

    i.ram_go = memoire_ko("MemTotal:").unwrap_or(0.0) / 1024.0 / 1024.0;
    i.ram_installee_go = ram_installee(i.ram_go);
    i.ram_dispo_go = memoire_ko("MemAvailable:").unwrap_or(0.0) / 1024.0 / 1024.0;
    i.cartes_graphiques = cartes_pci();
    i.disques = disques();

    for e in fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten() {
        let p = e.path();
        match lire(p.join("type")).as_deref() {
            Some("Battery") if lire(p.join("scope")).as_deref() != Some("Device") => i.portable = true,
            Some("Mains") if lire(p.join("online")).as_deref() == Some("0") => i.sur_batterie = true,
            _ => {}
        }
    }
    if !i.portable {
        i.sur_batterie = false;
    }
    i
}

/// Cartes graphiques vues sur le bus PCI (lspci si présent, sinon /sys).
fn cartes_pci() -> Vec<String> {
    if let Ok(s) = std::process::Command::new("lspci").output() {
        let t = String::from_utf8_lossy(&s.stdout);
        let v: Vec<String> = t
            .lines()
            .filter(|l| l.contains("VGA compatible") || l.contains("3D controller") || l.contains("Display controller"))
            .filter_map(|l| l.split_once(": ").map(|(_, n)| n.replace(" (rev ", " [rev ").split(" [rev ").next().unwrap_or(n).trim().to_string()))
            .collect();
        if !v.is_empty() {
            return v;
        }
    }
    let mut v = Vec::new();
    for e in fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten() {
        if lire(e.path().join("class")).is_some_and(|c| c.starts_with("0x03")) {
            let fab = match lire(e.path().join("vendor")).as_deref() {
                Some("0x10de") => "NVIDIA",
                Some("0x1002") => "AMD",
                Some("0x8086") => "Intel",
                _ => "Carte graphique",
            };
            v.push(format!("{fab} ({})", lire(e.path().join("device")).unwrap_or_default()));
        }
    }
    v
}

fn disques() -> Vec<Disque> {
    let mut v = Vec::new();
    for e in fs::read_dir("/sys/block").into_iter().flatten().flatten() {
        let nom = e.file_name().to_string_lossy().to_string();
        if ["loop", "ram", "zram", "dm-", "md", "sr", "fd", "nbd"].iter().any(|p| nom.starts_with(p)) {
            continue;
        }
        let p = e.path();
        let taille = lire(p.join("size")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) * 512.0 / 1e9;
        if taille < 1.0 {
            continue;
        }
        v.push(decrire_disque(&nom, &p, taille));
    }
    v.sort_by(|a, b| a.nom.cmp(&b.nom));
    v
}

fn decrire_disque(nom: &str, p: &Path, taille: f64) -> Disque {
    let modele = lire(p.join("device/model")).unwrap_or_else(|| "NON".into());
    let rotatif = lire(p.join("queue/rotational")).as_deref() == Some("1");
    let chemin = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_string();
    let liaison = if nom.starts_with("nvme") {
        "NVMe"
    } else if chemin.contains("/usb") {
        "USB"
    } else if nom.starts_with("mmcblk") {
        "carte SD / eMMC"
    } else if nom.starts_with("vd") || chemin.contains("virtio") {
        "virtuel"
    } else {
        "SATA"
    };
    Disque { nom: nom.to_string(), modele, taille_go: taille, // les clés USB se déclarent souvent « rotatives » à tort
        rotatif: rotatif && liaison != "USB",
        liaison: liaison.into() }
}

/// Disque physique qui porte le dossier donné.
pub fn disque_du_dossier(dossier: &Path) -> Option<Disque> {
    use std::os::unix::fs::MetadataExt;
    let dev = fs::metadata(dossier).ok()?.dev();
    let (maj, min) = (libc::major(dev), libc::minor(dev));
    let lien = fs::canonicalize(format!("/sys/dev/block/{maj}:{min}")).ok()?;
    // une partition : le disque est le dossier parent ; un volume (dm, md) : on prend son premier esclave
    let mut disque: PathBuf = if lien.join("partition").exists() { lien.parent()?.to_path_buf() } else { lien.clone() };
    for _ in 0..3 {
        let esclaves: Vec<_> = fs::read_dir(disque.join("slaves")).into_iter().flatten().flatten().collect();
        let Some(e) = esclaves.first() else { break };
        let l = fs::canonicalize(e.path()).ok()?;
        disque = if l.join("partition").exists() { l.parent()?.to_path_buf() } else { l };
    }
    let nom = disque.file_name()?.to_string_lossy().to_string();
    let taille = lire(disque.join("size")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) * 512.0 / 1e9;
    Some(decrire_disque(&nom, &Path::new("/sys/block").join(&nom), taille))
}

/// Dossiers où l'on peut lancer l'essai du disque : le dossier personnel puis les autres disques montés.
pub fn emplacements() -> Vec<(PathBuf, String)> {
    let mut v = Vec::new();
    if let Some(h) = std::env::var_os("HOME") {
        let h = PathBuf::from(h);
        let d = disque_du_dossier(&h).map(|d| format!(" — {} {}", d.liaison, d.modele)).unwrap_or_default();
        v.push((h, format!("Dossier personnel{d}")));
    }
    let montages = fs::read_to_string("/proc/mounts").unwrap_or_default();
    for l in montages.lines() {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() < 4 || !c[0].starts_with("/dev/") || c[0].starts_with("/dev/loop") {
            continue;
        }
        let point = c[1].replace("\\040", " ");
        if point.starts_with("/snap") || point.starts_with("/boot") || point == "/" || point.starts_with("/var/snap") || c[3].split(',').any(|o| o == "ro") {
            continue;
        }
        let p = PathBuf::from(&point);
        if v.iter().any(|(x, _)| *x == p) || !ecrivable(&p) {
            continue;
        }
        let d = disque_du_dossier(&p).map(|d| format!(" — {} {}", d.liaison, d.modele)).unwrap_or_default();
        v.push((p, format!("{point}{d}")));
    }
    v
}

fn ecrivable(p: &Path) -> bool {
    let c = std::ffi::CString::new(p.as_os_str().to_string_lossy().as_bytes()).unwrap_or_default();
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

/// Espace libre (octets) dans un dossier.
pub fn espace_libre(p: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(p.as_os_str().to_string_lossy().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

// ---------------------------------------------------------------------------
//  Capteurs : fréquence et températures
// ---------------------------------------------------------------------------

/// Fréquence moyenne actuelle des cœurs (MHz).
pub fn freq_moyenne() -> Option<f64> {
    let mut somme = 0.0;
    let mut n = 0;
    for e in fs::read_dir("/sys/devices/system/cpu").into_iter().flatten().flatten() {
        let nom = e.file_name().to_string_lossy().to_string();
        if !nom.starts_with("cpu") || !nom[3..].chars().all(|c| c.is_ascii_digit()) || nom.len() == 3 {
            continue;
        }
        if let Some(f) = lire(e.path().join("cpufreq/scaling_cur_freq")).and_then(|v| v.parse::<f64>().ok()) {
            somme += f / 1000.0;
            n += 1;
        }
    }
    (n > 0).then(|| somme / n as f64)
}

/// Fichier de température du processeur (hwmon coretemp/k10temp…, sinon zone thermique).
pub fn sonde_processeur() -> Option<PathBuf> {
    for e in fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten() {
        let nom = lire(e.path().join("name")).unwrap_or_default();
        if ["coretemp", "k10temp", "zenpower", "cpu_thermal", "cpu-thermal"].contains(&nom.as_str()) {
            let t1 = e.path().join("temp1_input");
            if t1.exists() {
                return Some(t1);
            }
        }
    }
    for e in fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten() {
        let t = lire(e.path().join("type")).unwrap_or_default();
        if ["x86_pkg_temp", "TCPU", "cpu-thermal", "cpu_thermal", "soc_thermal"].contains(&t.as_str()) {
            return Some(e.path().join("temp"));
        }
    }
    for e in fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten() {
        if lire(e.path().join("type")).as_deref() == Some("acpitz") {
            return Some(e.path().join("temp"));
        }
    }
    None
}

/// Fichier de température d'une carte graphique dédiée (AMD, nouveau).
pub fn sonde_graphique() -> Option<PathBuf> {
    for e in fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten() {
        let nom = lire(e.path().join("name")).unwrap_or_default();
        if ["amdgpu", "radeon", "nouveau"].contains(&nom.as_str()) {
            let t = e.path().join("temp1_input");
            if t.exists() {
                return Some(t);
            }
        }
    }
    None
}

pub fn lire_temp(p: &Path) -> Option<f64> {
    lire(p).and_then(|v| v.parse::<f64>().ok()).map(|m| m / 1000.0).filter(|t| *t > 0.0 && *t < 150.0)
}

/// Température d'une carte NVIDIA par nvidia-smi, si l'outil est là.
pub fn temp_nvidia() -> Option<f64> {
    let s = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=temperature.gpu", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&s.stdout).lines().next()?.trim().parse().ok()
}

pub fn a_nvidia_smi() -> bool {
    std::process::Command::new("nvidia-smi")
        .arg("-L")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
