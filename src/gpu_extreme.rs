//! Essai « 3D extrême », pour départager les cartes graphiques puissantes, dans une image cachée de 3840 × 2160 (4K) :
//!  - 1 600 objets détaillés (24 576 triangles chacun) posés sur un sol, qui tournent en spirale ;
//!  - ombres du soleil (image d'ombre de 4096 × 4096, les objets sont dessinés une seconde fois pour elle),
//!    adoucies sur 16 points ;
//!  - 48 lampes de couleur qui tournent dans la scène ;
//!  - ombre des recoins (16 points par pixel) ;
//!  - brume éclairée par le soleil, avec les rayons qui passent entre les objets (24 pas par pixel) ;
//!  - halo lumineux (81 points), compression des tons, assombrissement des bords.
//!
//! Soit ≈ 79 millions de triangles par image. La scène 3D normale est trop légère pour les grosses cartes :
//! à près de 2 000 images par seconde, c'est le processeur et le pilote qui limitent, plus la carte.

use crate::gpu::{programme, tore_detail, VPOST};
use eframe::glow::{self, HasContext};
use std::time::Instant;

pub const LARGEUR: i32 = 3840;
pub const HAUTEUR: i32 = 2160;
const OMBRE: i32 = 4096;
const N_OBJETS: i32 = 1600;
const TORE: (u32, u32) = (192, 64);

/// 1000 points = PC de jeu milieu de gamme récent (classe RTX 4060), comme les autres essais.
/// Calées le 2026-12-05 sur deux machines réelles : Intel Iris Xe (i7-11370H) 8,55 images/s → 180 points
/// et RTX 5070 Ti 136,4 images/s → 2300 points, les mêmes écarts qu'avec la scène 3D normale.
pub const REF_IPS: f64 = 55.0;
pub const PENTE: f64 = 0.92;

pub fn points(ips: f64) -> f64 {
    1000.0 * (ips / REF_IPS).max(0.0).powf(PENTE)
}

/// Résolutions essayées par l'essai « Résolutions » : (nom, largeur, hauteur).
pub const RESOLUTIONS: [(&str, i32, i32); 5] =
    [("720p", 1280, 720), ("1080p", 1920, 1080), ("1440p", 2560, 1440), ("4K", 3840, 2160), ("8K", 7680, 4320)];

/// Images par seconde à chaque résolution (None : la carte n'a pas pu la dessiner).
#[derive(Clone, Debug, Default)]
pub struct ResResol {
    pub ips: Vec<Option<f64>>,
    pub erreurs: Vec<String>,
}

impl ResResol {
    /// Range la mesure de la résolution suivante. Une image plus grande ne peut pas aller deux fois
    /// plus vite que la précédente : dans ce cas la carte n'a rien dessiné, on refuse la mesure.
    pub fn noter(&mut self, mesure: Result<f64, String>) {
        let nom = RESOLUTIONS.get(self.ips.len()).map_or("?", |r| r.0);
        let avant = self.ips.iter().flatten().last().copied();
        let mesure = mesure.and_then(|i| match avant {
            Some(a) if i > 2.0 * a => Err("mesure impossible, la carte n'a pas dessiné les images".to_string()),
            _ => Ok(i),
        });
        match mesure {
            Ok(i) => self.ips.push(Some(i)),
            Err(e) => {
                self.ips.push(None);
                self.erreurs.push(format!("{nom} : {e}"));
            }
        }
    }

    /// La plus grande résolution qui tient au moins `seuil` images par seconde.
    fn jusqua(&self, seuil: f64) -> Option<&'static str> {
        self.ips.iter().zip(RESOLUTIONS).filter(|(i, _)| i.is_some_and(|i| i >= seuil)).map(|(_, r)| r.0).last()
    }
    /// (texte, bonne nouvelle ?)
    pub fn phrase(&self) -> (String, bool) {
        match (self.jusqua(60.0), self.jusqua(30.0)) {
            (Some(f), Some(j)) if f == j => (format!("Fluide (60 images/s ou plus) jusqu'en {f}"), true),
            (Some(f), Some(j)) => (format!("Fluide (60 images/s ou plus) jusqu'en {f}, jouable (30 ou plus) jusqu'en {j}"), true),
            (None, Some(j)) => (format!("Jamais 60 images/s ; jouable (30 ou plus) jusqu'en {j}"), true),
            _ => ("Moins de 30 images/s même en 720p : scène trop lourde pour cette carte".into(), false),
        }
    }
}

/// Hauteur des bandes pour les passes plein écran. Dessinée d'un bloc, une image 8K occupe une petite
/// carte plus d'une demi-seconde sans pause : Linux la croit bloquée et la relance.
const BANDE: i32 = 270;

type M4 = [f32; 16];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for l in 0..4 {
            r[c * 4 + l] = (0..4).map(|k| a[k * 4 + l] * b[c * 4 + k]).sum();
        }
    }
    r
}

fn perspective(fovy: f32, aspect: f32, n: f32, f: f32) -> M4 {
    let t = 1.0 / (fovy / 2.0).tan();
    [t / aspect, 0.0, 0.0, 0.0, 0.0, t, 0.0, 0.0, 0.0, 0.0, (f + n) / (n - f), -1.0, 0.0, 0.0, 2.0 * f * n / (n - f), 0.0]
}

fn ortho(d: f32, n: f32, f: f32) -> M4 {
    [1.0 / d, 0.0, 0.0, 0.0, 0.0, 1.0 / d, 0.0, 0.0, 0.0, 0.0, -2.0 / (f - n), 0.0, 0.0, 0.0, -(f + n) / (f - n), 1.0]
}

fn norme(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

fn vect(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn scal(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn regard(oeil: [f32; 3], cible: [f32; 3], haut: [f32; 3]) -> M4 {
    let f = norme([cible[0] - oeil[0], cible[1] - oeil[1], cible[2] - oeil[2]]);
    let s = norme(vect(f, haut));
    let u = vect(s, f);
    [s[0], u[0], -f[0], 0.0, s[1], u[1], -f[1], 0.0, s[2], u[2], -f[2], 0.0, -scal(s, oeil), -scal(u, oeil), scal(f, oeil), 1.0]
}

/// Placement des objets, commun à la passe d'ombre et à la passe de géométrie.
const OBJET: &str = r#"
uniform float u_temps;
uniform int u_n;
float h(float n) { return fract(sin(n) * 43758.5453); }
mat3 rot(vec3 a) {
    float cx = cos(a.x), sx = sin(a.x), cy = cos(a.y), sy = sin(a.y), cz = cos(a.z), sz = sin(a.z);
    mat3 rx = mat3(1.0, 0.0, 0.0, 0.0, cx, sx, 0.0, -sx, cx);
    mat3 ry = mat3(cy, 0.0, -sy, 0.0, 1.0, 0.0, sy, 0.0, cy);
    mat3 rz = mat3(cz, sz, 0.0, -sz, cz, 0.0, 0.0, 0.0, 1.0);
    return rz * ry * rx;
}
vec3 monde(vec3 pos, vec3 nor, float fi, out vec3 n_monde) {
    float f = (fi + 0.5) / float(u_n);
    float r = 4.0 + 46.0 * sqrt(f);
    float a = fi * 2.39996 + u_temps * 0.05 * (1.2 - f);
    float e = 0.6 + 0.7 * h(fi * 0.73);
    vec3 c = vec3(r * cos(a), 1.4 * e + 0.5 + 0.8 * sin(fi * 0.37 + u_temps), r * sin(a));
    mat3 m = rot(vec3(u_temps * 0.6 + fi, u_temps * 0.4 + fi * 0.3, fi * 0.11));
    vec3 p = pos + nor * 0.03 * sin(12.0 * pos.y + 3.0 * u_temps);
    n_monde = m * nor;
    return m * p * e + c;
}
"#;

const V_OMBRE: &str = r#"
in vec3 a_pos;
in vec3 a_nor;
uniform mat4 u_lum;
void main() {
    vec3 n;
    gl_Position = u_lum * vec4(monde(a_pos, a_nor, float(gl_InstanceID), n), 1.0);
}
"#;

const F_OMBRE: &str = r#"
out vec4 o_coul;
void main() { o_coul = vec4(1.0); }
"#;

const V_GEO: &str = r#"
in vec3 a_pos;
in vec3 a_nor;
uniform mat4 u_vp;
uniform int u_sol;
out vec3 v_pos;
out vec3 v_nor;
flat out float v_id;
void main() {
    vec3 m;
    if (u_sol == 1) {
        vec2 coins[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
        vec2 c = coins[gl_VertexID] * 90.0;
        m = vec3(c.x, 0.0, c.y);
        v_nor = vec3(0.0, 1.0, 0.0);
        v_id = -1.0;
    } else {
        float fi = float(gl_InstanceID);
        m = monde(a_pos, a_nor, fi, v_nor);
        v_id = fi;
    }
    v_pos = m;
    gl_Position = u_vp * vec4(m, 1.0);
}
"#;

const F_GEO: &str = r#"
in vec3 v_pos;
in vec3 v_nor;
flat in float v_id;
uniform sampler2D u_mat;
uniform int u_sol;
layout(location = 0) out vec4 o_alb;
layout(location = 1) out vec4 o_nor;
layout(location = 2) out vec4 o_pos;
float h2(float n) { return fract(sin(n) * 43758.5453); }
void main() {
    if (u_sol == 1) {
        vec2 c = floor(v_pos.xz * 0.25);
        float d = mod(c.x + c.y, 2.0);
        vec3 t = texture(u_mat, v_pos.xz * 0.08).rgb;
        vec3 t2 = texture(u_mat, v_pos.xz * 0.53 + 0.4).rgb;
        o_alb = vec4(mix(vec3(0.16, 0.15, 0.14), vec3(0.45, 0.42, 0.39), d) * (0.7 + 0.4 * t.r + 0.2 * t2.g), 0.3 + 0.4 * d);
        o_nor = vec4(normalize(vec3(0.0, 1.0, 0.0) + (t2.gbr - 0.5) * 0.12), 1.0);
        o_pos = vec4(v_pos, 1.0);
        return;
    }
    vec3 t1 = texture(u_mat, v_pos.xy * 0.35).rgb;
    vec3 t2 = texture(u_mat, v_pos.zy * 0.6 + 0.3).rgb;
    vec3 t3 = texture(u_mat, v_pos.xz * 1.3 + 0.7).rgb;
    vec3 t4 = texture(u_mat, (v_pos.xy + v_pos.z) * 2.1).rgb;
    vec3 n = normalize(normalize(v_nor) + (t3 - 0.5) * 0.5 + (t4 - 0.5) * 0.25);
    vec3 teinte = 0.5 + 0.5 * cos(6.2831 * (h2(v_id * 0.013) + vec3(0.0, 0.33, 0.67)));
    teinte *= teinte;
    o_alb = vec4(mix(teinte, teinte * 0.35, t1.r) * (0.6 + 0.5 * t2.g), 0.2 + 0.8 * t2.b);
    o_nor = vec4(n, 1.0);
    o_pos = vec4(v_pos, 1.0);
}
"#;

/// Éclairage plein écran en 4K : soleil avec ombres douces, 48 lampes, ombre des recoins, brume éclairée.
const F_LUM: &str = r#"
uniform sampler2D u_alb;
uniform sampler2D u_nor;
uniform sampler2D u_pos;
uniform sampler2D u_ombre;
uniform mat4 u_lum;
uniform mat4 u_vp;
uniform vec3 u_cam;
uniform vec3 u_soleil;
uniform float u_temps;
in vec2 v_uv;
out vec4 o_coul;
float h(float n) { return fract(sin(n) * 43758.5453); }
vec3 vers_ombre(vec3 p) {
    vec4 q = u_lum * vec4(p, 1.0);
    return q.xyz / q.w * 0.5 + 0.5;
}
float ombre_douce(vec3 p, vec3 n) {
    vec3 s = vers_ombre(p + n * 0.08);
    if (s.x < 0.0 || s.x > 1.0 || s.y < 0.0 || s.y > 1.0) return 1.0;
    vec2 pas = 1.5 / vec2(textureSize(u_ombre, 0));
    float o = 0.0;
    for (int y = -2; y <= 1; y++) {
        for (int x = -2; x <= 1; x++) {
            float d = texture(u_ombre, s.xy + (vec2(float(x), float(y)) + 0.5) * pas).r;
            o += (s.z - 0.0008 > d) ? 0.0 : 1.0;
        }
    }
    return o / 16.0;
}
float ombre_seche(vec3 p) {
    vec3 s = vers_ombre(p);
    if (s.x < 0.0 || s.x > 1.0 || s.y < 0.0 || s.y > 1.0) return 1.0;
    return (s.z - 0.001 > texture(u_ombre, s.xy).r) ? 0.0 : 1.0;
}
float recoins(vec3 p, vec3 n, float germe) {
    float occ = 0.0;
    float dp = length(p - u_cam);
    for (int k = 0; k < 16; k++) {
        float fk = float(k);
        vec3 d = normalize(vec3(h(fk * 1.7 + germe), h(fk * 2.3 + germe * 1.3), h(fk * 3.1 + germe * 0.7)) * 2.0 - 1.0);
        if (dot(d, n) < 0.0) d = -d;
        float r = mix(0.1, 1.0, (fk + 1.0) * (fk + 1.0) / 256.0) * 0.9;
        vec3 sp = p + d * r;
        vec4 c = u_vp * vec4(sp, 1.0);
        vec2 uv = c.xy / c.w * 0.5 + 0.5;
        vec4 q = texture(u_pos, uv);
        if (q.w > 0.5) {
            float ds = length(q.xyz - u_cam), dsp = length(sp - u_cam);
            if (ds < dsp - 0.03 && dsp - ds < 1.5) occ += 1.0;
        }
    }
    return 1.0 - occ / 16.0;
}
void main() {
    float germe = h(gl_FragCoord.x * 0.137 + gl_FragCoord.y * 1.731);
    vec4 pos = texture(u_pos, v_uv);
    vec3 fin;
    float dist;
    vec3 ciel = mix(vec3(0.42, 0.36, 0.34), vec3(0.07, 0.09, 0.16), v_uv.y);
    vec3 c;
    if (pos.w < 0.5) {
        c = ciel;
        vec4 q = inverse(u_vp) * vec4(v_uv * 2.0 - 1.0, 1.0, 1.0);
        fin = u_cam + normalize(q.xyz / q.w - u_cam) * 120.0;
        dist = 120.0;
    } else {
        vec4 alb = texture(u_alb, v_uv);
        vec3 n = texture(u_nor, v_uv).xyz;
        vec3 p = pos.xyz;
        vec3 vue = normalize(u_cam - p);
        float brillance = mix(16.0, 128.0, alb.a);
        float ao = recoins(p, n, germe);
        c = alb.rgb * ciel * 0.5 * ao;
        float sd = max(dot(n, u_soleil), 0.0);
        if (sd > 0.0) {
            float o = ombre_douce(p, n);
            float sp = pow(max(dot(n, normalize(u_soleil + vue)), 0.0), brillance) * alb.a;
            c += (alb.rgb * sd + vec3(sp)) * vec3(2.1, 1.55, 1.0) * o;
        }
        for (int k = 0; k < 48; k++) {
            float fk = float(k);
            float r = 7.0 + fk * 0.85;
            float a = fk * 0.5236 + u_temps * (0.25 + 0.012 * fk);
            vec3 lp = vec3(cos(a) * r, 1.8 + 1.4 * sin(u_temps * 1.3 + fk), sin(a) * r);
            vec3 lc = 0.55 + 0.45 * cos(6.2831 * (fk / 48.0 + vec3(0.0, 0.33, 0.67)));
            vec3 l = lp - p;
            float d2 = dot(l, l);
            l *= inversesqrt(d2);
            float att = 2.2 / (1.0 + d2 * 0.7);
            float diff = max(dot(n, l), 0.0);
            float sp = pow(max(dot(n, normalize(l + vue)), 0.0), brillance) * alb.a;
            c += (alb.rgb * diff + vec3(sp)) * lc * att;
        }
        fin = p;
        dist = length(p - u_cam);
    }
    // brume éclairée par le soleil : on avance de la caméra jusqu'au point vu, en regardant l'ombre à chaque pas
    vec3 dir = (fin - u_cam) / dist;
    float lon = min(dist, 120.0) / 24.0;
    float lumiere = 0.0;
    for (int k = 0; k < 24; k++) {
        vec3 x = u_cam + dir * lon * (float(k) + germe);
        lumiere += ombre_seche(x) * exp(-x.y * 0.12);
    }
    float trans = exp(-dist * 0.007);
    vec3 brume = vec3(0.22, 0.22, 0.28);
    c = c * trans + (1.0 - trans) * (brume + lumiere / 24.0 * vec3(0.75, 0.5, 0.28));
    o_coul = vec4(c, 1.0);
}
"#;

/// Halo lumineux (81 points), compression des tons façon cinéma, assombrissement des bords.
const F_POST: &str = r#"
uniform sampler2D u_scene;
uniform vec2 u_pas;
in vec2 v_uv;
out vec4 o_coul;
void main() {
    vec3 s = vec3(0.0);
    float tot = 0.0;
    for (int y = -4; y <= 4; y++) {
        for (int x = -4; x <= 4; x++) {
            float w = exp(-float(x * x + y * y) * 0.12);
            vec3 v = texture(u_scene, v_uv + vec2(float(x), float(y)) * u_pas * 4.0).rgb;
            s += max(v - 0.9, 0.0) * w;
            tot += w;
        }
    }
    vec3 c = texture(u_scene, v_uv).rgb + 0.6 * s / tot;
    c = (c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14);
    vec2 b = v_uv - 0.5;
    c *= 1.0 - 0.45 * dot(b, b);
    o_coul = vec4(pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2)), 1.0);
}
"#;

pub struct Extreme {
    p_ombre: glow::Program,
    p_geo: glow::Program,
    p_lum: glow::Program,
    p_post: glow::Program,
    vao_vide: glow::VertexArray,
    vao: glow::VertexArray,
    n_indices: i32,
    fbo_ombre: glow::Framebuffer,
    tex_ombre: glow::Texture,
    tex_mat: glow::Texture,
    im: Images,
    debut: Instant,
    pub triangles_objet: i64,
}

/// Images de travail à la résolution essayée (couleur, normale, position, profondeur, éclairage, image finale).
struct Images {
    l: i32,
    h: i32,
    fbo_g: glow::Framebuffer,
    tex_g: [glow::Texture; 3],
    rb_prof: glow::Renderbuffer,
    fbo_hdr: glow::Framebuffer,
    tex_hdr: glow::Texture,
    rb_fin: glow::Renderbuffer,
    fbo_fin: glow::Framebuffer,
}

impl Images {
    fn creer(gl: &glow::Context, l: i32, h: i32) -> Result<Images, String> {
        unsafe {
            let max_tex = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);
            let max_rb = gl.get_parameter_i32(glow::MAX_RENDERBUFFER_SIZE);
            let mut vue = [0i32; 2];
            gl.get_parameter_i32_slice(glow::MAX_VIEWPORT_DIMS, &mut vue);
            let max = max_tex.min(max_rb).min(vue[0]);
            if l > max || h > max {
                return Err(format!("la carte ne dessine pas d'images de plus de {max} pixels de large"));
            }
            while gl.get_error() != glow::NO_ERROR {}
            let parametres = |filtre: u32| {
                for (k, v) in [(glow::TEXTURE_MIN_FILTER, filtre), (glow::TEXTURE_MAG_FILTER, filtre), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                }
            };
            // couleur, normale, position (position en flottants 32 bits sur ordinateur)
            let es = gl.version().is_embedded;
            let flottant = !es || gl.supported_extensions().contains("GL_EXT_color_buffer_float");
            let (interne, sorte) = if flottant { (glow::RGBA16F, glow::HALF_FLOAT) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
            let image = |interne: u32, sorte: u32| -> Result<glow::Texture, String> {
                let t = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, interne as i32, l, h, 0, glow::RGBA, sorte, glow::PixelUnpackData::Slice(None));
                parametres(if interne == glow::RGBA32F { glow::NEAREST } else { glow::LINEAR });
                Ok(t)
            };
            let (i_pos, s_pos) = if !es { (glow::RGBA32F, glow::FLOAT) } else { (interne, sorte) };
            let tex_g = [image(interne, sorte)?, image(interne, sorte)?, image(i_pos, s_pos)?];
            let rb_prof = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb_prof));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, l, h);
            let fbo_g = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_g));
            for (i, t) in tex_g.iter().enumerate() {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0 + i as u32, glow::TEXTURE_2D, Some(*t), 0);
            }
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(rb_prof));
            gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1, glow::COLOR_ATTACHMENT2]);
            let etat_g = gl.check_framebuffer_status(glow::FRAMEBUFFER);

            let tex_hdr = image(interne, sorte)?;
            let fbo_hdr = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_hdr));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex_hdr), 0);
            let etat_h = gl.check_framebuffer_status(glow::FRAMEBUFFER);

            // image finale, celle qu'on montre à l'écran
            let rb_fin = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb_fin));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, l, h);
            let fbo_fin = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_fin));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(rb_fin));
            let etat_f = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            let im = Images { l, h, fbo_g, tex_g, rb_prof, fbo_hdr, tex_hdr, rb_fin, fbo_fin };
            let manque_memoire = gl.get_error() == glow::OUT_OF_MEMORY;
            for (nom, e) in [("géométrie", etat_g), ("éclairage", etat_h), ("finale", etat_f)] {
                if e != glow::FRAMEBUFFER_COMPLETE || manque_memoire {
                    im.liberer(gl);
                    return Err(if manque_memoire {
                        format!("mémoire de la carte insuffisante pour {l} × {h}")
                    } else {
                        format!("image {l} × {h} « {nom} » refusée par la carte (code {e:#x})")
                    });
                }
            }
            Ok(im)
        }
    }

    fn liberer(&self, gl: &glow::Context) {
        unsafe {
            for f in [self.fbo_g, self.fbo_hdr, self.fbo_fin] {
                gl.delete_framebuffer(f);
            }
            for t in [self.tex_g[0], self.tex_g[1], self.tex_g[2], self.tex_hdr] {
                gl.delete_texture(t);
            }
            for r in [self.rb_prof, self.rb_fin] {
                gl.delete_renderbuffer(r);
            }
        }
    }
}

impl Extreme {
    pub fn creer(gl: &glow::Context) -> Result<Extreme, String> {
        unsafe {
            let max_tex = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);
            if max_tex < OMBRE {
                return Err(format!("La carte graphique ne sait pas dessiner d'images assez grandes (maximum {max_tex} pixels)"));
            }
            let entete_objet = |v: &str| format!("{OBJET}{v}");
            let p_ombre = programme(gl, &entete_objet(V_OMBRE), F_OMBRE, &["a_pos", "a_nor"])?;
            let p_geo = programme(gl, &entete_objet(V_GEO), F_GEO, &["a_pos", "a_nor"])?;
            let p_lum = programme(gl, VPOST, F_LUM, &[])?;
            let p_post = programme(gl, VPOST, F_POST, &[])?;
            let vao_vide = gl.create_vertex_array()?;

            let (sommets, indices) = tore_detail(TORE.0, TORE.1);
            let vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let octets: Vec<u8> = sommets.iter().flat_map(|f| f.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &octets, glow::STATIC_DRAW);
            let ebo = gl.create_buffer()?;
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            let octets: Vec<u8> = indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &octets, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 24, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 24, 12);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);

            let parametres = |filtre: u32| {
                for (k, v) in [(glow::TEXTURE_MIN_FILTER, filtre), (glow::TEXTURE_MAG_FILTER, filtre), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                }
            };

            // image d'ombre du soleil (profondeur seule)
            let tex_ombre = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex_ombre));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, OMBRE, OMBRE, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(None));
            parametres(glow::NEAREST);
            let fbo_ombre = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_ombre));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(tex_ombre), 0);
            gl.draw_buffers(&[glow::NONE]);
            gl.read_buffer(glow::NONE);
            let etat_o = gl.check_framebuffer_status(glow::FRAMEBUFFER);

            if etat_o != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("Image d'ombre refusée par la carte (code {etat_o:#x})"));
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            let im = Images::creer(gl, LARGEUR, HAUTEUR).map_err(|e| format!("Image 4K : {e}"))?;

            // texture de matière 2048 × 2048 avec ses réductions
            let n = 2048usize;
            let mut px = vec![0u8; n * n * 4];
            let mut g = 0x9E37_79B9_7F4A_7C15u64;
            for y in 0..n {
                for x in 0..n {
                    g ^= g << 13;
                    g ^= g >> 7;
                    g ^= g << 17;
                    let (fx, fy) = (x as f32 / 64.0, y as f32 / 64.0);
                    let motif = 0.5 + 0.25 * (fx * 1.3 + (fy * 0.7).sin() * 2.0).sin() + 0.25 * (fy * 2.1 + (fx * 0.9).cos()).cos();
                    let grain = (g & 0xFF) as f32 / 255.0;
                    let i = (y * n + x) * 4;
                    px[i] = (255.0 * (0.8 * motif + 0.2 * grain)) as u8;
                    px[i + 1] = (255.0 * (0.6 + 0.4 * (fx * 0.5).sin().abs())) as u8;
                    px[i + 2] = ((g >> 8) & 0xFF) as u8;
                    px[i + 3] = 255;
                }
            }
            let tex_mat = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex_mat));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, n as i32, n as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&px)));
            gl.generate_mipmap(glow::TEXTURE_2D);
            for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::REPEAT), (glow::TEXTURE_WRAP_T, glow::REPEAT)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);

            Ok(Extreme {
                p_ombre,
                p_geo,
                p_lum,
                p_post,
                vao_vide,
                vao,
                n_indices: indices.len() as i32,
                fbo_ombre,
                tex_ombre,
                tex_mat,
                im,
                debut: Instant::now(),
                triangles_objet: indices.len() as i64 / 3,
            })
        }
    }

    /// Triangles dessinés par image (objets dessinés deux fois : ombre + image).
    pub fn triangles_image(&self) -> f64 {
        2.0 * N_OBJETS as f64 * self.triangles_objet as f64
    }

    pub fn image_finale(&self) -> glow::Framebuffer {
        self.im.fbo_fin
    }

    /// Taille de l'image dessinée (largeur, hauteur).
    pub fn taille(&self) -> (i32, i32) {
        (self.im.l, self.im.h)
    }

    /// Change la résolution dessinée. En cas d'échec (trop grand pour la carte), on revient en 4K.
    pub fn redimensionner(&mut self, gl: &glow::Context, l: i32, h: i32) -> Result<(), String> {
        if self.taille() == (l, h) {
            return Ok(());
        }
        self.im.liberer(gl);
        match Images::creer(gl, l, h) {
            Ok(im) => {
                self.im = im;
                Ok(())
            }
            Err(e) => {
                self.im = Images::creer(gl, LARGEUR, HAUTEUR)?;
                Err(e)
            }
        }
    }

    /// Vérifie que la carte dessine encore : après une relance par le système, les ordres de dessin
    /// sont ignorés sans erreur. On écrit deux couleurs dans un pixel et on les relit.
    pub fn verifier(&self, gl: &glow::Context) -> Result<(), String> {
        let mut bon = true;
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.im.fbo_fin));
            gl.color_mask(true, true, true, true);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(0, 0, 1, 1);
            for c in [[255u8, 0, 255, 255], [0, 255, 0, 255]] {
                gl.clear_color(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                let mut lu = [7u8; 4];
                gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut lu)));
                bon &= lu == c;
            }
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        if bon { Ok(()) } else { Err("la carte graphique a été relancée par le système pendant l'essai (trop lourd pour elle)".into()) }
    }

    pub fn lot(&self, gl: &glow::Context, images: u32) {
        let soleil = norme([0.75, 0.6, 0.35]);
        let vue_soleil = regard([soleil[0] * 80.0, soleil[1] * 80.0, soleil[2] * 80.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let lum = mul(&ortho(58.0, 1.0, 170.0), &vue_soleil);
        let (l, h) = self.taille();
        let proj = perspective(50f32.to_radians(), l as f32 / h as f32, 0.5, 200.0);
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::FRAMEBUFFER_SRGB);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
            let u = |p: glow::Program, n: &str| gl.get_uniform_location(p, n);
            let uo = (u(self.p_ombre, "u_temps"), u(self.p_ombre, "u_n"), u(self.p_ombre, "u_lum"));
            let ug = (u(self.p_geo, "u_temps"), u(self.p_geo, "u_n"), u(self.p_geo, "u_vp"), u(self.p_geo, "u_sol"), u(self.p_geo, "u_mat"));
            let ul: Vec<_> = ["u_alb", "u_nor", "u_pos", "u_ombre", "u_lum", "u_vp", "u_cam", "u_soleil", "u_temps"].iter().map(|n| u(self.p_lum, n)).collect();
            let up = (u(self.p_post, "u_scene"), u(self.p_post, "u_pas"));
            for k in 0..images {
                let t = self.debut.elapsed().as_secs_f32() + k as f32 * 0.016;
                let a = 0.6 + t * 0.06;
                let cam = [a.cos() * 52.0, 24.0 + 4.0 * (t * 0.1).sin(), a.sin() * 52.0];
                let vp = mul(&proj, &regard(cam, [0.0, 1.5, 0.0], [0.0, 1.0, 0.0]));

                // 1. ombre du soleil
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo_ombre));
                gl.viewport(0, 0, OMBRE, OMBRE);
                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LESS);
                gl.depth_mask(true);
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::FRONT);
                gl.clear(glow::DEPTH_BUFFER_BIT);
                gl.use_program(Some(self.p_ombre));
                gl.uniform_1_f32(uo.0.as_ref(), t);
                gl.uniform_1_i32(uo.1.as_ref(), N_OBJETS);
                gl.uniform_matrix_4_f32_slice(uo.2.as_ref(), false, &lum);
                gl.bind_vertex_array(Some(self.vao));
                gl.draw_elements_instanced(glow::TRIANGLES, self.n_indices, glow::UNSIGNED_INT, 0, N_OBJETS);

                // 2. géométrie 4K : objets puis sol
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.im.fbo_g));
                gl.viewport(0, 0, l, h);
                gl.cull_face(glow::BACK);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
                gl.use_program(Some(self.p_geo));
                gl.uniform_1_f32(ug.0.as_ref(), t);
                gl.uniform_1_i32(ug.1.as_ref(), N_OBJETS);
                gl.uniform_matrix_4_f32_slice(ug.2.as_ref(), false, &vp);
                gl.uniform_1_i32(ug.3.as_ref(), 0);
                gl.uniform_1_i32(ug.4.as_ref(), 0);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_mat));
                gl.draw_elements_instanced(glow::TRIANGLES, self.n_indices, glow::UNSIGNED_INT, 0, N_OBJETS);
                gl.disable(glow::CULL_FACE);
                gl.uniform_1_i32(ug.3.as_ref(), 1);
                gl.bind_vertex_array(Some(self.vao_vide));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);

                // 3. éclairage 4K
                gl.disable(glow::DEPTH_TEST);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.im.fbo_hdr));
                gl.use_program(Some(self.p_lum));
                for (i, tex) in [self.im.tex_g[0], self.im.tex_g[1], self.im.tex_g[2], self.tex_ombre].iter().enumerate() {
                    gl.active_texture(glow::TEXTURE0 + i as u32);
                    gl.bind_texture(glow::TEXTURE_2D, Some(*tex));
                    gl.uniform_1_i32(ul[i].as_ref(), i as i32);
                }
                gl.uniform_matrix_4_f32_slice(ul[4].as_ref(), false, &lum);
                gl.uniform_matrix_4_f32_slice(ul[5].as_ref(), false, &vp);
                gl.uniform_3_f32(ul[6].as_ref(), cam[0], cam[1], cam[2]);
                gl.uniform_3_f32(ul[7].as_ref(), soleil[0], soleil[1], soleil[2]);
                gl.uniform_1_f32(ul[8].as_ref(), t);
                plein_ecran(gl, l, h);

                // 4. halo et tons vers l'image finale
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.im.fbo_fin));
                gl.use_program(Some(self.p_post));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.im.tex_hdr));
                gl.uniform_1_i32(up.0.as_ref(), 0);
                gl.uniform_2_f32(up.1.as_ref(), 1.0 / l as f32, 1.0 / h as f32);
                plein_ecran(gl, l, h);
            }
            for i in (0..4).rev() {
                gl.active_texture(glow::TEXTURE0 + i);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            gl.finish();
            // état attendu par egui
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.cull_face(glow::BACK);
            gl.depth_mask(true);
            gl.blend_equation(glow::FUNC_ADD);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
    }
}

/// Un triangle qui couvre toute l'image, dessiné bande par bande.
unsafe fn plein_ecran(gl: &glow::Context, l: i32, h: i32) {
    unsafe {
        gl.enable(glow::SCISSOR_TEST);
        let mut y = 0;
        while y < h {
            gl.scissor(0, y, l, BANDE.min(h - y));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.flush();
            y += BANDE;
        }
        gl.disable(glow::SCISSOR_TEST);
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn mesure_vide_refusee() {
        // valeurs relevées sur une Intel UHD 630 avec la version 1.6.0
        let mut r = ResResol::default();
        for i in [6.2, 4.7, 3.6, 2.1, 10268.8] {
            r.noter(Ok(i));
        }
        assert_eq!(r.ips[3], Some(2.1));
        assert_eq!(r.ips[4], None);
        assert!(r.erreurs[0].starts_with("8K"));
        assert!(!r.phrase().1);
    }

    #[test]
    fn mesures_normales_gardees() {
        let mut r = ResResol::default();
        for i in [248.0, 218.0, 187.0, 129.0, 46.0] {
            r.noter(Ok(i));
        }
        assert!(r.erreurs.is_empty() && r.ips.iter().all(|i| i.is_some()));
    }
}
