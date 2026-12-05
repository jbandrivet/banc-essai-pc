//! Essais de la carte graphique en OpenGL, dans une image cachée de 1920 × 1080 :
//!  - 2D : des dizaines de milliers d'images transparentes qui se chevauchent, puis des milliers de petits dessins séparés ;
//!  - 3D : une scène de 300 objets texturés éclairés par 6 lampes (3,7 millions de triangles), en couleurs HDR,
//!    puis un post-traitement plein écran (halo lumineux, tons), comme dans un jeu.

use eframe::glow::{self, HasContext};
use std::time::Instant;

pub const LARGEUR: i32 = 1920;
pub const HAUTEUR: i32 = 1080;
const N_SPRITES: i32 = 30_000;
const N_DESSINS: i32 = 2_000;
const N_OBJETS: i32 = 300;
pub const APERCU_L: usize = 320;
pub const APERCU_H: usize = 180;

/// Références « PC de jeu milieu de gamme récent » (classe RTX 4060) = 1000 points.
/// Calées le 2026-12-04 sur deux machines réelles : Intel Iris Xe (i7-11370H) et RTX 5070 Ti,
/// avec les écarts habituels entre ces cartes et une RTX 4060 dans les jeux (≈ 0,18 et ≈ 2,3).
pub const REF_SPRITES: f64 = 8.5e6; // images 2D transparentes par seconde
pub const REF_DESSINS: f64 = 25.0e6; // petits dessins séparés par seconde
pub const REF_IPS_3D: f64 = 740.0; // images par seconde de la scène 3D
/// La scène 3D écarte un peu plus les cartes que les jeux : on aplatit légèrement l'échelle.
pub const PENTE_3D: f64 = 0.87;

pub fn points_3d(ips: f64) -> f64 {
    1000.0 * (ips / REF_IPS_3D).max(0.0).powf(PENTE_3D)
}

pub fn points_2d(sprites: f64, dessins: f64) -> f64 {
    1000.0 * crate::cpu::moyenne_geo(&[sprites / REF_SPRITES, dessins / REF_DESSINS])
}

#[derive(Clone, Debug, Default)]
pub struct InfoGl {
    pub carte: String,
    pub version: String,
    pub logiciel: bool,
}

pub fn info(gl: &glow::Context) -> InfoGl {
    unsafe {
        let carte = gl.get_parameter_string(glow::RENDERER);
        let bas = carte.to_lowercase();
        InfoGl {
            logiciel: ["llvmpipe", "softpipe", "swrast", "software", "lavapipe"].iter().any(|m| bas.contains(m)),
            carte,
            version: gl.get_parameter_string(glow::VERSION),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Res2d {
    pub sprites_s: f64,
    pub dessins_s: f64,
    pub score: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Res3d {
    pub ips: f64,
    pub triangles_s: f64,
    pub score: f64,
}

pub struct Gpu {
    p2d: glow::Program,
    p3d: glow::Program,
    vao_vide: glow::VertexArray,
    vao3d: glow::VertexArray,
    _vbo: glow::Buffer,
    _ebo: glow::Buffer,
    n_indices: i32,
    fbo: glow::Framebuffer,
    _rb_couleur: glow::Renderbuffer,
    _rb_prof: glow::Renderbuffer,
    tex: glow::Texture,
    pfin: glow::Program,
    plum: glow::Program,
    fbo_g: glow::Framebuffer,
    tex_g: [glow::Texture; 3],
    fbo_hdr: glow::Framebuffer,
    tex_hdr: glow::Texture,
    tex_mat: glow::Texture,
    fbo_petit: glow::Framebuffer,
    debut: Instant,
    pub triangles_objet: i64,
}

fn entete(gl: &glow::Context) -> &'static str {
    let v = gl.version();
    if v.is_embedded {
        "#version 300 es\nprecision highp float;\nprecision highp int;\n"
    } else {
        "#version 330 core\n"
    }
}

const V2D: &str = r#"
uniform vec2 u_ecran;
uniform float u_temps;
uniform float u_echelle;
uniform int u_base;
out vec2 v_uv;
out vec4 v_coul;
float h(float n) { return fract(sin(n) * 43758.5453); }
void main() {
    float f = float(gl_InstanceID + u_base);
    vec2 centre = vec2(h(f * 0.0131 + u_temps), h(f * 0.0271 + 0.37 * u_temps)) * u_ecran;
    float taille = mix(16.0, 128.0, h(f * 0.0317 + 1.0)) * u_echelle;
    float a = h(f * 0.053) * 6.2831 + u_temps;
    vec2 coins[4] = vec2[4](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));
    vec2 c = coins[gl_VertexID];
    vec2 p = centre + mat2(cos(a), sin(a), -sin(a), cos(a)) * c * (taille * 0.5);
    gl_Position = vec4(p / u_ecran * 2.0 - 1.0, 0.0, 1.0);
    v_uv = c * 0.5 + 0.5;
    v_coul = vec4(h(f * 0.071), h(f * 0.083), h(f * 0.097), 0.75);
}
"#;

const F2D: &str = r#"
uniform sampler2D u_tex;
in vec2 v_uv;
in vec4 v_coul;
out vec4 o_coul;
void main() {
    vec4 t = texture(u_tex, v_uv);
    o_coul = vec4(t.rgb * v_coul.rgb, t.a * v_coul.a);
}
"#;

const V3D: &str = r#"
in vec3 a_pos;
in vec3 a_nor;
uniform float u_temps;
uniform float u_aspect;
out vec3 v_pos;
out vec3 v_nor;
mat3 rot(vec3 a) {
    float cx = cos(a.x), sx = sin(a.x), cy = cos(a.y), sy = sin(a.y), cz = cos(a.z), sz = sin(a.z);
    mat3 rx = mat3(1.0, 0.0, 0.0, 0.0, cx, sx, 0.0, -sx, cx);
    mat3 ry = mat3(cy, 0.0, -sy, 0.0, 1.0, 0.0, sy, 0.0, cy);
    mat3 rz = mat3(cz, sz, 0.0, -sz, cz, 0.0, 0.0, 0.0, 1.0);
    return rz * ry * rx;
}
void main() {
    // de l'arrière vers l'avant : chaque pixel est calculé plusieurs fois, comme dans un vrai jeu
    int i = 299 - gl_InstanceID;
    float col = float(i % 10), lig = float((i / 10) % 10), couche = float(i / 100);
    vec3 centre = vec3((col - 4.5) * 2.0, (lig - 4.5) * 1.25, -12.0 - couche * 4.0);
    mat3 r = rot(vec3(u_temps * 0.7 + float(i), u_temps * 0.5 + float(i) * 0.3, float(i) * 0.11));
    vec3 p = a_pos + a_nor * 0.03 * sin(12.0 * a_pos.y + 3.0 * u_temps);
    vec3 m = r * p + centre;
    v_pos = m;
    v_nor = r * a_nor;
    float f = 1.0 / tan(0.5236);
    gl_Position = vec4(m.x * f / u_aspect, m.y * f, -1.002 * m.z - 0.2002, -m.z);
}
"#;

/// Passe 1 (géométrie) : chaque objet écrit sa couleur, sa normale et sa position dans trois images.
const F3D: &str = r#"
in vec3 v_pos;
in vec3 v_nor;
uniform sampler2D u_mat;
layout(location = 0) out vec4 o_alb;
layout(location = 1) out vec4 o_nor;
layout(location = 2) out vec4 o_pos;
void main() {
    vec3 t1 = texture(u_mat, v_pos.xy * 0.35).rgb;
    vec3 t2 = texture(u_mat, v_pos.zy * 0.6 + 0.3).rgb;
    vec3 t3 = texture(u_mat, v_pos.xz * 1.3 + 0.7).rgb;
    vec3 t4 = texture(u_mat, (v_pos.xy + v_pos.z) * 2.1).rgb;
    vec3 n = normalize(v_nor + (t3 - 0.5) * 0.5 + (t4 - 0.5) * 0.25);
    vec3 base = mix(vec3(0.90, 0.51, 0.18), vec3(0.35, 0.26, 0.19), t1.r) * (0.6 + 0.5 * t2.g);
    o_alb = vec4(base, t2.b);
    o_nor = vec4(n, 1.0);
    o_pos = vec4(v_pos, 1.0);
}
"#;

/// Passe 2 (éclairage) : plein écran, 6 lampes, à partir des trois images.
const FLUM: &str = r#"
uniform sampler2D u_alb;
uniform sampler2D u_nor;
uniform sampler2D u_pos;
uniform float u_temps;
in vec2 v_uv;
out vec4 o_coul;
float bruit(vec3 p) {
    float s = 0.0, a = 0.5;
    for (int k = 0; k < 3; k++) {
        s += a * sin(p.x * 3.1 + sin(p.y * 2.3 + u_temps)) * cos(p.z * 2.7 + sin(p.x * 1.7));
        p = p * 2.03 + vec3(1.7, 9.2, 3.4);
        a *= 0.5;
    }
    return s;
}
void main() {
    vec4 pos = texture(u_pos, v_uv);
    if (pos.w < 0.5) { o_coul = vec4(0.05, 0.04, 0.035, 1.0); return; }
    vec4 alb = texture(u_alb, v_uv);
    vec3 n = texture(u_nor, v_uv).xyz;
    vec3 p = pos.xyz;
    vec3 vue = normalize(-p);
    vec3 base = alb.rgb * (0.8 + 0.2 * bruit(p));
    vec3 c = base * 0.12;
    for (int k = 0; k < 6; k++) {
        float fk = float(k);
        vec3 lp = vec3(sin(u_temps + fk * 1.6) * 10.0, cos(u_temps * 0.7 + fk) * 6.0, -10.0 - fk * 3.0);
        vec3 l = lp - p;
        float d = length(l);
        l /= d;
        float diff = max(dot(n, l), 0.0);
        float spec = pow(max(dot(n, normalize(l + vue)), 0.0), 48.0) * alb.a;
        c += (base * diff + vec3(spec)) * (18.0 / (1.0 + d * d * 0.08)) * 0.06;
    }
    o_coul = vec4(c, 1.0);
}
"#;

/// Post-traitement plein écran : halo lumineux (flou de 49 points) et compression des tons, comme dans un jeu.
pub(crate) const VPOST: &str = r#"
out vec2 v_uv;
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const FPOST: &str = r#"
uniform sampler2D u_scene;
uniform vec2 u_pas;
in vec2 v_uv;
out vec4 o_coul;
void main() {
    vec3 s = vec3(0.0);
    float tot = 0.0;
    for (int y = -3; y <= 3; y++) {
        for (int x = -3; x <= 3; x++) {
            float w = exp(-float(x * x + y * y) * 0.18);
            s += texture(u_scene, v_uv + vec2(float(x), float(y)) * u_pas * 2.0).rgb * w;
            tot += w;
        }
    }
    vec3 c = texture(u_scene, v_uv).rgb + 0.25 * s / tot;
    c = c / (1.0 + c);
    o_coul = vec4(pow(c, vec3(1.0 / 2.2)), 1.0);
}
"#;

pub(crate) unsafe fn programme(gl: &glow::Context, v: &str, f: &str, attributs: &[&str]) -> Result<glow::Program, String> {
    let e = entete(gl);
    let prog = gl.create_program()?;
    let mut shaders = Vec::new();
    for (sorte, src) in [(glow::VERTEX_SHADER, v), (glow::FRAGMENT_SHADER, f)] {
        let s = gl.create_shader(sorte)?;
        gl.shader_source(s, &format!("{e}{src}"));
        gl.compile_shader(s);
        if !gl.get_shader_compile_status(s) {
            return Err(format!("Shader refusé par la carte : {}", gl.get_shader_info_log(s)));
        }
        gl.attach_shader(prog, s);
        shaders.push(s);
    }
    for (i, a) in attributs.iter().enumerate() {
        gl.bind_attrib_location(prog, i as u32, a);
    }
    gl.link_program(prog);
    if !gl.get_program_link_status(prog) {
        return Err(format!("Programme refusé par la carte : {}", gl.get_program_info_log(prog)));
    }
    for s in shaders {
        gl.detach_shader(prog, s);
        gl.delete_shader(s);
    }
    Ok(prog)
}

/// Tore de 128 × 48 segments (12 288 triangles).
pub(crate) fn tore() -> (Vec<f32>, Vec<u32>) {
    tore_detail(128, 48)
}

/// Tore de n1 × n2 segments (2 × n1 × n2 triangles), sommets = position + normale.
pub(crate) fn tore_detail(n1: u32, n2: u32) -> (Vec<f32>, Vec<u32>) {
    let (grand, petit) = (0.95f32, 0.4f32);
    let mut v = Vec::new();
    for i in 0..=n1 {
        let u = i as f32 / n1 as f32 * std::f32::consts::TAU;
        for j in 0..=n2 {
            let w = j as f32 / n2 as f32 * std::f32::consts::TAU;
            let (cu, su, cw, sw) = (u.cos(), u.sin(), w.cos(), w.sin());
            v.extend_from_slice(&[(grand + petit * cw) * cu, (grand + petit * cw) * su, petit * sw, cw * cu, cw * su, sw]);
        }
    }
    let mut idx = Vec::new();
    for i in 0..n1 {
        for j in 0..n2 {
            let a = i * (n2 + 1) + j;
            let b = (i + 1) * (n2 + 1) + j;
            idx.extend_from_slice(&[a, b, a + 1, b, b + 1, a + 1]);
        }
    }
    (v, idx)
}

impl Gpu {
    pub fn creer(gl: &glow::Context) -> Result<Gpu, String> {
        let v = gl.version();
        if !v.is_embedded && (v.major, v.minor) < (3, 3) || v.is_embedded && v.major < 3 {
            return Err(format!("OpenGL {}.{} : trop ancien pour les essais (il faut OpenGL 3.3)", v.major, v.minor));
        }
        unsafe {
            let p2d = programme(gl, V2D, F2D, &[])?;
            let p3d = programme(gl, V3D, F3D, &["a_pos", "a_nor"])?;
            let pfin = programme(gl, VPOST, FPOST, &[])?;
            let plum = programme(gl, VPOST, FLUM, &[])?;
            let vao_vide = gl.create_vertex_array()?;

            let (sommets, indices) = tore();
            let vao3d = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao3d));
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

            // image cachée 1920 × 1080 avec profondeur
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            let rb_couleur = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb_couleur));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, LARGEUR, HAUTEUR);
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(rb_couleur));
            let rb_prof = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb_prof));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, LARGEUR, HAUTEUR);
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(rb_prof));
            let etat = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if etat != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("Image cachée refusée par la carte (code {etat:#x})"));
            }

            // images en couleurs flottantes : 3 pour la géométrie (avec la profondeur), 1 pour l'éclairage
            let flottant = !gl.version().is_embedded || gl.supported_extensions().contains("GL_EXT_color_buffer_float");
            let (interne, sorte) = if flottant { (glow::RGBA16F, glow::HALF_FLOAT) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
            let image = || -> Result<glow::Texture, String> {
                let t = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, interne as i32, LARGEUR, HAUTEUR, 0, glow::RGBA, sorte, glow::PixelUnpackData::Slice(None));
                for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                }
                Ok(t)
            };
            let tex_g = [image()?, image()?, image()?];
            let fbo_g = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_g));
            for (i, t) in tex_g.iter().enumerate() {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0 + i as u32, glow::TEXTURE_2D, Some(*t), 0);
            }
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(rb_prof));
            gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1, glow::COLOR_ATTACHMENT2]);
            let etat_g = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            let tex_hdr = image()?;
            let fbo_hdr = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_hdr));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex_hdr), 0);
            let etat = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if etat != glow::FRAMEBUFFER_COMPLETE || etat_g != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("Images intermédiaires refusées par la carte (codes {etat_g:#x}, {etat:#x})"));
            }

            // texture de matière 2048 × 2048 avec ses réductions (mipmaps)
            let n = 2048usize;
            let mut px = vec![0u8; n * n * 4];
            let mut g = 0x1234_5678_9ABC_DEF1u64;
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

            // petite image pour l'aperçu dans la fenêtre
            let fbo_petit = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo_petit));
            let rb_petit = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb_petit));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, APERCU_L as i32, APERCU_H as i32);
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(rb_petit));
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);

            // texture : pastille ronde dégradée à bord doux
            let n = 256usize;
            let mut px = vec![0u8; n * n * 4];
            for y in 0..n {
                for x in 0..n {
                    let (dx, dy) = (x as f32 / n as f32 * 2.0 - 1.0, y as f32 / n as f32 * 2.0 - 1.0);
                    let d = (dx * dx + dy * dy).sqrt();
                    let a = ((1.0 - d) * 6.0).clamp(0.0, 1.0);
                    let anneau = 0.75 + 0.25 * (d * 18.0).sin();
                    let i = (y * n + x) * 4;
                    px[i] = (255.0 * anneau) as u8;
                    px[i + 1] = (255.0 * (1.0 - 0.4 * d)) as u8;
                    px[i + 2] = (255.0 * (0.6 + 0.4 * dx.abs())) as u8;
                    px[i + 3] = (255.0 * a) as u8;
                }
            }
            let tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                n as i32,
                n as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&px)),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);

            Ok(Gpu {
                p2d,
                p3d,
                vao_vide,
                vao3d,
                _vbo: vbo,
                _ebo: ebo,
                n_indices: indices.len() as i32,
                fbo,
                _rb_couleur: rb_couleur,
                _rb_prof: rb_prof,
                tex,
                pfin,
                plum,
                fbo_g,
                tex_g,
                fbo_hdr,
                tex_hdr,
                tex_mat,
                fbo_petit,
                debut: Instant::now(),
                triangles_objet: indices.len() as i64 / 3,
            })
        }
    }

    fn temps(&self) -> f32 {
        self.debut.elapsed().as_secs_f32()
    }

    unsafe fn preparer(&self, gl: &glow::Context) {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
        gl.viewport(0, 0, LARGEUR, HAUTEUR);
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::FRAMEBUFFER_SRGB);
        gl.color_mask(true, true, true, true);
    }

    /// Remet OpenGL dans l'état attendu par egui.
    unsafe fn restaurer(&self, gl: &glow::Context) {
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        gl.use_program(None);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.disable(glow::DEPTH_TEST);
        gl.disable(glow::CULL_FACE);
        gl.depth_mask(true);
        gl.blend_equation(glow::FUNC_ADD);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    }

    /// `images` images 2D ; `separes` = mode « petits dessins séparés ».
    pub fn lot_2d(&self, gl: &glow::Context, images: u32, separes: bool) {
        unsafe {
            self.preparer(gl);
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.p2d));
            gl.bind_vertex_array(Some(self.vao_vide));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
            let u = |n: &str| gl.get_uniform_location(self.p2d, n);
            gl.uniform_1_i32(u("u_tex").as_ref(), 0);
            gl.uniform_2_f32(u("u_ecran").as_ref(), LARGEUR as f32, HAUTEUR as f32);
            let (u_temps, u_base) = (u("u_temps"), u("u_base"));
            gl.uniform_1_f32(u("u_echelle").as_ref(), if separes { 0.25 } else { 1.0 });
            for k in 0..images {
                gl.clear_color(0.94, 0.92, 0.9, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                gl.uniform_1_f32(u_temps.as_ref(), self.temps() + k as f32 * 0.01);
                if separes {
                    for d in 0..N_DESSINS {
                        gl.uniform_1_i32(u_base.as_ref(), d * 7);
                        gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, 1);
                    }
                } else {
                    gl.uniform_1_i32(u_base.as_ref(), 0);
                    gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, N_SPRITES);
                }
            }
            gl.finish();
            self.restaurer(gl);
        }
    }

    pub fn lot_3d(&self, gl: &glow::Context, images: u32) {
        unsafe {
            self.preparer(gl);
            let u = |p: glow::Program, n: &str| gl.get_uniform_location(p, n);
            let (u_temps, u_aspect, u_mat) = (u(self.p3d, "u_temps"), u(self.p3d, "u_aspect"), u(self.p3d, "u_mat"));
            let u_lum: Vec<_> = ["u_alb", "u_nor", "u_pos", "u_temps"].iter().map(|n| u(self.plum, n)).collect();
            let (u_scene, u_pas) = (u(self.pfin, "u_scene"), u(self.pfin, "u_pas"));
            for k in 0..images {
                let t = self.temps() + k as f32 * 0.016;
                // 1. géométrie : couleur, normale, position de chaque pixel
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo_g));
                gl.disable(glow::BLEND);
                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LESS);
                gl.depth_mask(true);
                gl.enable(glow::CULL_FACE);
                gl.use_program(Some(self.p3d));
                gl.uniform_1_f32(u_aspect.as_ref(), LARGEUR as f32 / HAUTEUR as f32);
                gl.uniform_1_i32(u_mat.as_ref(), 0);
                gl.uniform_1_f32(u_temps.as_ref(), t);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_mat));
                gl.bind_vertex_array(Some(self.vao3d));
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
                gl.draw_elements_instanced(glow::TRIANGLES, self.n_indices, glow::UNSIGNED_INT, 0, N_OBJETS);
                // 2. éclairage plein écran
                gl.disable(glow::DEPTH_TEST);
                gl.disable(glow::CULL_FACE);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo_hdr));
                gl.use_program(Some(self.plum));
                for i in 0..3 {
                    gl.active_texture(glow::TEXTURE0 + i as u32);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_g[i]));
                    gl.uniform_1_i32(u_lum[i].as_ref(), i as i32);
                }
                gl.uniform_1_f32(u_lum[3].as_ref(), t);
                gl.bind_vertex_array(Some(self.vao_vide));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                // 3. post-traitement vers l'image finale
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.use_program(Some(self.pfin));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_hdr));
                gl.uniform_1_i32(u_scene.as_ref(), 0);
                gl.uniform_2_f32(u_pas.as_ref(), 1.0 / LARGEUR as f32, 1.0 / HAUTEUR as f32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
            for i in (0..3).rev() {
                gl.active_texture(glow::TEXTURE0 + i);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            gl.finish();
            self.restaurer(gl);
        }
    }

    /// Image réduite de la dernière image dessinée (RGBA, haut en haut), pour l'aperçu.
    pub fn apercu(&self, gl: &glow::Context) -> Vec<u8> {
        let (l, h) = (APERCU_L, APERCU_H);
        let mut px = vec![0u8; l * h * 4];
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.fbo_petit));
            gl.disable(glow::SCISSOR_TEST);
            gl.blit_framebuffer(0, 0, LARGEUR, HAUTEUR, 0, 0, l as i32, h as i32, glow::COLOR_BUFFER_BIT, glow::LINEAR);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.fbo_petit));
            gl.read_pixels(0, 0, l as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        let mut sortie = vec![0u8; px.len()];
        for y in 0..h {
            sortie[y * l * 4..(y + 1) * l * 4].copy_from_slice(&px[(h - 1 - y) * l * 4..(h - y) * l * 4]);
        }
        sortie
    }

    /// Image cachée 1920 × 1080 où se trouve la dernière image dessinée.
    pub fn image_finale(&self) -> glow::Framebuffer {
        self.fbo
    }

    pub fn n_objets() -> i32 {
        N_OBJETS
    }
    pub fn n_sprites() -> i32 {
        N_SPRITES
    }
    pub fn n_dessins() -> i32 {
        N_DESSINS
    }
}

/// Une mesure : on dessine par lots d'environ 50 ms (une image de l'interface) jusqu'à la durée voulue.
#[derive(Clone, Debug)]
pub struct Chrono {
    pub images: u64,
    pub secondes: f64,
    pub par_image: f64,
}

impl Default for Chrono {
    fn default() -> Self {
        Chrono { images: 0, secondes: 0.0, par_image: 0.02 }
    }
}

impl Chrono {
    /// Combien d'images dessiner dans le prochain lot.
    pub fn lot(&self) -> u32 {
        ((0.05 / self.par_image.max(1e-5)) as u32).clamp(1, 2000)
    }
    pub fn compter(&mut self, images: u32, t: f64) {
        self.images += images as u64;
        self.secondes += t;
        self.par_image = t / images as f64;
    }
    pub fn ips(&self) -> f64 {
        self.images as f64 / self.secondes.max(1e-9)
    }
}
