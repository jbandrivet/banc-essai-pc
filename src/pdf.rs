//! Rapport PDF écrit à la main (sans bibliothèque) : A4, polices Helvetica de base,
//! dessins vectoriels aux couleurs Human (bandeau brun, orange, beige).

use crate::rapport::{detail_cpu, milliers, virgule, Donnees, Ton, ESSAIS, NOM, VERSION};
use crate::verdict;

const L: f32 = 595.0;
const H: f32 = 842.0;
const MARGE: f32 = 40.0;
const BAS: f32 = 52.0;

type Rgb = [u8; 3];
const BRUN: Rgb = [0x5A, 0x43, 0x30];
const BRUN_CLAIR: Rgb = [0xAC, 0x8C, 0x67];
const ORANGE: Rgb = [0xE5, 0x82, 0x2E];
const ORANGE_FONCE: Rgb = [0xC0, 0x5E, 0x10];
const TEXTE: Rgb = [0x1A, 0x1A, 0x1A];
const GRIS: Rgb = [0x55, 0x57, 0x53];
const GRIS_CLAIR: Rgb = [0x88, 0x8A, 0x85];
const BORD: Rgb = [0xA6, 0x9C, 0x91];
const BEIGE: Rgb = [0xEF, 0xEB, 0xE7];
const LIGNE: Rgb = [0xF7, 0xF5, 0xF2];
const BULLE: Rgb = [0xF5, 0xF5, 0xB5];
const VERT: Rgb = [0x4E, 0x9A, 0x06];
const ROUGE: Rgb = [0xCC, 0x00, 0x00];
const BLANC: Rgb = [0xFF, 0xFF, 0xFF];

// Largeurs Helvetica (1/1000 em) des caractères 32 à 126, normale puis grasse.
const LARG: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584,
    584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667,
    611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500,
    722, 500, 500, 500, 334, 260, 334, 584,
];
const LARG_GRAS: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584,
    584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667,
    611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556,
    778, 556, 556, 500, 389, 280, 389, 584,
];

/// Lettre de base d'une lettre accentuée (pour sa largeur).
fn base(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'ô' | 'ö' | 'ó' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ç' => 'c',
        'À' | 'Â' => 'A',
        'É' | 'È' | 'Ê' => 'E',
        'Î' => 'I',
        'Ô' => 'O',
        'Ù' | 'Û' => 'U',
        'Ç' => 'C',
        _ => c,
    }
}

fn largeur_car(c: char, gras: bool) -> f32 {
    let c = base(c);
    let t = if gras { &LARG_GRAS } else { &LARG };
    let w = match c {
        ' '..='~' => t[c as usize - 32],
        'œ' => 944,
        'Œ' => 1000,
        '’' => 222,
        '«' | '»' => 556,
        '°' => 400,
        '×' => 584,
        '—' | '…' => 1000,
        '–' => 556,
        '\u{a0}' | '\u{202f}' => 278,
        '→' => 1000,
        _ => 556,
    };
    w as f32 / 1000.0
}

pub fn largeur(s: &str, taille: f32, gras: bool) -> f32 {
    s.chars().map(|c| largeur_car(c, gras)).sum::<f32>() * taille
}

/// Texte UTF-8 → octets WinAnsi échappés pour une chaîne PDF.
fn winansi(s: &str) -> Vec<u8> {
    let mut o = Vec::new();
    for c in s.chars() {
        let b: Option<u8> = match c {
            '(' | ')' | '\\' => {
                o.push(b'\\');
                Some(c as u8)
            }
            ' '..='~' => Some(c as u8),
            '\u{a0}' | '\u{202f}' => Some(0xA0),
            '\u{a1}'..='\u{ff}' => Some(c as u32 as u8),
            '€' => Some(0x80),
            '…' => Some(0x85),
            'Œ' => Some(0x8C),
            '‘' => Some(0x91),
            '’' => Some(0x92),
            '“' => Some(0x93),
            '”' => Some(0x94),
            '•' => Some(0x95),
            '–' => Some(0x96),
            '—' => Some(0x97),
            'œ' => Some(0x9C),
            '→' => {
                o.extend_from_slice(b"->");
                None
            }
            '≈' => Some(b'~'),
            _ => Some(b'?'),
        };
        if let Some(b) = b {
            o.push(b);
        }
    }
    o
}

/// Coupe un texte en lignes d'au plus `max` points de large.
pub fn couper(s: &str, taille: f32, gras: bool, max: f32) -> Vec<String> {
    let mut lignes = Vec::new();
    let mut cour = String::new();
    for mot in s.split(' ') {
        let essai = if cour.is_empty() { mot.to_string() } else { format!("{cour} {mot}") };
        if largeur(&essai, taille, gras) > max && !cour.is_empty() {
            lignes.push(std::mem::take(&mut cour));
            cour = mot.to_string();
        } else {
            cour = essai;
        }
    }
    if !cour.is_empty() {
        lignes.push(cour);
    }
    lignes
}

struct Pdf {
    pages: Vec<Vec<u8>>,
    p: Vec<u8>,
    /// position verticale depuis le haut de la page
    y: f32,
}

fn rgb(c: Rgb) -> String {
    format!("{:.3} {:.3} {:.3}", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)
}

fn melange(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

impl Pdf {
    fn nouveau() -> Pdf {
        Pdf { pages: Vec::new(), p: Vec::new(), y: 0.0 }
    }
    fn op(&mut self, s: &str) {
        self.p.extend_from_slice(s.as_bytes());
        self.p.push(b'\n');
    }
    /// Rectangle (coordonnées depuis le haut de la page).
    fn rect(&mut self, x: f32, y: f32, l: f32, h: f32, fond: Option<Rgb>, trait_: Option<(Rgb, f32)>) {
        let yb = H - y - h;
        match (fond, trait_) {
            (Some(f), Some((t, e))) => self.op(&format!("{} rg {} RG {e:.2} w {x:.2} {yb:.2} {l:.2} {h:.2} re B", rgb(f), rgb(t))),
            (Some(f), None) => self.op(&format!("{} rg {x:.2} {yb:.2} {l:.2} {h:.2} re f", rgb(f))),
            (None, Some((t, e))) => self.op(&format!("{} RG {e:.2} w {x:.2} {yb:.2} {l:.2} {h:.2} re S", rgb(t))),
            (None, None) => {}
        }
    }
    fn degrade(&mut self, x: f32, y: f32, l: f32, h: f32, haut: Rgb, bas: Rgb) {
        let n = (h / 1.5).ceil().max(2.0) as usize;
        for i in 0..n {
            let t = i as f32 / (n - 1) as f32;
            let yy = y + h * i as f32 / n as f32;
            self.rect(x, yy, l, h / n as f32 + 0.3, Some(melange(haut, bas, t)), None);
        }
    }
    fn ligne(&mut self, pts: &[(f32, f32)], c: Rgb, e: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut s = format!("{} RG {e:.2} w 1 J 1 j {:.2} {:.2} m", rgb(c), pts[0].0, H - pts[0].1);
        for (x, y) in &pts[1..] {
            s.push_str(&format!(" {x:.2} {:.2} l", H - y));
        }
        s.push_str(" S 0 J 0 j");
        self.op(&s);
    }
    fn polygone(&mut self, pts: &[(f32, f32)], fond: Rgb) {
        let mut s = format!("{} rg {:.2} {:.2} m", rgb(fond), pts[0].0, H - pts[0].1);
        for (x, y) in &pts[1..] {
            s.push_str(&format!(" {x:.2} {:.2} l", H - y));
        }
        s.push_str(" h f");
        self.op(&s);
    }
    fn disque(&mut self, cx: f32, cy: f32, r: f32, fond: Rgb) {
        let pts: Vec<(f32, f32)> = (0..20).map(|k| {
            let a = k as f32 / 20.0 * std::f32::consts::TAU;
            (cx + r * a.cos(), cy + r * a.sin())
        }).collect();
        self.polygone(&pts, fond);
    }
    /// Texte dont `y` est la ligne de base (depuis le haut).
    fn texte(&mut self, x: f32, y: f32, taille: f32, gras: bool, c: Rgb, s: &str) {
        self.p.extend_from_slice(format!("BT /{} {taille:.2} Tf {} rg {x:.2} {:.2} Td (", if gras { "F2" } else { "F1" }, rgb(c), H - y).as_bytes());
        self.p.extend_from_slice(&winansi(s));
        self.p.extend_from_slice(b") Tj ET\n");
    }
    fn texte_droite(&mut self, x: f32, y: f32, taille: f32, gras: bool, c: Rgb, s: &str) {
        let l = largeur(s, taille, gras);
        self.texte(x - l, y, taille, gras, c, s);
    }
    fn texte_centre(&mut self, x: f32, y: f32, taille: f32, gras: bool, c: Rgb, s: &str) {
        let l = largeur(s, taille, gras);
        self.texte(x - l / 2.0, y, taille, gras, c, s);
    }

    fn page(&mut self) {
        if !self.p.is_empty() {
            self.pages.push(std::mem::take(&mut self.p));
        }
        // petit bandeau en haut des pages suivantes
        self.degrade(0.0, 0.0, L, 26.0, BRUN_CLAIR, BRUN);
        self.degrade(0.0, 26.0, L, 3.0, [0xF0, 0x93, 0x40], ORANGE_FONCE);
        self.texte(MARGE, 17.5, 10.0, true, BLANC, &format!("{NOM} — rapport"));
        self.y = 52.0;
    }
    /// Passe à la page suivante s'il reste moins de `h` points.
    fn place(&mut self, h: f32) {
        if self.y + h > H - BAS {
            self.page();
        }
    }
    fn titre(&mut self, s: &str) {
        // jamais un titre seul en bas de page
        self.place(110.0);
        self.y += 8.0;
        self.texte(MARGE, self.y + 12.0, 14.0, true, BRUN, s);
        self.y += 18.0;
        self.rect(MARGE, self.y, L - 2.0 * MARGE, 1.6, Some(ORANGE), None);
        self.y += 12.0;
    }

    fn finir(mut self, date: &str) -> Vec<u8> {
        if !self.p.is_empty() {
            self.pages.push(std::mem::take(&mut self.p));
        }
        let n = self.pages.len();
        for (i, page) in self.pages.iter_mut().enumerate() {
            let mut pied = Pdf::nouveau();
            pied.rect(MARGE, H - 34.0, L - 2.0 * MARGE, 0.6, Some(BORD), None);
            pied.texte(MARGE, H - 22.0, 8.0, false, GRIS_CLAIR, &format!("{NOM} {VERSION} — {date}"));
            pied.texte_droite(L - MARGE, H - 22.0, 8.0, false, GRIS_CLAIR, &format!("page {} sur {n}", i + 1));
            page.extend_from_slice(&pied.p);
        }
        // assemblage : catalogue, pages, polices, flux
        let mut objets: Vec<Vec<u8>> = Vec::new();
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
        objets.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        objets.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes());
        objets.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
        objets.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
        for (i, contenu) in self.pages.iter().enumerate() {
            objets.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {L} {H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                    6 + 2 * i
                )
                .into_bytes(),
            );
            let mut flux = format!("<< /Length {} >>\nstream\n", contenu.len()).into_bytes();
            flux.extend_from_slice(contenu);
            flux.extend_from_slice(b"\nendstream");
            objets.push(flux);
        }
        let mut o = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut positions = Vec::new();
        for (i, obj) in objets.iter().enumerate() {
            positions.push(o.len());
            o.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            o.extend_from_slice(obj);
            o.extend_from_slice(b"\nendobj\n");
        }
        let xref = o.len();
        o.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1).as_bytes());
        for p in positions {
            o.extend_from_slice(format!("{p:010} 00000 n \n").as_bytes());
        }
        o.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objets.len() + 1).as_bytes());
        o
    }
}

/// Petit compteur de vitesse (icône du logiciel).
fn icone(p: &mut Pdf, cx: f32, cy: f32, r: f32) {
    let arc = |a0: f32, a1: f32| -> Vec<(f32, f32)> {
        (0..=24).map(|k| {
            let a = a0 + (a1 - a0) * k as f32 / 24.0;
            (cx + r * a.cos(), cy - r * a.sin())
        }).collect()
    };
    p.ligne(&arc(std::f32::consts::PI * 0.95, std::f32::consts::PI * 0.05), BEIGE, 4.0);
    p.ligne(&arc(std::f32::consts::PI * 0.95, std::f32::consts::PI * 0.32), ORANGE, 4.0);
    p.ligne(&[(cx, cy), (cx + r * 0.75 * 0.97f32.cos(), cy - r * 0.75 * 0.97f32.sin())], BLANC, 2.5);
    p.disque(cx, cy, 3.2, BEIGE);
}

/// Jauge 0–2000 points avec un repère à 1000.
fn jauge(p: &mut Pdf, x: f32, y: f32, l: f32, points: f64) {
    p.rect(x, y, l, 10.0, Some([0xE2, 0xDC, 0xD4]), Some((BORD, 0.6)));
    let f = (points / 2000.0).clamp(0.0, 1.0) as f32;
    if f > 0.0 {
        p.degrade(x + 1.0, y + 1.0, (l - 2.0) * f, 8.0, [0xF6, 0xA5, 0x5C], [0xC9, 0x5F, 0x12]);
    }
    p.rect(x + l / 2.0 - 0.6, y - 2.0, 1.2, 14.0, Some(BRUN), None);
    p.texte(x, y + 20.0, 9.5, true, TEXTE, &format!("{} points", milliers(points)));
    p.texte_droite(x + l, y + 20.0, 7.5, false, GRIS, "réf. 1000");
}

fn couleur_note(n: f64) -> Rgb {
    if n >= 7.0 {
        VERT
    } else if n >= 5.5 {
        [0x73, 0x8A, 0x05]
    } else if n >= 4.0 {
        [0xCE, 0x5C, 0x00]
    } else {
        ROUGE
    }
}

pub fn rapport(d: &Donnees) -> Vec<u8> {
    let mut p = Pdf::nouveau();
    let date = crate::rapport::date("%d/%m/%Y à %H:%M");
    let largeur_utile = L - 2.0 * MARGE;

    // --- Bandeau de la première page
    p.degrade(0.0, 0.0, L, 74.0, BRUN_CLAIR, BRUN);
    p.degrade(0.0, 74.0, L, 5.0, [0xF0, 0x93, 0x40], ORANGE_FONCE);
    icone(&mut p, MARGE + 20.0, 50.0, 20.0);
    p.texte(MARGE + 56.0 + 1.2, 33.2, 20.0, true, [0x3B, 0x2B, 0x1D], &format!("{NOM} — rapport"));
    p.texte(MARGE + 56.0, 32.0, 20.0, true, BLANC, &format!("{NOM} — rapport"));
    let machine = if d.infos.machine.is_empty() { "Ordinateur".to_string() } else { d.infos.machine.clone() };
    p.texte(MARGE + 56.0, 52.0, 10.0, false, [0xF2, 0xE6, 0xD6], &format!("{machine} — {date}"));
    p.y = 96.0;

    // --- Verdict
    let avis = d.avis();
    let resume = verdict::resume(&avis);
    let lignes = couper(&resume, 11.5, true, largeur_utile - 24.0);
    let h = 14.0 + lignes.len() as f32 * 15.0;
    p.rect(MARGE, p.y, largeur_utile, h, Some(BULLE), Some(([0xC4, 0xA0, 0x00], 0.8)));
    for (i, l) in lignes.iter().enumerate() {
        p.texte(MARGE + 12.0, p.y + 19.0 + i as f32 * 15.0, 11.5, true, TEXTE, l);
    }
    p.y += h + 6.0;
    p.titre("Verdict par usage");
    for (rang, a) in avis.iter().enumerate() {
        let raisons: Vec<(bool, Vec<String>)> = a.raisons.iter().map(|(b, r)| (*b, couper(&virgule(r), 8.8, false, largeur_utile - 40.0))).collect();
        let n_lignes: usize = raisons.iter().map(|(_, l)| l.len()).sum::<usize>() + if a.manque.is_empty() { 0 } else { 1 };
        let h = 36.0 + n_lignes as f32 * 11.5 + 6.0;
        p.place(h);
        if rang % 2 == 1 {
            p.rect(MARGE, p.y, largeur_utile, h, Some(LIGNE), None);
        }
        let y0 = p.y;
        p.texte(MARGE + 8.0, y0 + 16.0, 12.0, true, TEXTE, a.usage.nom());
        let l_nom = largeur(a.usage.nom(), 12.0, true);
        p.texte(MARGE + 14.0 + l_nom, y0 + 16.0, 8.5, false, GRIS, &format!("— {}", a.usage.detail()));
        // note : 10 cases + étiquette
        match a.note {
            Some(n) => {
                let c = couleur_note(n);
                for k in 0..10 {
                    let x = MARGE + 8.0 + k as f32 * 11.0;
                    let rempli = (n - k as f64).clamp(0.0, 1.0) as f32;
                    p.rect(x, y0 + 22.0, 9.0, 9.0, Some([0xE2, 0xDC, 0xD4]), None);
                    if rempli > 0.0 {
                        p.rect(x, y0 + 22.0, 9.0 * rempli, 9.0, Some(c), None);
                    }
                    p.rect(x, y0 + 22.0, 9.0, 9.0, None, Some((BORD, 0.5)));
                }
                p.texte(MARGE + 124.0, y0 + 30.5, 10.5, true, c, &virgule(&format!("{}  {:.1}/10", a.niveau(), n)));
            }
            None => p.texte(MARGE + 8.0, y0 + 30.5, 10.0, false, GRIS_CLAIR, a.niveau()),
        }
        let mut y = y0 + 46.0;
        if !a.manque.is_empty() {
            p.texte(MARGE + 22.0, y, 8.8, false, GRIS, &format!("Essais à faire : {}", a.manque.join(", ")));
            y += 11.5;
        }
        for (bon, ls) in &raisons {
            if *bon {
                p.disque(MARGE + 16.0, y - 3.0, 3.2, VERT);
            } else {
                p.polygone(&[(MARGE + 16.0, y - 7.0), (MARGE + 19.8, y + 0.2), (MARGE + 12.2, y + 0.2)], [0xED, 0xD4, 0x00]);
            }
            for l in ls {
                p.texte(MARGE + 24.0, y, 8.8, false, TEXTE, l);
                y += 11.5;
            }
        }
        p.y = y0 + h;
    }
    p.y += 4.0;
    for l in couper(
        "Les points comparent cet ordinateur à un PC de jeu milieu de gamme récent (processeur 6 cœurs de 2023, carte graphique de la gamme RTX 4060, SSD NVMe), qui vaut 1000 points. La note sur 10 vaut 7 quand l'ordinateur a juste ce qu'il faut pour l'usage.",
        8.0,
        false,
        largeur_utile,
    ) {
        p.place(11.0);
        p.texte(MARGE, p.y + 8.0, 8.0, false, GRIS, &l);
        p.y += 10.0;
    }

    // --- Ordinateur
    p.titre("Ordinateur");
    for (rang, (k, v)) in d.lignes_infos().iter().enumerate() {
        let ls = couper(v, 9.0, false, largeur_utile - 120.0);
        let h = 6.0 + ls.len() as f32 * 11.5;
        p.place(h);
        if rang % 2 == 0 {
            p.rect(MARGE, p.y, largeur_utile, h, Some(LIGNE), None);
        }
        p.texte(MARGE + 6.0, p.y + 12.0, 9.0, true, BRUN, k);
        for (i, l) in ls.iter().enumerate() {
            p.texte(MARGE + 116.0, p.y + 12.0 + i as f32 * 11.5, 9.0, false, TEXTE, l);
        }
        p.y += h;
    }

    // --- Essais
    p.titre("Essais");
    for e in ESSAIS {
        let mut lignes: Vec<(String, Ton)> = d.lignes_resultat(e);
        if let Some(err) = d.erreur(e) {
            lignes = vec![(format!("Erreur : {err}"), Ton::Alerte)];
        }
        let points = d.points(e);
        let l_txt = largeur_utile - if points.is_some() { 150.0 } else { 10.0 };
        let coupees: Vec<(String, Ton)> = lignes
            .iter()
            .flat_map(|(l, t)| {
                let taille = if *t == Ton::Normal { 9.5 } else { 8.5 };
                couper(l, taille, false, l_txt).into_iter().map(move |x| (x, *t))
            })
            .collect();
        let h = (30.0 + coupees.len() as f32 * 12.0).max(if points.is_some() { 44.0 } else { 0.0 }) + 6.0;
        p.place(h);
        p.rect(MARGE, p.y, largeur_utile, h - 4.0, None, Some(([0xE2, 0xDC, 0xD4], 0.6)));
        p.texte(MARGE + 8.0, p.y + 14.0, 11.0, true, TEXTE, e.nom());
        p.texte(MARGE + 14.0 + largeur(e.nom(), 11.0, true), p.y + 14.0, 8.0, false, GRIS, e.detail());
        let mut y = p.y + 29.0;
        for (l, t) in &coupees {
            let (taille, c) = match t {
                Ton::Normal => (9.5, TEXTE),
                Ton::Gris => (8.5, GRIS),
                Ton::Alerte => (8.5, [0xCE, 0x5C, 0x00]),
                Ton::Vide => (8.5, GRIS_CLAIR),
            };
            p.texte(MARGE + 8.0, y, taille, false, c, l);
            y += 12.0;
        }
        if let Some(pt) = points {
            let yj = p.y + 20.0;
            jauge(&mut p, L - MARGE - 136.0, yj, 128.0, pt);
        }
        p.y += h;
    }
    if let Some(c) = &d.res.cpu {
        p.place(30.0 + 5.0 * 12.0);
        p.y += 4.0;
        p.texte(MARGE, p.y + 10.0, 9.5, true, BRUN, "Détail du processeur (travaux par seconde)");
        p.texte_droite(MARGE + 330.0, p.y + 10.0, 8.5, true, GRIS, "un cœur");
        p.texte_droite(MARGE + 430.0, p.y + 10.0, 8.5, true, GRIS, "tous les cœurs");
        p.y += 16.0;
        for (i, (nom, un, tous)) in detail_cpu(c).into_iter().enumerate() {
            if i % 2 == 0 {
                p.rect(MARGE, p.y, 440.0, 12.0, Some(LIGNE), None);
            }
            p.texte(MARGE + 6.0, p.y + 9.0, 8.5, false, TEXTE, nom);
            p.texte_droite(MARGE + 330.0, p.y + 9.0, 8.5, false, TEXTE, &milliers(un));
            p.texte_droite(MARGE + 430.0, p.y + 9.0, 8.5, false, TEXTE, &milliers(tous));
            p.y += 12.0;
        }
    }

    // --- Courbes de chauffe
    if d.echantillons.len() >= 2 {
        p.titre("Courbes de l'essai de chauffe");
        let tmax = d.echantillons.last().map(|s| s.t).unwrap_or(10.0);
        for g in crate::rapport::graphes_chauffe(&d.echantillons) {
            graphique(&mut p, &g, tmax, 200.0);
        }
    }

    p.finir(&date)
}

fn graphique(p: &mut Pdf, g: &crate::rapport::Graphe, tmax: f64, hauteur: f32) {
    p.place(hauteur + 30.0);
    p.texte(MARGE, p.y + 11.0, 11.0, true, BRUN, g.titre);
    p.texte(MARGE + largeur(g.titre, 11.0, true) + 8.0, p.y + 11.0, 8.0, false, GRIS, g.aide);
    p.y += 17.0;
    let (x0, y0, l, h) = (MARGE + 36.0, p.y + 24.0, L - 2.0 * MARGE - 48.0, hauteur - 44.0);
    p.rect(MARGE, p.y, L - 2.0 * MARGE, hauteur, Some(BLANC), Some((BORD, 0.6)));
    let mut x = MARGE + 10.0;
    for s in &g.series {
        p.ligne(&[(x, p.y + 12.0), (x + 14.0, p.y + 12.0)], s.couleur, 2.2);
        p.texte(x + 18.0, p.y + 15.0, 8.0, false, TEXTE, s.nom);
        x += 22.0 + largeur(s.nom, 8.0, false) + 14.0;
    }
    let tmax = tmax.max(10.0);
    let px = |t: f64| x0 + (t / tmax) as f32 * l;
    let py = |v: f64| y0 + h - ((v - g.min) / (g.max - g.min)).clamp(0.0, 1.0) as f32 * h;
    if let Some((seuil, texte)) = g.alerte {
        if seuil < g.max {
            p.rect(x0, py(g.max), l, py(seuil) - py(g.max), Some([0xFB, 0xE3, 0xE3]), None);
            p.texte_droite(x0 + l - 4.0, (py(g.max) + py(seuil)) / 2.0 + 2.5, 7.0, false, [0xA4, 0x00, 0x00], texte);
        }
    }
    let mut v = g.min;
    while v <= g.max - g.pas * 0.5 + 1e-9 || v == g.min {
        let y = py(v);
        p.ligne(&[(x0, y), (x0 + l, y)], [0xEE, 0xEA, 0xE4], 0.5);
        p.texte_droite(x0 - 4.0, y + 2.5, 7.0, false, GRIS, &format!("{v:.0} {}", g.unite));
        v += g.pas;
    }
    let pas = if tmax > 300.0 { 60.0 } else if tmax > 120.0 { 30.0 } else { 10.0 };
    let mut t = 0.0;
    while t <= tmax + 0.1 {
        p.texte_centre(px(t), y0 + h + 11.0, 7.0, false, GRIS, &format!("{t:.0} s"));
        t += pas;
    }
    p.rect(x0, y0, l, h, None, Some((BORD, 0.6)));
    if g.series.is_empty() {
        p.texte_centre(x0 + l / 2.0, y0 + h / 2.0, 9.0, false, GRIS_CLAIR, "Aucun capteur de température lisible sur cet ordinateur");
    }
    for s in &g.series {
        let pts: Vec<(f32, f32)> = s.points.iter().map(|(t, v)| (px(*t), py(*v))).collect();
        p.ligne(&pts, s.couleur, 1.4);
    }
    p.y += hauteur + 12.0;
}

/// Enregistre le rapport PDF dans `dossier` ; renvoie son chemin.
pub fn enregistrer(d: &Donnees, dossier: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let chemin = dossier.join(format!("rapport-banc-essai_{}.pdf", crate::rapport::date("%Y-%m-%d_%H-%M")));
    std::fs::write(&chemin, rapport(d))?;
    Ok(chemin)
}
