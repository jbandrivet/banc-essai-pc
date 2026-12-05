//! Essai de la connexion : liaison avec la box (câble ou Wi-Fi), temps de réponse de la box et d'Internet,
//! débit en réception et en envoi, et temps de réponse quand la ligne est chargée.
//!
//! Les débits sont mesurés avec le serveur de mesure public de Cloudflare (speed.cloudflare.com),
//! par curl comme la mise à jour, avec quatre transferts en même temps. Rien d'autre n'est envoyé
//! que des octets sans signification. Cloudflare refuse un moment quand on mesure trop souvent :
//! la réception passe alors par le fichier d'essai d'OVH.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const URL_RECEPTION: &str = "https://speed.cloudflare.com/__down?bytes=";
const URL_ENVOI: &str = "https://speed.cloudflare.com/__up";
const URL_OVH: &str = "https://proof.ovh.net/files/1Gb.dat";
/// Adresse jointe pour le temps de réponse d'Internet (même réseau que le serveur de mesure).
const CIBLE_INTERNET: &str = "1.1.1.1";
const FLUX: usize = 4;
/// Réception : chaque transfert demande presque 100 Mo (le maximum permis) et il est coupé au bout de ce temps.
const TAILLE_RECEPTION: usize = 99_999_999;
const DUREE_RECEPTION: u32 = 8;
/// Envoi : un premier petit tour, puis des tours taillés pour durer environ 3 s, jusqu'à 50 Mo par transfert.
const ENVOI_MIN: usize = 250_000;
const ENVOI_MAX: usize = 50_000_000;
const ENVOI_VISE: f64 = 3.0;
/// Un tour d'envoi qui dure au moins ce temps donne une mesure fiable : on s'arrête là.
const TOUR_SUFFISANT: f64 = 2.0;
const DUREE_MAX_ENVOI: f64 = 12.0;

#[derive(Clone, Debug, Default)]
pub struct Ping {
    /// temps de réponse moyen (ms)
    pub moyenne: f64,
    /// écart d'une réponse à l'autre (ms)
    pub gigue: f64,
    /// paquets perdus (%)
    pub perte: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ResReseau {
    pub interface: String,
    pub wifi: bool,
    /// vitesse de la liaison avec la box (Mbit/s) : celle du câble, ou celle du Wi-Fi à cet instant
    pub liaison: Option<f64>,
    /// bande Wi-Fi (« 2,4 GHz », « 5 GHz », « 6 GHz »)
    pub bande: Option<&'static str>,
    pub signal_dbm: Option<f64>,
    pub box_: Option<Ping>,
    pub internet: Option<Ping>,
    /// débits (Mbit/s)
    pub reception: f64,
    /// None quand le serveur a refusé la mesure de l'envoi (voir `remarque`)
    pub envoi: Option<f64>,
    /// serveur qui a servi pour la réception
    pub serveur: &'static str,
    pub remarque: Option<String>,
    /// temps de réponse d'Internet pendant la réception et pendant l'envoi (ms, médiane)
    pub charge_reception: Option<f64>,
    pub charge_envoi: Option<f64>,
}

impl ResReseau {
    /// Le pire temps de réponse sous charge.
    pub fn charge_max(&self) -> Option<f64> {
        match (self.charge_reception, self.charge_envoi) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    /// Ce que la connexion permet, et ce pour quoi elle est trop juste : (bon, texte).
    pub fn usages(&self) -> Vec<(bool, String)> {
        let ping = self.internet.as_ref().map(|p| p.moyenne).unwrap_or(999.0);
        let perte = self.internet.as_ref().map(|p| p.perte).unwrap_or(0.0);
        let gigue = self.internet.as_ref().map(|p| p.gigue).unwrap_or(0.0);
        // envoi pas mesuré : on ne juge pas ce qui en dépend
        let envoi = self.envoi.unwrap_or(f64::NAN);
        let v = [
            (Some(self.reception >= 25.0), "films en 4K"),
            (Some(self.reception >= 5.0), "films en HD"),
            (self.envoi.map(|_| self.reception >= 3.0 && envoi >= 2.0 && ping < 150.0), "appels vidéo"),
            (Some(ping < 50.0 && perte < 2.0 && gigue < 15.0), "jeux en ligne"),
            (self.envoi.map(|_| envoi >= 20.0), "envoi de gros fichiers"),
        ];
        let oui: Vec<&str> = v.iter().filter(|x| x.0 == Some(true)).map(|x| x.1).collect();
        let non: Vec<&str> = v.iter().filter(|x| x.0 == Some(false)).map(|x| x.1).collect();
        let mut r = Vec::new();
        if !oui.is_empty() {
            r.push((true, format!("Suffit pour : {}", oui.join(", "))));
        }
        if !non.is_empty() {
            r.push((false, format!("Trop juste pour : {}", non.join(", "))));
        }
        r
    }

    /// Une appréciation d'ensemble en un mot.
    pub fn niveau(&self) -> &'static str {
        let ping = self.internet.as_ref().map(|p| p.moyenne).unwrap_or(999.0);
        let envoi = self.envoi.unwrap_or(f64::INFINITY);
        if self.reception >= 300.0 && envoi >= 100.0 && ping < 20.0 {
            "Excellente connexion"
        } else if self.reception >= 100.0 && envoi >= 20.0 && ping < 35.0 {
            "Très bonne connexion"
        } else if self.reception >= 25.0 && envoi >= 5.0 && ping < 60.0 {
            "Bonne connexion"
        } else if self.reception >= 8.0 && envoi >= 1.0 && ping < 120.0 {
            "Connexion moyenne"
        } else {
            "Connexion faible"
        }
    }

    /// Ce qui cloche, en mots simples.
    pub fn alertes(&self) -> Vec<String> {
        let mut a = Vec::new();
        if let Some(p) = &self.internet {
            if p.perte >= 1.0 {
                a.push(format!("{:.0} % des messages perdus en route : connexion instable", p.perte));
            }
            if p.gigue >= 15.0 {
                a.push(format!("Temps de réponse irrégulier (± {:.0} ms) : ces à-coups gênent les jeux et les appels", p.gigue));
            }
        }
        if let Some(p) = &self.box_ {
            if p.perte >= 1.0 || p.moyenne > 30.0 {
                let ou = if self.wifi { "Wi-Fi" } else { "réseau de la maison" };
                a.push(format!("La box répond mal ({:.0} ms, {:.0} % perdus) : le {ou} gêne la connexion", p.moyenne, p.perte));
            }
        }
        if let (Some(c), Some(p)) = (self.charge_max(), &self.internet) {
            if c > p.moyenne + 80.0 {
                a.push(format!(
                    "Le temps de réponse monte à {c:.0} ms quand la ligne est chargée : appels vidéo et jeux saccadent pendant un téléchargement"
                ));
            }
        }
        if !self.wifi {
            if let Some(l) = self.liaison {
                if l <= 100.0 && self.reception > 0.8 * l {
                    a.push(format!(
                        "Câble limité à {l:.0} Mbit/s : la connexion va plus vite que lui. Changer le câble (catégorie 5e ou mieux) ou la prise"
                    ));
                }
            }
        }
        if let Some(s) = self.signal_dbm {
            if s < -70.0 {
                a.push(format!("Signal Wi-Fi faible ({s:.0} dBm) : se rapprocher de la box ou passer par un câble"));
            }
        }
        if self.wifi {
            if let Some(l) = self.liaison {
                if self.reception > 0.6 * l && l < 300.0 {
                    a.push(format!("Le Wi-Fi ({l:.0} Mbit/s) freine la connexion : un câble irait plus vite"));
                }
            }
        }
        a
    }
}

/// Interface par laquelle passe Internet, et adresse de la box (/proc/net/route).
fn route_par_defaut() -> Option<(String, Option<String>)> {
    let t = std::fs::read_to_string("/proc/net/route").ok()?;
    let mut meilleure: Option<(u32, String, u32)> = None;
    for l in t.lines().skip(1) {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() < 8 || c[1] != "00000000" || c[7] != "00000000" {
            continue;
        }
        let passerelle = u32::from_str_radix(c[2], 16).unwrap_or(0);
        let metrique: u32 = c[6].parse().unwrap_or(u32::MAX);
        if meilleure.as_ref().is_none_or(|m| metrique < m.0) {
            meilleure = Some((metrique, c[0].to_string(), passerelle));
        }
    }
    let (_, interface, p) = meilleure?;
    let box_ = (p != 0).then(|| {
        let o = p.to_le_bytes();
        format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3])
    });
    Some((interface, box_))
}

fn commande(prog: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(prog).args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Premier nombre d'un texte (« 433 Mb/s » → 433).
fn nombre(s: &str) -> Option<f64> {
    let d: String = s.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    d.parse().ok()
}

fn bande(mhz: f64) -> Option<&'static str> {
    match mhz as u32 {
        2400..=2500 => Some("2,4 GHz"),
        4900..=5900 => Some("5 GHz"),
        5925..=7125 => Some("6 GHz"),
        _ => None,
    }
}

/// Câble ou Wi-Fi, vitesse de la liaison, bande et signal.
fn liaison(r: &mut ResReseau) {
    let base = format!("/sys/class/net/{}", r.interface);
    r.wifi = std::path::Path::new(&format!("{base}/wireless")).exists() || std::path::Path::new(&format!("{base}/phy80211")).exists();
    if !r.wifi {
        r.liaison = std::fs::read_to_string(format!("{base}/speed")).ok().and_then(|s| nombre(&s)).filter(|v| *v > 0.0);
        return;
    }
    // signal : /proc/net/wireless (« wlo1: 0000   59.  -51.  -256 … »)
    if let Ok(t) = std::fs::read_to_string("/proc/net/wireless") {
        for l in t.lines() {
            if let Some(reste) = l.trim_start().strip_prefix(&format!("{}:", r.interface)) {
                r.signal_dbm = reste.split_whitespace().nth(2).and_then(nombre).filter(|v| *v < 0.0);
            }
        }
    }
    // vitesse et bande : NetworkManager, quand il est là
    if let Some(t) = commande("nmcli", &["-g", "CAPABILITIES.SPEED", "device", "show", &r.interface]) {
        r.liaison = nombre(&t).filter(|v| *v > 0.0);
    }
    if let Some(t) = commande("nmcli", &["-t", "-f", "IN-USE,FREQ,SIGNAL", "device", "wifi", "list", "ifname", &r.interface, "--rescan", "no"]) {
        if let Some(l) = t.lines().find(|l| l.starts_with('*')) {
            let c: Vec<&str> = l.split(':').collect();
            r.bande = c.get(1).and_then(|f| nombre(f)).and_then(bande);
        }
    }
}

/// Temps de réponse par ping (n essais, un tous les 0,2 s).
fn ping(cible: &str, n: u32) -> Option<Ping> {
    let n = n.to_string();
    let o = Command::new("ping")
        .args(["-n", "-q", "-c", &n, "-i", "0.2", "-W", "1", cible])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout);
    let perte = t.lines().find(|l| l.contains("packet loss"))?.split(',').find(|c| c.contains("packet loss")).and_then(nombre)?;
    // « rtt min/avg/max/mdev = 3.483/4.280/5.009/0.484 ms »
    let v: Vec<f64> = match t.lines().find(|l| l.contains("min/avg/max")) {
        Some(l) => l.split('=').nth(1)?.trim().trim_end_matches("ms").split('/').filter_map(nombre).collect(),
        None => return Some(Ping { moyenne: f64::NAN, gigue: 0.0, perte }),
    };
    Some(Ping { moyenne: *v.get(1)?, gigue: *v.get(3).unwrap_or(&0.0), perte })
}

/// Temps de connexion TCP, quand ping n'est pas permis.
fn ping_tcp(cible: &str) -> Option<Ping> {
    use std::net::{SocketAddr, TcpStream};
    let a: SocketAddr = format!("{cible}:443").parse().ok()?;
    let mut t = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        if TcpStream::connect_timeout(&a, Duration::from_secs(2)).is_ok() {
            t.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    if t.is_empty() {
        return None;
    }
    let moyenne = t.iter().sum::<f64>() / t.len() as f64;
    let gigue = (t.iter().map(|x| (x - moyenne).powi(2)).sum::<f64>() / t.len() as f64).sqrt();
    Some(Ping { moyenne, gigue, perte: 100.0 * (5 - t.len()) as f64 / 5.0 })
}

/// Ping qui tourne pendant un transfert ; ses temps sont relevés au fil de l'eau.
struct PingFond {
    enfant: Child,
    temps: Arc<Mutex<Vec<f64>>>,
}

impl PingFond {
    fn lancer() -> Option<PingFond> {
        let mut enfant = Command::new("ping")
            .args(["-n", "-i", "0.2", "-W", "1", CIBLE_INTERNET])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let sortie = enfant.stdout.take()?;
        let temps = Arc::new(Mutex::new(Vec::new()));
        let t2 = temps.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(sortie).lines().map_while(Result::ok) {
                if let Some(v) = l.split("time=").nth(1).and_then(nombre) {
                    t2.lock().unwrap().push(v);
                }
            }
        });
        Some(PingFond { enfant, temps })
    }

    /// Arrête le ping ; médiane des temps (sans la première seconde, où la ligne n'est pas encore pleine).
    fn finir(mut self) -> Option<f64> {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
        std::thread::sleep(Duration::from_millis(50));
        let mut t = self.temps.lock().unwrap().clone();
        if t.len() > 8 {
            t.drain(..5);
        }
        if t.is_empty() {
            return None;
        }
        t.sort_by(|a, b| a.total_cmp(b));
        Some(t[t.len() / 2])
    }
}

/// Où l'on mesure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    /// serveur de mesure de Cloudflare (proche partout dans le monde), réception et envoi
    Cloudflare,
    /// fichier d'essai d'OVH (France), réception seulement, en une seule demande : secours quand Cloudflare refuse
    Ovh,
}

impl Source {
    fn nom(self) -> &'static str {
        match self {
            Source::Cloudflare => "Cloudflare",
            Source::Ovh => "OVH",
        }
    }
}

fn curl(envoi: bool, source: Source, taille: usize) -> std::io::Result<Child> {
    let mut c = Command::new("curl");
    c.args(["-s", "-o", "/dev/null", "--proto", "=https", "-m", "20", "-w", "%{http_code} %{size_download} %{size_upload}", "-A"])
        .arg(concat!("banc-essai-pc/", env!("CARGO_PKG_VERSION")))
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    match (envoi, source) {
        (true, _) => {
            c.args(["-X", "POST", "-H", "Content-Type: application/octet-stream", "-T", "-", URL_ENVOI]).stdin(Stdio::piped());
        }
        // réception coupée au bout de DUREE_RECEPTION (le -m le plus loin l'emporte)
        (false, Source::Cloudflare) => {
            c.args(["-m", &DUREE_RECEPTION.to_string()]).arg(format!("{URL_RECEPTION}{taille}")).stdin(Stdio::null());
        }
        (false, Source::Ovh) => {
            c.args(["-m", &DUREE_RECEPTION.to_string(), URL_OVH]).stdin(Stdio::null());
        }
    }
    c.spawn()
}

/// Résultat d'un tour.
struct Tour {
    octets: f64,
    duree: f64,
    /// le serveur a refusé au moins un transfert (trop de mesures d'affilée)
    refus: bool,
}

/// Un tour : FLUX transferts de `taille` octets en même temps. None si l'essai est arrêté.
fn tour(envoi: bool, source: Source, taille: usize, stop: &AtomicBool) -> Result<Option<Tour>, String> {
    let t0 = Instant::now();
    let mut enfants = Vec::new();
    let flux = if source == Source::Ovh { 1 } else { FLUX };
    for _ in 0..flux {
        let mut e = curl(envoi, source, taille).map_err(|e| format!("curl introuvable ({e}) : installez le paquet curl"))?;
        if envoi {
            let mut entree = e.stdin.take().unwrap();
            std::thread::spawn(move || {
                // octets au hasard (des octets répétés pourraient être compressés en route)
                let mut bloc = vec![0u8; 256 * 1024];
                let mut g = 0x9E37_79B9_7F4A_7C15u64 ^ (taille as u64);
                for c in bloc.chunks_exact_mut(8) {
                    g ^= g << 13;
                    g ^= g >> 7;
                    g ^= g << 17;
                    c.copy_from_slice(&g.to_le_bytes());
                }
                let mut reste = taille;
                while reste > 0 {
                    let n = reste.min(bloc.len());
                    if entree.write_all(&bloc[..n]).is_err() {
                        return;
                    }
                    reste -= n;
                }
            });
        }
        enfants.push(e);
    }
    // attente, en surveillant le bouton Arrêter
    loop {
        if stop.load(Ordering::Relaxed) {
            for e in &mut enfants {
                let _ = e.kill();
                let _ = e.wait();
            }
            return Ok(None);
        }
        if enfants.iter_mut().all(|e| matches!(e.try_wait(), Ok(Some(_)))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let duree = t0.elapsed().as_secs_f64();
    let mut octets = 0.0;
    let mut refus = false;
    for e in enfants {
        let o = e.wait_with_output().map_err(|e| e.to_string())?;
        let t = String::from_utf8_lossy(&o.stdout);
        let c: Vec<&str> = t.split_whitespace().collect();
        let code: u32 = c.first().and_then(|x| x.parse().ok()).unwrap_or(0);
        let lu = |i: usize| c.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
        match code {
            // 0 : coupé au bout du temps permis ; ce qui est passé compte quand même
            0 | 200..=299 => octets += if envoi { lu(2) } else { lu(1) },
            _ => refus = true,
        }
    }
    Ok(Some(Tour { octets, duree, refus }))
}

fn mbits_txt(m: f64) -> String {
    crate::rapport::virgule(&format!("{m:.1}"))
}

/// Réception (Mbit/s) : quatre transferts en même temps pendant 8 s, soit quatre demandes seulement
/// (les serveurs de mesure refusent quand on en fait trop). Cloudflare d'abord, OVH en secours.
/// Renvoie (débit, temps de réponse pendant la mesure, serveur), ou None si arrêté.
fn reception(debut: f32, part: f32, progres: &dyn Fn(f32, String), stop: &AtomicBool) -> Result<Option<(f64, Option<f64>, Source)>, String> {
    let mut refus = false;
    for source in [Source::Cloudflare, Source::Ovh] {
        progres(debut, format!("Réception : {DUREE_RECEPTION} s de téléchargement ({})", source.nom()));
        // temps de réponse pendant que la ligne est pleine (la première seconde n'est pas comptée)
        let ping_fond = PingFond::lancer();
        // le téléchargement tourne à côté ; ici, la barre avance pendant les 8 s
        let t0 = Instant::now();
        let fil = std::thread::scope(|sc| {
            let h = sc.spawn(|| tour(false, source, TAILLE_RECEPTION, stop));
            while !h.is_finished() {
                let f = (t0.elapsed().as_secs_f32() / DUREE_RECEPTION as f32).min(1.0);
                progres(debut + part * f, format!("Réception : téléchargement en cours ({})", source.nom()));
                std::thread::sleep(Duration::from_millis(250));
            }
            h.join().unwrap_or_else(|_| Err("erreur interne".into()))
        });
        let charge = ping_fond.and_then(PingFond::finir);
        let Some(t) = fil? else { return Ok(None) };
        if t.octets > 0.0 {
            let m = t.octets * 8.0 / t.duree / 1e6;
            progres(debut + part, format!("Réception : {} Mbit/s ({})", mbits_txt(m), source.nom()));
            return Ok(Some((m, charge, source)));
        }
        refus |= t.refus;
    }
    Err(if refus {
        "Réception non mesurée : les serveurs de mesure refusent pour l'instant (trop de mesures d'affilée), réessayer dans quelques minutes".into()
    } else {
        "Réception impossible : les serveurs de mesure ne répondent pas".into()
    })
}

/// Envoi (Mbit/s) : chaque tour envoie des transferts complets, comptés quand le serveur a tout reçu
/// (plus juste que de couper au bout d'un temps, car l'ordinateur garde des données en attente de départ).
fn envoi(debut: f32, part: f32, progres: &dyn Fn(f32, String), stop: &AtomicBool) -> Result<Option<(f64, Option<f64>)>, String> {
    let t0 = Instant::now();
    let ping_fond = PingFond::lancer();
    let mut taille = ENVOI_MIN;
    let mut meilleur: Option<f64> = None;
    let mut dernier: Option<f64> = None;
    let mut erreur = None;
    loop {
        let Some(t) = tour(true, Source::Cloudflare, taille, stop)? else {
            if let Some(p) = ping_fond {
                p.finir();
            }
            return Ok(None);
        };
        if t.refus || t.octets <= 0.0 {
            if dernier.is_none() {
                erreur = Some(if t.refus {
                    "Envoi non mesuré : le serveur de mesure refuse pour l'instant (trop de mesures d'affilée), réessayer dans quelques minutes"
                } else {
                    "Envoi impossible : le serveur de mesure ne répond pas"
                });
            }
            break;
        }
        let m = t.octets * 8.0 / t.duree / 1e6;
        dernier = Some(m);
        // les tours trop courts sont faussés par la mise en route : on ne les garde que faute de mieux
        if t.duree >= 0.8 {
            meilleur = Some(meilleur.map_or(m, |b: f64| b.max(m)));
        }
        let ecoule = t0.elapsed().as_secs_f64();
        progres(debut + part * (ecoule / DUREE_MAX_ENVOI).min(1.0) as f32, format!("Envoi : {} Mbit/s", mbits_txt(m)));
        if t.duree >= TOUR_SUFFISANT || ecoule >= DUREE_MAX_ENVOI || taille >= ENVOI_MAX {
            break;
        }
        // tour suivant taillé pour durer environ 3 s, et au moins deux fois plus gros
        let vise = (m * 1e6 / 8.0 * ENVOI_VISE / FLUX as f64) as usize;
        taille = vise.max(taille * 2).min(ENVOI_MAX);
    }
    let charge = ping_fond.and_then(PingFond::finir);
    match (meilleur.or(dernier), erreur) {
        (Some(m), _) => Ok(Some((m, charge))),
        (None, Some(e)) => Err(e.into()),
        (None, None) => Err("Envoi impossible : le serveur de mesure ne répond pas".into()),
    }
}

pub fn essai(progres: &dyn Fn(f32, String), stop: &AtomicBool) -> Result<Option<ResReseau>, String> {
    progres(0.0, "Liaison avec la box".into());
    let (interface, box_) = route_par_defaut().ok_or("Pas de connexion : aucun chemin vers Internet (câble débranché ou Wi-Fi coupé ?)")?;
    let mut r = ResReseau { interface, ..Default::default() };
    liaison(&mut r);

    if let Some(b) = &box_ {
        progres(0.02, "Temps de réponse de la box".into());
        r.box_ = ping(b, 10).filter(|p| p.moyenne.is_finite());
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    progres(0.06, "Temps de réponse d'Internet".into());
    // ping peut être bloqué (pare-feu, conteneur) : on mesure alors le temps d'ouverture d'une connexion
    r.internet = ping(CIBLE_INTERNET, 15).filter(|p| p.moyenne.is_finite()).or_else(|| ping_tcp(CIBLE_INTERNET));
    if r.internet.is_none() {
        return Err("Internet ne répond pas : la box est-elle connectée ?".into());
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }

    let Some((d, c, src)) = reception(0.12, 0.44, progres, stop)? else { return Ok(None) };
    r.reception = d;
    r.charge_reception = c;
    r.serveur = src.nom();
    // l'envoi peut être refusé à part : la réception mesurée reste valable
    match envoi(0.56, 0.44, progres, stop) {
        Ok(Some((d, c))) => {
            r.envoi = Some(d);
            r.charge_envoi = c;
        }
        Ok(None) => return Ok(None),
        Err(e) => r.remarque = Some(e),
    }
    progres(1.0, "Terminé".into());
    Ok(Some(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_des_nombres() {
        assert_eq!(nombre("433 Mb/s"), Some(433.0));
        assert_eq!(nombre("-51."), Some(-51.0));
        assert_eq!(nombre("time=4.12 ms"), None);
        assert_eq!(nombre("4.12 ms"), Some(4.12));
        assert_eq!(bande(5500.0), Some("5 GHz"));
        assert_eq!(bande(2437.0), Some("2,4 GHz"));
    }

    #[test]
    fn avis_sur_la_connexion() {
        let r = ResReseau {
            wifi: false,
            liaison: Some(100.0),
            internet: Some(Ping { moyenne: 12.0, gigue: 1.0, perte: 0.0 }),
            reception: 94.0,
            envoi: Some(40.0),
            charge_reception: Some(250.0),
            ..Default::default()
        };
        assert_eq!(r.niveau(), "Bonne connexion");
        let a = r.alertes();
        assert!(a.iter().any(|x| x.contains("Câble limité à 100")));
        assert!(a.iter().any(|x| x.contains("monte à 250 ms")));
        let u = r.usages();
        assert!(u[0].0 && u[0].1.contains("films en 4K") && u[0].1.contains("jeux en ligne"));
        let faible = ResReseau { internet: Some(Ping { moyenne: 80.0, gigue: 5.0, perte: 0.0 }), reception: 4.0, envoi: Some(0.8), ..Default::default() };
        assert_eq!(faible.niveau(), "Connexion faible");
        assert!(faible.usages().iter().any(|(b, t)| !b && t.contains("films en 4K") && t.contains("jeux en ligne")));
    }
}
