//! Renderizador 3D en GPU dentro del backend `glow` existente de `eframe`.
//!
//! Toda la geometría, matemáticas de cámara, selección de LOD y métricas del banco
//! viven en funciones puras (probables sin contexto GL). La parte GL queda reducida
//! a la gestión del FBO (MSAA + resolve), carga progresiva de ortofotos, horneado
//! único del mapa de sombras y tres pasadas (cielo, terreno en anillos, árboles
//! instanciados), guardando y restaurando todo el estado GL que `egui_glow` no reinicia.

use std::num::NonZeroU32;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use cometa_core::demo::HOME;
use cometa_core::demo_ortho::{self, GpuMosaic};
use cometa_core::demo_sim::{Pose, View};
use cometa_core::demo_world::{Kind, Tree, World, SUN};
use cometa_core::video::RgbFrame;
use eframe::glow::{self, HasContext};

/// Extensión universal de filtrado anisotrópico (AMD, Intel, NVIDIA, Apple).
const GL_TEXTURE_MAX_ANISOTROPY_EXT: u32 = 0x84FE;
const GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT: u32 = 0x84FF;

/// Distancia de transición entre malla detallada y simplificada (banda de 10 m con tramado).
pub const LOD_SPLIT_START_M: f64 = 85.0;
pub const LOD_SPLIT_END_M: f64 = 95.0;
/// Distancia a la que los árboles 3D se funden en la ortofoto lejana.
pub const TREE_FAR_START_M: f64 = 240.0;
pub const TREE_FAR_END_M: f64 = 265.0;

const SHADOW_SIZE: i32 = 2048;
/// Cobertura del mapa de sombras estático (±260 m alrededor de HOME).
const SHADOW_HALF_M: f32 = 260.0;

/// Tamaño fijo del FBO secundario de lectura GPU → CPU (`FPV_SIZE`: 960×540).
pub const READBACK_SIZE: (u32, u32) = (960, 540);
const READBACK_RGBA_BYTES: i32 = (READBACK_SIZE.0 * READBACK_SIZE.1 * 4) as i32;

/// Practice and the scripted route share the same default. An explicit CPU
/// override also works on machines where creating a 3D renderer is undesirable.
pub fn gpu_requested() -> bool {
    prefer_gpu(std::env::var("COMETA_RENDERER").ok().as_deref())
}

fn prefer_gpu(renderer: Option<&str>) -> bool {
    !renderer.is_some_and(|s| s.trim().eq_ignore_ascii_case("cpu"))
}

/// Escala de calidad por defecto: 75 % en Windows (Legion Go) y 100 % en macOS/Linux.
pub fn default_quality_scale() -> f32 {
    if let Ok(raw) = std::env::var("COMETA_GPU_SCALE") {
        if let Ok(v) = raw.trim().parse::<f32>() {
            if v.is_finite() {
                return v.clamp(0.4, 1.0);
            }
        }
    }
    if cfg!(windows) {
        0.75
    } else {
        1.0
    }
}

/// Convierte el rectángulo lógico del panel (puntos) + `pixels_per_point` + escala
/// en resolución física de render, acotada a [320×180, 1920×1080] y dimensiones pares.
pub fn target_resolution(panel_pts: [f32; 2], ppp: f32, scale: f32) -> (u32, u32) {
    let ppp = ppp.clamp(0.5, 4.0);
    let scale = scale.clamp(0.4, 1.0);
    let mut w = (panel_pts[0].max(1.0) * ppp * scale).round() as u32;
    let mut h = (panel_pts[1].max(1.0) * ppp * scale).round() as u32;
    if w > 1920 || h > 1080 {
        let k = (1920.0 / w as f32).min(1080.0 / h as f32);
        w = (w as f32 * k).round() as u32;
        h = (h as f32 * k).round() as u32;
    }
    w = (w.clamp(320, 1920)) & !1;
    h = (h.clamp(180, 1080)) & !1;
    (w.max(320), h.max(180))
}

// ---------------------------------------------------------------------------
// Matemáticas puras (matrices en orden de columna para OpenGL)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub fn mul(self, rhs: Self) -> Self {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut s = 0.0;
                for k in 0..4 {
                    s += self.0[k * 4 + row] * rhs.0[col * 4 + k];
                }
                out[col * 4 + row] = s;
            }
        }
        Self(out)
    }

    #[cfg(test)]
    pub fn mul_vec4(self, v: [f32; 4]) -> [f32; 4] {
        let mut out = [0.0f32; 4];
        for row in 0..4 {
            out[row] = self.0[row] * v[0]
                + self.0[4 + row] * v[1]
                + self.0[8 + row] * v[2]
                + self.0[12 + row] * v[3];
        }
        out
    }

    /// Matriz de vista OpenGL (-Z hacia delante) a partir de `demo_sim::View`.
    pub fn view_from(v: &View) -> Self {
        let r = v.r.map(|c| c as f32);
        let u = v.u.map(|c| c as f32);
        let b = v.f.map(|c| -(c as f32)); // +Z de cámara apunta hacia atrás
        let p = v.pos.map(|c| c as f32);
        let tx = -(r[0] * p[0] + r[1] * p[1] + r[2] * p[2]);
        let ty = -(u[0] * p[0] + u[1] * p[1] + u[2] * p[2]);
        let tz = -(b[0] * p[0] + b[1] * p[1] + b[2] * p[2]);
        Self([
            r[0], u[0], b[0], 0.0, // col 0
            r[1], u[1], b[1], 0.0, // col 1
            r[2], u[2], b[2], 0.0, // col 2
            tx, ty, tz, 1.0, // col 3
        ])
    }

    /// Perspectiva OpenGL con **Y invertida** para que la fila 0 del FBO sea la parte
    /// superior de la imagen (egui la muestra sin voltear y futura lectura PBO ya sale recta).
    pub fn perspective_flipped(aspect: f32, hfov_tan: f32, near: f32, far: f32) -> Self {
        let aspect = aspect.max(0.1);
        let fx = 1.0 / hfov_tan.max(1e-3);
        let fy = -fx * aspect;
        let dz = far - near;
        Self([
            fx,
            0.0,
            0.0,
            0.0,
            0.0,
            fy,
            0.0,
            0.0,
            0.0,
            0.0,
            -(far + near) / dz,
            -1.0,
            0.0,
            0.0,
            -(2.0 * far * near) / dz,
            0.0,
        ])
    }

    /// Proyección ortográfica estándar (para el mapa de sombras).
    pub fn ortho(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) -> Self {
        Self([
            2.0 / (r - l),
            0.0,
            0.0,
            0.0,
            0.0,
            2.0 / (t - b),
            0.0,
            0.0,
            0.0,
            0.0,
            -2.0 / (f - n),
            0.0,
            -(r + l) / (r - l),
            -(t + b) / (t - b),
            -(f + n) / (f - n),
            1.0,
        ])
    }

    /// Matriz de vista `look_at` (mundo +Z arriba).
    pub fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> Self {
        let f = norm3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
        let r = norm3(cross3(f, up));
        let u = cross3(r, f);
        let b = [-f[0], -f[1], -f[2]];
        let tx = -(r[0] * eye[0] + r[1] * eye[1] + r[2] * eye[2]);
        let ty = -(u[0] * eye[0] + u[1] * eye[1] + u[2] * eye[2]);
        let tz = -(b[0] * eye[0] + b[1] * eye[1] + b[2] * eye[2]);
        Self([
            r[0], u[0], b[0], 0.0, //
            r[1], u[1], b[1], 0.0, //
            r[2], u[2], b[2], 0.0, //
            tx, ty, tz, 1.0,
        ])
    }

    /// Inversa 4×4 general por cofactores (para reconstruir rayos en el shader del cielo).
    pub fn invert(self) -> Option<Self> {
        let m = self.0;
        let mut inv = [0.0f32; 16];
        inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
            + m[9] * m[7] * m[14]
            + m[13] * m[6] * m[11]
            - m[13] * m[7] * m[10];
        inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
            - m[8] * m[7] * m[14]
            - m[12] * m[6] * m[11]
            + m[12] * m[7] * m[10];
        inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
            + m[8] * m[7] * m[13]
            + m[12] * m[5] * m[11]
            - m[12] * m[7] * m[9];
        inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
            - m[8] * m[6] * m[13]
            - m[12] * m[5] * m[10]
            + m[12] * m[6] * m[9];
        inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
            - m[9] * m[3] * m[14]
            - m[13] * m[2] * m[11]
            + m[13] * m[3] * m[10];
        inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
            + m[8] * m[3] * m[14]
            + m[12] * m[2] * m[11]
            - m[12] * m[3] * m[10];
        inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
            - m[8] * m[3] * m[13]
            - m[12] * m[1] * m[11]
            + m[12] * m[3] * m[9];
        inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
            + m[8] * m[2] * m[13]
            + m[12] * m[1] * m[10]
            - m[12] * m[2] * m[9];
        inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
            + m[5] * m[3] * m[14]
            + m[13] * m[2] * m[7]
            - m[13] * m[3] * m[6];
        inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
            - m[4] * m[3] * m[14]
            - m[12] * m[2] * m[7]
            + m[12] * m[3] * m[6];
        inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
            + m[4] * m[3] * m[13]
            + m[12] * m[1] * m[7]
            - m[12] * m[3] * m[5];
        inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
            - m[4] * m[2] * m[13]
            - m[12] * m[1] * m[6]
            + m[12] * m[2] * m[5];
        inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
            - m[5] * m[3] * m[10]
            - m[9] * m[2] * m[7]
            + m[9] * m[3] * m[6];
        inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
            + m[4] * m[3] * m[10]
            + m[8] * m[2] * m[7]
            - m[8] * m[3] * m[6];
        inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
            - m[4] * m[3] * m[9]
            - m[8] * m[1] * m[7]
            + m[8] * m[3] * m[5];
        inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
            + m[4] * m[2] * m[9]
            + m[8] * m[1] * m[6]
            - m[8] * m[2] * m[5];
        let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
        if det.abs() < 1e-12 {
            return None;
        }
        let s = 1.0 / det;
        for c in &mut inv {
            *c *= s;
        }
        Some(Self(inv))
    }
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-9 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

/// Matriz vista-proyección de la luz solar para el mapa de sombras estático sobre L0.
pub fn sun_light_vp() -> Mat4 {
    let s = SUN.map(|c| c as f32);
    let eye = [s[0] * 300.0, s[1] * 300.0, s[2] * 300.0];
    let view = Mat4::look_at(eye, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let proj = Mat4::ortho(
        -SHADOW_HALF_M,
        SHADOW_HALF_M,
        -SHADOW_HALF_M,
        SHADOW_HALF_M,
        10.0,
        700.0,
    );
    proj.mul(view)
}

// ---------------------------------------------------------------------------
// Mallas puras: anillos de terreno y árboles procedurales
// ---------------------------------------------------------------------------

/// Genera una rejilla plana en `[-half_m, half_m]^2` con `cells × cells` celdas,
/// omitiendo las celdas cuyo centro cae dentro de `[-hole_m, hole_m]^2`.
pub fn build_ring_mesh(cells: u32, half_m: f32, hole_m: f32) -> (Vec<[f32; 2]>, Vec<u32>) {
    let n = cells + 1;
    let step = (2.0 * half_m) / cells as f32;
    let mut verts = Vec::with_capacity((n * n) as usize);
    for j in 0..n {
        let y = -half_m + j as f32 * step;
        for i in 0..n {
            let x = -half_m + i as f32 * step;
            verts.push([x, y]);
        }
    }
    let mut indices = Vec::with_capacity((cells * cells * 6) as usize);
    for j in 0..cells {
        let cy = -half_m + (j as f32 + 0.5) * step;
        for i in 0..cells {
            let cx = -half_m + (i as f32 + 0.5) * step;
            if hole_m > 0.0 && cx.abs() < hole_m && cy.abs() < hole_m {
                continue;
            }
            let a = j * n + i;
            let b = a + 1;
            let c = a + n;
            let d = c + 1;
            // CCW viendo desde +Z (arriba).
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    (verts, indices)
}

/// Encaja el centro de un anillo al múltiplo más cercano de `step` para evitar
/// temblor de vértices al desplazarse la cámara.
pub fn snap_origin(cam_xy: [f64; 2], step: f64) -> [f32; 2] {
    [
        ((cam_xy[0] / step).round() * step) as f32,
        ((cam_xy[1] / step).round() * step) as f32,
    ]
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TreeVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// `[part, ao]`: part=0 tronco/ramas, part=1 copa; ao ∈ [0.35, 1.0].
    pub part_ao: [f32; 2],
}

pub struct TreeMesh {
    pub verts: Vec<TreeVertex>,
    pub indices: Vec<u32>,
}

/// Instancia por árbol (32 bytes, divisor=1).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeInstance {
    /// `[e, n, base_z, height]`
    pub pos_h: [f32; 4],
    /// `[crown_r, trunk_r, yaw_rad, seed_unit]`
    pub shape: [f32; 4],
}

impl TreeInstance {
    pub fn from_tree(t: &Tree) -> Self {
        let seed_unit = (t.seed as f64 / f64::from(u32::MAX)) as f32;
        let yaw_rad = seed_unit * std::f32::consts::TAU;
        Self {
            pos_h: [t.e as f32, t.n as f32, t.base as f32, t.height as f32],
            shape: [t.crown_r as f32, t.trunk_r() as f32, yaw_rad, seed_unit],
        }
    }
}

/// Lotes por especie y LOD para el cuadro actual.
#[derive(Default, Debug)]
pub struct LodBuckets {
    pub encina_hi: Vec<TreeInstance>,
    pub encina_lo: Vec<TreeInstance>,
    pub pino_hi: Vec<TreeInstance>,
    pub pino_lo: Vec<TreeInstance>,
    pub matorral_hi: Vec<TreeInstance>,
    pub matorral_lo: Vec<TreeInstance>,
}

/// Clasifica los árboles dentro de `TREE_FAR_END_M` en lotes de LOD alto y bajo,
/// con solape en `[LOD_SPLIT_START_M, LOD_SPLIT_END_M]` para el fundido por tramado.
pub fn select_lod(trees: &[Tree], cam_xy: [f64; 2]) -> LodBuckets {
    let mut out = LodBuckets::default();
    for t in trees {
        let dist = (t.e - cam_xy[0]).hypot(t.n - cam_xy[1]);
        if dist > TREE_FAR_END_M {
            continue;
        }
        let inst = TreeInstance::from_tree(t);
        let hi = dist <= LOD_SPLIT_END_M;
        let lo = dist >= LOD_SPLIT_START_M;
        match t.kind {
            Kind::Encina => {
                if hi {
                    out.encina_hi.push(inst);
                }
                if lo {
                    out.encina_lo.push(inst);
                }
            }
            Kind::Pino => {
                if hi {
                    out.pino_hi.push(inst);
                }
                if lo {
                    out.pino_lo.push(inst);
                }
            }
            Kind::Matorral => {
                if hi {
                    out.matorral_hi.push(inst);
                }
                if lo {
                    out.matorral_lo.push(inst);
                }
            }
        }
    }
    out
}

/// Añade un cilindro/rama cónica entre `a` y `b` (en coordenadas normalizadas de tronco:
/// X/Y en múltiplos de `trunk_r`, Z en fracción de `height`).
/// El radio se escala en Z por `1/20` (proporción típica tronco/altura) para evitar que
/// las ramas inclinadas se estiren verticalmente al multiplicar Z por `height`.
fn push_limb(
    mesh: &mut TreeMesh,
    a: [f32; 3],
    b: [f32; 3],
    radii: [f32; 2],
    sides: u32,
    ao: [f32; 2],
) {
    const Z_RATIO: f32 = 22.0;
    let [ra, rb] = radii;
    let [ao_a, ao_b] = ao;
    // Dirección en espacio métrico aproximado (XY en radios, Z en 22·radios).
    let dir = norm3([b[0] - a[0], b[1] - a[1], (b[2] - a[2]) * Z_RATIO]);
    let ref_up = if dir[2].abs() > 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let u = norm3(cross3(dir, ref_up));
    let v = cross3(dir, u);
    let base = mesh.verts.len() as u32;
    for s in 0..sides {
        let ang = (s as f32 / sides as f32) * std::f32::consts::TAU;
        let (sa, ca) = ang.sin_cos();
        let n = norm3([
            u[0] * ca + v[0] * sa,
            u[1] * ca + v[1] * sa,
            u[2] * ca + v[2] * sa,
        ]);
        mesh.verts.push(TreeVertex {
            pos: [
                a[0] + n[0] * ra,
                a[1] + n[1] * ra,
                a[2] + n[2] * ra / Z_RATIO,
            ],
            normal: n,
            part_ao: [0.0, ao_a],
        });
        mesh.verts.push(TreeVertex {
            pos: [
                b[0] + n[0] * rb,
                b[1] + n[1] * rb,
                b[2] + n[2] * rb / Z_RATIO,
            ],
            normal: n,
            part_ao: [0.0, ao_b],
        });
    }
    for s in 0..sides {
        let next = (s + 1) % sides;
        let a0 = base + s * 2;
        let b0 = a0 + 1;
        let a1 = base + next * 2;
        let b1 = a1 + 1;
        mesh.indices.extend_from_slice(&[a0, a1, b1, a0, b1, b0]);
    }
}

/// Añade un lóbulo irregular de copa (esfera UV deformada deterministamente) en espacio
/// de copa normalizado (X/Y en fracción de `crown_r`, Z en fracción de `rz` sobre `cz`).
fn push_lobe(
    mesh: &mut TreeMesh,
    center: [f32; 3],
    radii: [f32; 3],
    rings: u32,
    segs: u32,
    seed: f32,
) {
    let base = mesh.verts.len() as u32;
    let stride = segs + 1;
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        let (sp, cp) = phi.sin_cos();
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let theta = u * std::f32::consts::TAU;
            let (st, ct) = theta.sin_cos();
            let dir = [sp * ct, sp * st, cp];
            // Ondulación orgánica de ramas/hojas sin romper la silueta.
            let bump = 1.0
                + 0.14 * (dir[0] * 3.7 + seed).sin() * (dir[1] * 4.1 - seed * 0.7).cos()
                + 0.08 * (dir[2] * 5.3 + dir[0] * 2.9 + seed * 1.3).sin();
            let p = [
                center[0] + dir[0] * radii[0] * bump,
                center[1] + dir[1] * radii[1] * bump,
                center[2] + dir[2] * radii[2] * bump,
            ];
            // Normal esférica combinada (global de la copa + local del lóbulo) para dar
            // volumen suave y legible desde cualquier ángulo.
            let n = norm3([
                p[0] * 0.6 + dir[0] * 0.4,
                p[1] * 0.6 + dir[1] * 0.4,
                p[2] * 0.65 + dir[2] * 0.35 + 0.15,
            ]);
            // AO horneada: más oscura en el interior y bajo la copa, brillante arriba.
            let dist_c = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            let ao =
                (0.42 + 0.32 * dist_c.clamp(0.0, 1.1) + 0.28 * (p[2] * 0.5 + 0.5)).clamp(0.38, 1.0);
            mesh.verts.push(TreeVertex {
                pos: p,
                normal: n,
                part_ao: [1.0, ao],
            });
        }
    }
    for r in 0..rings {
        for s in 0..segs {
            let a = base + r * stride + s;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

/// Encina mediterránea: tronco con raíz ensanchada, 3 horquillas visibles bajo la copa
/// y lóbulos irregulares con huecos que dejan ver detrás al girar.
pub fn build_oak_mesh(high: bool) -> TreeMesh {
    let mut m = TreeMesh {
        verts: Vec::new(),
        indices: Vec::new(),
    };
    let sides = if high { 10 } else { 5 };
    // Base enterrada -0.05*height con raíz ensanchada y estrechamiento hacia la cruz.
    push_limb(
        &mut m,
        [0.0, 0.0, -0.05],
        [0.05, -0.03, 0.14],
        [1.38, 1.02],
        sides,
        [0.52, 0.72],
    );
    push_limb(
        &mut m,
        [0.05, -0.03, 0.14],
        [0.02, 0.04, 0.44],
        [1.02, 0.78],
        sides,
        [0.72, 0.64],
    );
    if high {
        // Tres ramas primarias saliendo de la cruz hacia los lóbulos de la copa.
        let limbs = [
            ([0.03, 0.02, 0.19], [7.6, 2.2, 0.56], [0.62, 0.24]),
            ([0.02, 0.04, 0.23], [-7.2, 3.4, 0.59], [0.54, 0.22]),
            ([0.02, 0.01, 0.16], [1.7, -7.5, 0.55], [0.56, 0.22]),
        ];
        for (a, b, radii) in limbs {
            push_limb(&mut m, a, b, radii, 6, [0.64, 0.52]);
        }
    }
    // Más racimos exteriores con el mismo presupuesto de triángulos.
    let (rings, segs) = if high { (7, 9) } else { (4, 6) };
    // Lóbulos en espacio normalizado de la copa (centrados en z = 0.62*h, rz = 0.38*h).
    let lobes: &[([f32; 3], [f32; 3], f32)] = if high {
        &[
            ([0.0, 0.0, 0.18], [0.58, 0.56, 0.62], 1.1),
            ([0.52, 0.14, -0.06], [0.48, 0.44, 0.48], 2.3),
            ([-0.48, 0.24, 0.02], [0.48, 0.46, 0.50], 3.7),
            ([0.12, -0.52, -0.08], [0.46, 0.44, 0.46], 4.9),
            ([-0.22, -0.44, 0.06], [0.44, 0.42, 0.45], 5.8),
            ([0.34, 0.44, 0.12], [0.42, 0.40, 0.44], 6.4),
            ([-0.46, -0.18, -0.12], [0.42, 0.38, 0.42], 7.2),
            ([0.16, 0.08, 0.52], [0.42, 0.40, 0.38], 8.5),
            ([0.48, -0.26, -0.16], [0.38, 0.36, 0.36], 9.1),
            ([0.72, 0.19, -0.41], [0.23, 0.26, 0.32], 10.1),
            ([-0.66, 0.32, -0.31], [0.28, 0.24, 0.30], 11.7),
            ([-0.36, -0.67, -0.23], [0.29, 0.27, 0.28], 12.2),
            ([-0.22, 0.68, 0.16], [0.24, 0.25, 0.31], 13.5),
        ]
    } else {
        &[
            ([0.0, 0.0, 0.12], [0.76, 0.74, 0.72], 1.1),
            ([0.44, 0.18, -0.10], [0.50, 0.48, 0.46], 2.3),
            ([-0.42, -0.20, -0.06], [0.50, 0.46, 0.46], 3.7),
            ([0.05, 0.36, 0.22], [0.46, 0.44, 0.42], 4.9),
        ]
    };
    for &(c, r, s) in lobes {
        push_lobe(&mut m, c, r, rings, segs, s);
    }
    m
}

/// Pino mediterráneo: tronco recto alto y copa aparasolada en pisos.
pub fn build_pine_mesh(high: bool) -> TreeMesh {
    let mut m = TreeMesh {
        verts: Vec::new(),
        indices: Vec::new(),
    };
    let sides = if high { 7 } else { 5 };
    push_limb(
        &mut m,
        [0.0, 0.0, -0.04],
        [0.0, 0.0, 0.78],
        [1.20, 0.52],
        sides,
        [0.55, 0.70],
    );
    let (rings, segs) = if high { (5, 8) } else { (4, 6) };
    let lobes: &[([f32; 3], [f32; 3], f32)] = if high {
        &[
            ([0.0, 0.0, 0.20], [0.92, 0.90, 0.78], 1.5),
            ([0.42, 0.16, -0.18], [0.56, 0.54, 0.54], 2.9),
            ([-0.38, 0.24, -0.14], [0.54, 0.52, 0.52], 4.1),
            ([0.04, -0.42, -0.16], [0.54, 0.52, 0.52], 5.3),
            ([0.0, 0.0, 0.55], [0.60, 0.58, 0.48], 6.7),
        ]
    } else {
        &[
            ([0.0, 0.0, 0.12], [0.96, 0.94, 0.86], 1.5),
            ([0.0, 0.0, 0.48], [0.64, 0.62, 0.52], 6.7),
        ]
    };
    for &(c, r, s) in lobes {
        push_lobe(&mut m, c, r, rings, segs, s);
    }
    m
}

/// Matorral bajo irregular (sin tronco visto).
pub fn build_shrub_mesh(high: bool) -> TreeMesh {
    let mut m = TreeMesh {
        verts: Vec::new(),
        indices: Vec::new(),
    };
    let (rings, segs) = if high { (5, 8) } else { (3, 6) };
    let lobes: &[([f32; 3], [f32; 3], f32)] = if high {
        &[
            ([0.0, 0.0, 0.0], [0.68, 0.66, 0.86], 2.1),
            ([0.40, 0.18, -0.14], [0.54, 0.50, 0.68], 3.4),
            ([-0.36, 0.22, -0.10], [0.52, 0.48, 0.70], 4.7),
            ([-0.08, -0.38, -0.16], [0.54, 0.50, 0.66], 6.0),
        ]
    } else {
        &[([0.0, 0.0, -0.04], [0.92, 0.90, 0.92], 2.1)]
    };
    for &(c, r, s) in lobes {
        push_lobe(&mut m, c, r, rings, segs, s);
    }
    m
}

// ---------------------------------------------------------------------------
// Informe JSON del banco (--demo-bench)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BenchReport {
    pub gpu: String,
    pub renderer: String,
    pub resolution: [u32; 2],
    pub sample_kind: &'static str,
    pub simulated_s: f64,
    pub dropped_time_s: f64,
    pub active_wall_s: f64,
    pub observed_fps: f64,
    pub frame_interval_p95_ms: f64,
    pub frames: usize,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub stalls_over_50ms: usize,
}

impl BenchReport {
    pub fn from_samples(
        gpu: String,
        renderer: String,
        resolution: [u32; 2],
        render_ms: Option<&[f64]>,
        intervals_ms: &[f64],
        simulated_s: f64,
        dropped_time_s: f64,
    ) -> Self {
        fn ordered(samples: &[f64]) -> Vec<f64> {
            let mut sorted: Vec<_> = samples
                .iter()
                .copied()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .collect();
            sorted.sort_by(f64::total_cmp);
            sorted
        }
        fn pct(sorted: &[f64], p: f64) -> f64 {
            let idx = (sorted.len().saturating_sub(1) as f64 * p).round() as usize;
            sorted.get(idx).map_or(0.0, |v| (v * 100.0).round() / 100.0)
        }
        let intervals = ordered(intervals_ms);
        let render = render_ms.map(ordered);
        let sorted = render.as_deref().unwrap_or(&intervals);
        let active_wall_s = intervals.iter().sum::<f64>() / 1000.;
        let max_ms = pct(sorted, 1.);
        let stalls_over_50ms = sorted.iter().filter(|&&v| v > 50.0).count();
        Self {
            gpu,
            renderer,
            resolution,
            sample_kind: if render.is_some() {
                "gpu_render"
            } else {
                "cpu_frame_interval"
            },
            simulated_s,
            dropped_time_s,
            active_wall_s,
            observed_fps: if active_wall_s > 0. {
                intervals.len() as f64 / active_wall_s
            } else {
                0.
            },
            frame_interval_p95_ms: pct(&intervals, 0.95),
            frames: sorted.len(),
            p50_ms: pct(sorted, 0.50),
            p95_ms: pct(sorted, 0.95),
            max_ms,
            stalls_over_50ms,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

// ---------------------------------------------------------------------------
// Shaders GLSL (compatibles con GL 3.3 Core y GL ES 3.0)
// ---------------------------------------------------------------------------

const SKY_VERT: &str = r#"
out vec2 v_ndc;
void main() {
    vec2 p = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_ndc = p;
    gl_Position = vec4(p, 0.9999, 1.0);
}
"#;

// Ruido continuo compartido por los materiales, siempre en coordenadas del mundo.
const SURFACE_NOISE: &str = r#"
float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 s = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + vec2(1.0, 0.0));
    float c = hash21(i + vec2(0.0, 1.0));
    float d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

"#;

const SKY_FRAG: &str = r#"
in vec2 v_ndc;
out vec4 frag_color;

uniform mat4 u_inv_vp;
uniform vec3 u_cam_pos;
uniform vec3 u_sun;

vec3 to_srgb(vec3 c) {
    return pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2));
}

void main() {
    vec4 far_w = u_inv_vp * vec4(v_ndc, 1.0, 1.0);
    vec3 dir = normalize(far_w.xyz / far_w.w - u_cam_pos);
    float up = clamp(dir.z, 0.0, 1.0);
    vec3 haze = pow(vec3(218.0, 222.0, 222.0) / 255.0, vec3(2.2));
    vec3 zenith = pow(vec3(46.0, 102.0, 162.0) / 255.0, vec3(2.2));
    vec3 col = mix(haze, zenith, pow(up, 0.39));
    if (up > 0.04) {
        vec2 uv = (u_cam_pos.xy + 700.0 * dir.xy / up) / 650.0;
        float cloud = 0.57 * vnoise(uv)
                    + 0.28 * vnoise(mat2(2.4, -1.6, 1.6, 2.4) * uv)
                    + 0.15 * vnoise(uv * 7.5);
        float cover = smoothstep(0.47, 0.77, cloud) * smoothstep(0.04, 0.32, up);
        col = mix(col, vec3(0.94, 0.90, 0.82), cover * 0.61);
    }
    // Sol discreto y halo cálido coherentes con la dirección de las sombras.
    float s = max(dot(dir, normalize(u_sun)), 0.0);
    col += vec3(1.0, 0.95, 0.84) * (0.18 * pow(s, 24.0) + 0.9 * smoothstep(0.9992, 0.9998, s));
    frag_color = vec4(to_srgb(col), 1.0);
}
"#;

const TERRAIN_VERT: &str = r#"
layout(location = 0) in vec2 a_xy;

uniform mat4 u_vp;
uniform mat4 u_light_vp;
uniform vec2 u_ring_origin;
uniform sampler2D u_heightmap;
uniform vec2 u_grid_origin;
uniform float u_grid_cell;
uniform ivec2 u_grid_size;

out vec3 v_world;
out vec3 v_normal;
out vec4 v_light_clip;

float sample_h(vec2 en) {
    if (u_grid_size.x < 2 || u_grid_size.y < 2) {
        return 0.0;
    }
    vec2 g = clamp((en - u_grid_origin) / u_grid_cell, vec2(0.0), vec2(u_grid_size - 1));
    ivec2 i0 = min(ivec2(floor(g)), u_grid_size - 2);
    vec2 f = g - vec2(i0);
    float h00 = texelFetch(u_heightmap, i0, 0).r;
    float h10 = texelFetch(u_heightmap, i0 + ivec2(1, 0), 0).r;
    float h01 = texelFetch(u_heightmap, i0 + ivec2(0, 1), 0).r;
    float h11 = texelFetch(u_heightmap, i0 + ivec2(1, 1), 0).r;
    return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y);
}

void main() {
    vec2 en = u_ring_origin + a_xy;
    float h = sample_h(en);
    float d = max(u_grid_cell, 0.5);
    float dx = (sample_h(en + vec2(d, 0.0)) - sample_h(en - vec2(d, 0.0))) / (2.0 * d);
    float dy = (sample_h(en + vec2(0.0, d)) - sample_h(en - vec2(0.0, d))) / (2.0 * d);
    v_world = vec3(en, h);
    v_normal = normalize(vec3(-dx, -dy, 1.0));
    v_light_clip = u_light_vp * vec4(v_world, 1.0);
    gl_Position = u_vp * vec4(v_world, 1.0);
}
"#;

const TERRAIN_FRAG: &str = r#"
in vec3 v_world;
in vec3 v_normal;
in vec4 v_light_clip;
out vec4 frag_color;

uniform vec3 u_cam_pos;
uniform vec3 u_drone_pos;
uniform vec3 u_sun;
uniform sampler2D u_ortho0;
uniform sampler2D u_ortho1;
uniform sampler2D u_ortho2;
uniform vec4 u_ortho_xform[3]; // (home_u, home_v, px_per_m / w, px_per_m / h)
uniform vec2 u_ortho_fade[3];  // (fade_px / w, fade_px / h)
uniform int u_ortho_ready;     // bitmask: 1=z19, 2=z17, 4=z15
uniform vec3 u_ortho_mean;
uniform sampler2D u_shadow_map;

vec3 from_srgb(vec3 c) {
    return pow(clamp(c, 0.0, 1.0), vec3(2.2));
}

vec3 to_srgb(vec3 c) {
    return pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2));
}

float edge_alpha(vec2 uv, vec2 fade) {
    vec2 d = min(uv, 1.0 - uv);
    vec2 a = clamp(d / max(fade, vec2(1e-4)), 0.0, 1.0);
    return min(a.x, a.y);
}

vec3 sample_ortho(vec2 en) {
    vec3 col = from_srgb(u_ortho_mean);
    // De grueso a fino: cada mosaico disponible se funde suavemente en su borde.
    if ((u_ortho_ready & 4) != 0) {
        vec4 xf = u_ortho_xform[2];
        vec2 uv = vec2(xf.x + en.x * xf.z, xf.y - en.y * xf.w);
        float a = edge_alpha(uv, u_ortho_fade[2]);
        if (a > 0.0) {
            col = mix(col, from_srgb(texture(u_ortho2, uv).rgb), a);
        }
    }
    if ((u_ortho_ready & 2) != 0) {
        vec4 xf = u_ortho_xform[1];
        vec2 uv = vec2(xf.x + en.x * xf.z, xf.y - en.y * xf.w);
        float a = edge_alpha(uv, u_ortho_fade[1]);
        if (a > 0.0) {
            col = mix(col, from_srgb(texture(u_ortho1, uv).rgb), a);
        }
    }
    if ((u_ortho_ready & 1) != 0) {
        vec4 xf = u_ortho_xform[0];
        vec2 uv = vec2(xf.x + en.x * xf.z, xf.y - en.y * xf.w);
        float a = edge_alpha(uv, u_ortho_fade[0]);
        if (a > 0.0) {
            col = mix(col, from_srgb(texture(u_ortho0, uv).rgb), a);
        }
    }
    return col;
}

float sample_shadow(vec4 lc) {
    vec3 proj = lc.xyz / lc.w * 0.5 + 0.5;
    if (proj.x <= 0.01 || proj.x >= 0.99 || proj.y <= 0.01 || proj.y >= 0.99 || proj.z > 1.0) {
        return 1.0;
    }
    // Fundido suave en el borde del mapa de sombras para evitar cortes.
    float border = min(min(proj.x, 1.0 - proj.x), min(proj.y, 1.0 - proj.y));
    float fade = smoothstep(0.01, 0.06, border);
    float bias = 0.0014;
    vec2 texel = 1.0 / vec2(textureSize(u_shadow_map, 0));
    float lit = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float d = texture(u_shadow_map, proj.xy + vec2(float(x), float(y)) * texel).r;
            lit += (proj.z - bias <= d) ? 1.0 : 0.0;
        }
    }
    return mix(1.0, lit / 9.0, fade);
}

void main() {
    vec3 sun = normalize(u_sun);
    float dist = length(v_world - u_cam_pos);
    vec2 en = v_world.xy;
    vec3 albedo = sample_ortho(en);

    // La tierra y la hierba seca conservan su escala al acercarse. Filtrar
    // según la huella proyectada impide que el grano parpadee en el horizonte.
    float footprint = max(length(dFdx(en)), length(dFdy(en)));
    float grain_w = 1.0 - smoothstep(0.018, 0.23, footprint);
    if (grain_w > 0.001) {
        float clump = vnoise(en * 2.1) - 0.5;
        float grain = vnoise(mat2(8.5, -11.5, 8.5, 11.5) * en) - 0.5;
        float straw = (vnoise(mat2(34.0, -8.0, 12.0, 21.0) * en) - 0.5)
                    * (1.0 - smoothstep(0.018, 0.075, footprint));
        float grass = 1.0 - smoothstep(0.42, 0.70, albedo.g);
        float roughness = (0.32*clump + 0.46*grain + 0.66*straw) * (0.45 + 0.55*grass);
        vec3 warmth = vec3(1.0, 0.0, -1.65) * grass * (0.05 + 0.18*clump);
        albedo *= max(vec3(0.12), 1.0 + grain_w * (roughness + warmth));
    }

    // Pad de despegue en HOME (radio 2.3 m, igual que demo_sim::pad).
    float r_home = length(en);
    if (r_home < 2.3) {
        vec3 asphalt = from_srgb(vec3(64.0, 66.0, 70.0) / 255.0);
        vec3 white = from_srgb(vec3(232.0, 232.0, 226.0) / 255.0);
        vec2 a = abs(en);
        bool ring = (r_home >= 1.85 && r_home <= 2.05);
        bool leg = (a.x >= 0.55 && a.x <= 0.80 && a.y < 1.0);
        bool bar = (a.x < 0.80 && a.y < 0.12);
        vec3 pad_col = (ring || leg || bar) ? white : asphalt;
        float edge = 1.0 - smoothstep(2.15, 2.30, r_home);
        albedo = mix(albedo, pad_col, edge);
    }

    // Iluminación solar + sombra estática horneada.
    float ndl = max(dot(normalize(v_normal), sun), 0.0);
    float sh = sample_shadow(v_light_clip);
    float flat_ref = 0.52 + 0.48 * sun.z;
    float light = (0.48 + 0.52 * ndl * mix(0.32, 1.0, sh)) / flat_ref;

    // Sombra suave del dron proyectada sobre el suelo siguiendo el rayo solar.
    float agl = max(u_drone_pos.z - v_world.z, 0.0);
    if (agl < 22.0) {
        vec2 shadow_center = u_drone_pos.xy - sun.xy * (agl / max(sun.z, 0.25));
        float d_sh = length(en - shadow_center);
        float rad = 0.22 + 0.065 * agl;
        float strength = 0.52 * exp(-agl / 8.0) * (1.0 - smoothstep(rad * 0.35, rad * 1.6, d_sh));
        light *= (1.0 - strength);
    }

    vec3 col = albedo * light;
    vec3 haze = from_srgb(vec3(218.0, 222.0, 222.0) / 255.0);
    float fog = 1.0 - exp(-dist / 1100.0);
    col = mix(col, haze, fog);
    frag_color = vec4(to_srgb(col), 1.0);
}
"#;

const TREE_VERT: &str = r#"
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_part_ao;
layout(location = 3) in vec4 i_pos_h;   // (e, n, base_z, height)
layout(location = 4) in vec4 i_shape;   // (crown_r, trunk_r, yaw_rad, seed)

uniform mat4 u_vp;
uniform mat4 u_light_vp;
uniform vec2 u_crown_frac; // (cz_frac, rz_frac) según especie

out vec3 v_world;
out vec3 v_normal;
out float v_part;
out float v_ao;
out float v_seed;
out vec4 v_light_clip;

void main() {
    float cy = cos(i_shape.z);
    float sy = sin(i_shape.z);
    mat2 rot = mat2(cy, sy, -sy, cy);

    float h = i_pos_h.w;
    float crown_r = i_shape.x;
    float trunk_r = max(i_shape.y, 0.08);
    vec3 local;
    if (a_part_ao.x < 0.5) {
        // Tronco y horquillas: X/Y en múltiplos de trunk_r, Z en fracción de height.
        local = vec3(a_pos.xy * trunk_r, a_pos.z * h);
    } else {
        // Copa: centrada en cz_frac*h con semiejes (crown_r, crown_r, rz_frac*h).
        float cz = u_crown_frac.x * h;
        float rz = u_crown_frac.y * h;
        local = vec3(a_pos.xy * crown_r, cz + a_pos.z * rz);
    }
    vec2 xy = rot * local.xy;
    vec3 world = vec3(i_pos_h.xy + xy, i_pos_h.z + local.z);
    vec2 nxy = rot * a_normal.xy;

    v_world = world;
    v_normal = normalize(vec3(nxy, a_normal.z));
    v_part = a_part_ao.x;
    v_ao = a_part_ao.y;
    v_seed = i_shape.w;
    v_light_clip = u_light_vp * vec4(world, 1.0);
    gl_Position = u_vp * vec4(world, 1.0);
}
"#;

const TREE_FRAG: &str = r#"
in vec3 v_world;
in vec3 v_normal;
in float v_part;
in float v_ao;
in float v_seed;
in vec4 v_light_clip;
out vec4 frag_color;

uniform vec3 u_cam_pos;
uniform vec3 u_sun;
uniform vec3 u_leaf_tint;  // color base de copa (sRGB 0..1)
uniform vec4 u_fade_range; // (in_start, in_end, out_start, out_end) en metros
uniform sampler2D u_shadow_map;

vec3 from_srgb(vec3 c) {
    return pow(clamp(c, 0.0, 1.0), vec3(2.2));
}

vec3 to_srgb(vec3 c) {
    return pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2));
}

float bayer4(vec2 p) {
    ivec2 c = ivec2(mod(floor(p), 4.0));
    int b0 = ((c.x & 1) ^ (c.y & 1)) * 2 + (c.y & 1);
    int b1 = (((c.x >> 1) & 1) ^ ((c.y >> 1) & 1)) * 2 + ((c.y >> 1) & 1);
    return (float(b0 * 4 + b1) + 0.5) / 16.0;
}

float sample_shadow(vec4 lc) {
    vec3 proj = lc.xyz / lc.w * 0.5 + 0.5;
    if (proj.x <= 0.01 || proj.x >= 0.99 || proj.y <= 0.01 || proj.y >= 0.99 || proj.z > 1.0) {
        return 1.0;
    }
    float d = texture(u_shadow_map, proj.xy).r;
    return (proj.z - 0.004 <= d) ? 1.0 : 0.45;
}

void main() {
    float footprint = max(length(dFdx(v_world)), length(dFdy(v_world)));
    float dist = length(v_world.xy - u_cam_pos.xy);
    float alpha = 1.0;
    if (u_fade_range.y > u_fade_range.x) {
        alpha *= smoothstep(u_fade_range.x, u_fade_range.y, dist);
    }
    if (u_fade_range.w > u_fade_range.z) {
        alpha *= 1.0 - smoothstep(u_fade_range.z, u_fade_range.w, dist);
    }
    if (alpha < 0.999 && alpha < bayer4(gl_FragCoord.xy)) {
        discard;
    }

    vec3 n = normalize(v_normal);
    vec3 sun = normalize(u_sun);
    float ndl = max(dot(n, sun), 0.0);
    float hemi = 0.5 + 0.5 * n.z;

    vec3 view_dir = normalize(u_cam_pos - v_world);
    vec3 albedo;
    if (v_part < 0.5) {
        float ridge = vnoise(vec2(dot(v_world.xy, vec2(18.0, 24.0)), v_world.z*3.5)) - 0.5;
        float crack = vnoise(vec2(dot(v_world.xy, vec2(43.0,-32.0)), v_world.z*6.0)) - 0.5;
        albedo = from_srgb(vec3(96.0, 74.0, 56.0) / 255.0) * (1.0 + 0.88*ridge + 0.60*crack);
    } else {
        vec2 uv = vec2(dot(v_world, vec3(1.0, 0.53, 0.34)), dot(v_world, vec3(-0.32, 0.62, 1.0)));
        float clump = vnoise(uv * vec2(2.35, 2.65)) - 0.5;
        float tuft = vnoise((v_world.xy + vec2(1.0, -1.0)*v_world.z) * 6.5) - 0.5;
        float leaf = 0.0;
        if (footprint < 0.085) {
            float layer = v_world.z * 17.0;
            vec2 shift_uv = vec2(31.0, -17.0);
            vec2 coord = v_world.xy * vec2(18.0, 22.0) + floor(layer)*shift_uv;
            leaf = mix(vnoise(coord), vnoise(coord + shift_uv), smoothstep(0.0, 1.0, fract(layer)));
            leaf = (leaf - 0.5) * (1.0 - smoothstep(0.018, 0.085, footprint));
        }
        float dapple = clump*0.55 + tuft*0.68 + leaf*0.80;
        // Vaciar solo bordes de racimos. La rama y el núcleo siguen siendo sólidos.
        float edge = dot(n, view_dir);
        if (edge*edge < (0.22 - 0.86*dapple) * (1.0 - smoothstep(48.0, 92.0, dist))) {
            discard;
        }
        ndl = clamp(0.16 + dot(n, sun)*0.84 + 0.58*dapple, 0.0, 1.0);
        float shift = (v_seed - 0.5) * 0.28;
        vec3 tint = u_leaf_tint * vec3(1.0 + shift, 1.0 + shift*0.45, 1.0 - shift*0.5);
        albedo = from_srgb(tint) * max(0.15, 1.0 + 1.25*dapple);
    }

    float sh = sample_shadow(v_light_clip);
    vec3 ambient = mix(vec3(0.27, 0.31, 0.34), vec3(0.39, 0.49, 0.66), hemi);
    vec3 sun_col = vec3(1.50, 1.21, 0.78) * ndl * sh;
    float back = v_part >= 0.5 ? pow(max(dot(-sun, view_dir), 0.0), 3.0) * 0.20 : 0.0;
    vec3 col = albedo * (ambient * v_ao + sun_col * (0.45 + 0.55 * v_ao) + back);

    vec3 haze = from_srgb(vec3(218.0, 222.0, 222.0) / 255.0);
    float fog = 1.0 - exp(-length(v_world - u_cam_pos) / 1100.0);
    col = mix(col, haze, fog);
    frag_color = vec4(to_srgb(col), 1.0);
}
"#;

const SHADOW_VERT: &str = r#"
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_part_ao;
layout(location = 3) in vec4 i_pos_h;
layout(location = 4) in vec4 i_shape;

uniform mat4 u_light_vp;
uniform vec2 u_crown_frac;

void main() {
    float cy = cos(i_shape.z);
    float sy = sin(i_shape.z);
    mat2 rot = mat2(cy, sy, -sy, cy);
    float h = i_pos_h.w;
    float crown_r = i_shape.x;
    float trunk_r = max(i_shape.y, 0.08);
    vec3 local = (a_part_ao.x < 0.5)
        ? vec3(a_pos.xy * trunk_r, a_pos.z * h)
        : vec3(a_pos.xy * crown_r, u_crown_frac.x * h + a_pos.z * u_crown_frac.y * h);
    vec3 world = vec3(i_pos_h.xy + rot * local.xy, i_pos_h.z + local.z);
    gl_Position = u_light_vp * vec4(world, 1.0);
}
"#;

const SHADOW_FRAG: &str = r#"
void main() {}
"#;

/// Convierte un búfer RGBA8 (fila 0 arriba, orden de `perspective_flipped`) a `RgbFrame`.
pub fn rgba_to_rgb(rgba: &[u8], width: u32, height: u32) -> RgbFrame {
    let pixels = (width as usize).saturating_mul(height as usize);
    let mut rgb = Vec::with_capacity(pixels * 3);
    for px in rgba.as_chunks::<4>().0.iter().take(pixels) {
        rgb.extend_from_slice(&px[..3]);
    }
    RgbFrame { rgb, width, height }
}

/// Estado puro del doble PBO alternado (un cuadro de latencia, cero parones).
#[derive(Default, Debug)]
struct PboState {
    write_idx: usize,
    filled: [bool; 2],
}

impl PboState {
    /// Devuelve `(slot_a_leer_si_listo, slot_a_escribir)` y avanza el índice.
    fn step(&mut self) -> (Option<usize>, usize) {
        let write = self.write_idx;
        let read = write ^ 1;
        let ready_read = self.filled[read].then_some(read);
        self.filled[write] = true;
        self.write_idx = read;
        (ready_read, write)
    }

    /// Cuando la lectura se apaga, se descartan cuadros pendientes para no entregar
    /// fotogramas viejos si vuelve a activarse más tarde.
    fn reset(&mut self) {
        self.filled = [false, false];
    }
}

// ---------------------------------------------------------------------------
// Estado GL: guardado y restauración completos (anexo A, verificación adversarial #1)
// ---------------------------------------------------------------------------

struct SavedGlState {
    draw_fbo: Option<glow::Framebuffer>,
    read_fbo: Option<glow::Framebuffer>,
    viewport: [i32; 4],
    program: Option<glow::Program>,
    vao: Option<glow::VertexArray>,
    active_tex: u32,
    scissor: bool,
    depth_test: bool,
    cull_face: bool,
    blend: bool,
    srgb: bool,
    front_face: u32,
}

impl SavedGlState {
    unsafe fn save(gl: &glow::Context) -> Self {
        let mut viewport = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
        let fb = |p| NonZeroU32::new(gl.get_parameter_i32(p) as u32).map(glow::NativeFramebuffer);
        let prog = NonZeroU32::new(gl.get_parameter_i32(glow::CURRENT_PROGRAM) as u32)
            .map(glow::NativeProgram);
        let vao = NonZeroU32::new(gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING) as u32)
            .map(glow::NativeVertexArray);
        Self {
            draw_fbo: fb(glow::DRAW_FRAMEBUFFER_BINDING),
            read_fbo: fb(glow::READ_FRAMEBUFFER_BINDING),
            viewport,
            program: prog,
            vao,
            active_tex: gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32,
            scissor: gl.is_enabled(glow::SCISSOR_TEST),
            depth_test: gl.is_enabled(glow::DEPTH_TEST),
            cull_face: gl.is_enabled(glow::CULL_FACE),
            blend: gl.is_enabled(glow::BLEND),
            srgb: gl.is_enabled(glow::FRAMEBUFFER_SRGB),
            front_face: gl.get_parameter_i32(glow::FRONT_FACE) as u32,
        }
    }

    unsafe fn restore(&self, gl: &glow::Context) {
        // Estados que egui_glow NO reinicia (omisión #1 del anexo A).
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        // The index buffer belongs to the current VAO. Clearing it here
        // strips the last shadow or tree mesh of its indices on the next
        // draw. Restoring the previous VAO restores its own indices too.
        gl.disable(glow::SAMPLE_ALPHA_TO_COVERAGE);
        gl.disable(glow::POLYGON_OFFSET_FILL);
        gl.depth_mask(true);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);

        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.draw_fbo);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.read_fbo);
        gl.viewport(
            self.viewport[0],
            self.viewport[1],
            self.viewport[2],
            self.viewport[3],
        );
        gl.use_program(self.program);
        gl.bind_vertex_array(self.vao);
        gl.active_texture(self.active_tex);
        gl.front_face(self.front_face);
        let toggle = |cap: u32, on: bool| {
            if on {
                gl.enable(cap);
            } else {
                gl.disable(cap);
            }
        };
        toggle(glow::SCISSOR_TEST, self.scissor);
        toggle(glow::DEPTH_TEST, self.depth_test);
        toggle(glow::CULL_FACE, self.cull_face);
        toggle(glow::BLEND, self.blend);
        toggle(glow::FRAMEBUFFER_SRGB, self.srgb);
        // Asegura textura activa 0 para egui_glow.
        gl.active_texture(glow::TEXTURE0);
    }
}

// ---------------------------------------------------------------------------
// Recursos GL del motor 3D
// ---------------------------------------------------------------------------

unsafe fn bind_indexed_mesh(gl: &glow::Context, vao: glow::VertexArray, ibo: glow::Buffer) {
    gl.bind_vertex_array(Some(vao));
    // Catch lost bindings before issuing an indexed draw in debug builds.
    debug_assert_eq!(
        gl.get_parameter_i32(glow::ELEMENT_ARRAY_BUFFER_BINDING) as u32,
        ibo.0.get()
    );
}

struct RingGpu {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ibo: glow::Buffer,
    index_count: i32,
    snap_step: f64,
}

struct TreeMeshGpu {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ibo: glow::Buffer,
    index_count: i32,
}

struct OrthoGpu {
    tex: glow::Texture,
    xform: [f32; 4],
    fade: [f32; 2],
}

type OrthoDecodeMsg = Option<(Vec<GpuMosaic>, [f32; 3])>;

pub struct GpuWorld {
    world: &'static World,
    gpu_vendor: String,
    gpu_renderer: String,
    aniso_max: f32,
    msaa_samples: i32,

    // FBO de salida (y MSAA si la GPU lo soporta).
    size: (u32, u32),
    fast_render: bool,
    resolve_fbo: glow::Framebuffer,
    resolve_tex: glow::Texture,
    msaa_fbo: Option<glow::Framebuffer>,
    msaa_color: Option<glow::Renderbuffer>,
    depth_rbo: glow::Renderbuffer,
    registered_id: Option<egui::TextureId>,

    // Shaders.
    sky_prog: glow::Program,
    sky_vao: glow::VertexArray,
    terrain_prog: glow::Program,
    tree_prog: glow::Program,
    shadow_prog: glow::Program,

    // Terreno.
    height_tex: glow::Texture,
    rings: Vec<RingGpu>,

    // Ortofotos (decodificadas en hilo secundario y subidas una por cuadro).
    ortho_rx: Option<Receiver<OrthoDecodeMsg>>,
    pending_mosaics: Vec<(usize, GpuMosaic)>,
    orthos: [Option<OrthoGpu>; 3],
    ortho_ready_mask: i32,
    ortho_mean: [f32; 3],
    scene_ready: bool,

    // Árboles e instanciado.
    instance_vbo: glow::Buffer,
    encina_hi: TreeMeshGpu,
    encina_lo: TreeMeshGpu,
    pino_hi: TreeMeshGpu,
    pino_lo: TreeMeshGpu,
    matorral_hi: TreeMeshGpu,
    matorral_lo: TreeMeshGpu,

    // FBO secundario 960×540 + doble PBO para lectura GPU → CPU bajo demanda.
    readback_fbo: glow::Framebuffer,
    readback_rbo: glow::Renderbuffer,
    pbos: [glow::Buffer; 2],
    pbo_state: PboState,

    // Mapa de sombras estático.
    shadow_fbo: glow::Framebuffer,
    shadow_tex: glow::Texture,
    light_vp: Mat4,
}

impl GpuWorld {
    /// Crea el renderizador si el contexto GL es ≥ 3.3 core o ES ≥ 3.0 y los shaders
    /// compilan; si falla cualquier comprobación, devuelve el motivo y la app usa CPU.
    pub fn new(gl: &Arc<glow::Context>, world: &'static World) -> Result<Self, String> {
        let ver = gl.version();
        let ok_ver = if ver.is_embedded {
            ver.major >= 3
        } else {
            ver.major > 3 || (ver.major == 3 && ver.minor >= 3)
        };
        if !ok_ver {
            return Err(format!(
                "OpenGL {}.{} {} insuficiente (hace falta ≥3.3 o ES 3.0)",
                ver.major,
                ver.minor,
                if ver.is_embedded { "ES" } else { "Core" }
            ));
        }

        // SAFETY: el contexto GL pertenece al frame activo de eframe.
        unsafe {
            let saved = SavedGlState::save(gl);
            let res = Self::init_gl(gl, world, ver.is_embedded);
            saved.restore(gl);
            res
        }
    }

    unsafe fn init_gl(
        gl: &glow::Context,
        world: &'static World,
        is_es: bool,
    ) -> Result<Self, String> {
        let gpu_vendor = gl.get_parameter_string(glow::VENDOR);
        let gpu_renderer = gl.get_parameter_string(glow::RENDERER);
        let aniso_max = if gl
            .supported_extensions()
            .contains("GL_EXT_texture_filter_anisotropic")
        {
            gl.get_parameter_f32(GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT)
                .clamp(1.0, 16.0)
        } else {
            1.0
        };
        let max_samples = gl.get_parameter_i32(glow::MAX_SAMPLES);
        let msaa_samples = if max_samples >= 4 {
            4
        } else if max_samples >= 2 {
            2
        } else {
            0
        };

        let header = if is_es {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 330 core\n"
        };
        let sky_prog = compile_program(gl, header, SKY_VERT, SKY_FRAG)?;
        let terrain_prog = compile_program(gl, header, TERRAIN_VERT, TERRAIN_FRAG)?;
        let tree_prog = compile_program(gl, header, TREE_VERT, TREE_FRAG)?;
        let shadow_prog = compile_program(gl, header, SHADOW_VERT, SHADOW_FRAG)?;

        let sky_vao = gl
            .create_vertex_array()
            .map_err(|e| format!("sky VAO: {e}"))?;

        // FBO inicial (960×540; se redimensiona al panel en el primer render).
        let init_size = (960u32, 540u32);
        let resolve_tex = gl
            .create_texture()
            .map_err(|e| format!("resolve tex: {e}"))?;
        let resolve_fbo = gl
            .create_framebuffer()
            .map_err(|e| format!("resolve FBO: {e}"))?;
        let depth_rbo = gl
            .create_renderbuffer()
            .map_err(|e| format!("depth RBO: {e}"))?;
        let (msaa_fbo, msaa_color) = if msaa_samples >= 2 {
            (
                Some(
                    gl.create_framebuffer()
                        .map_err(|e| format!("MSAA FBO: {e}"))?,
                ),
                Some(
                    gl.create_renderbuffer()
                        .map_err(|e| format!("MSAA color RBO: {e}"))?,
                ),
            )
        } else {
            (None, None)
        };
        configure_fbo(
            gl,
            init_size,
            msaa_samples,
            false,
            resolve_fbo,
            resolve_tex,
            msaa_fbo,
            msaa_color,
            depth_rbo,
        )?;

        // Textura de alturas (R32F, muestreada con texelFetch + bilineal en el vertex shader).
        let height_tex = upload_heightmap(gl, world)?;

        // Tres anillos concéntricos de terreno con solape ligero.
        let rings = vec![
            upload_ring(gl, 160, 240.0, 0.0)?,   // L0: ±240 m, celda 3 m
            upload_ring(gl, 128, 850.0, 215.0)?, // L1: ±850 m, hueco ±215 m
            upload_ring(gl, 96, 3400.0, 780.0)?, // L2: ±3.4 km, hueco ±780 m
        ];

        // Buffer dinámico de instancias compartido por los lotes de árboles.
        let instance_vbo = gl
            .create_buffer()
            .map_err(|e| format!("instance VBO: {e}"))?;
        let encina_hi = upload_tree_mesh(gl, &build_oak_mesh(true), instance_vbo)?;
        let encina_lo = upload_tree_mesh(gl, &build_oak_mesh(false), instance_vbo)?;
        let pino_hi = upload_tree_mesh(gl, &build_pine_mesh(true), instance_vbo)?;
        let pino_lo = upload_tree_mesh(gl, &build_pine_mesh(false), instance_vbo)?;
        let matorral_hi = upload_tree_mesh(gl, &build_shrub_mesh(true), instance_vbo)?;
        let matorral_lo = upload_tree_mesh(gl, &build_shrub_mesh(false), instance_vbo)?;

        // Mapa de sombras estático (2048²) horneado una sola vez.
        let light_vp = sun_light_vp();
        let (shadow_fbo, shadow_tex) = create_shadow_map(gl, is_es)?;

        // FBO secundario 960×540 + doble PBO para lectura GPU → CPU sin parones.
        let (readback_fbo, readback_rbo, pbos) = create_readback_resources(gl)?;

        // Decodificación asíncrona de las 3 ortofotos PNOA (~40 ms fuera del hilo UI).
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("cometa-gpu-ortho".into())
            .spawn(move || {
                let _ = tx.send(demo_ortho::load_gpu_mosaics(HOME));
            });

        let this = Self {
            world,
            gpu_vendor,
            gpu_renderer,
            aniso_max,
            msaa_samples,
            size: init_size,
            fast_render: false,
            resolve_fbo,
            resolve_tex,
            msaa_fbo,
            msaa_color,
            depth_rbo,
            registered_id: None,
            sky_prog,
            sky_vao,
            terrain_prog,
            tree_prog,
            shadow_prog,
            height_tex,
            rings,
            ortho_rx: Some(rx),
            pending_mosaics: Vec::new(),
            orthos: [None, None, None],
            ortho_ready_mask: 0,
            ortho_mean: [0.54, 0.52, 0.41],
            scene_ready: false,
            instance_vbo,
            encina_hi,
            encina_lo,
            pino_hi,
            pino_lo,
            matorral_hi,
            matorral_lo,
            readback_fbo,
            readback_rbo,
            pbos,
            pbo_state: PboState::default(),
            shadow_fbo,
            shadow_tex,
            light_vp,
        };
        this.bake_static_shadows(gl);
        Ok(this)
    }

    pub fn gpu_label(&self) -> String {
        format!("{} ({})", self.gpu_renderer.trim(), self.gpu_vendor.trim())
    }

    pub fn renderer_name(&self) -> String {
        if self.msaa_samples >= 2 {
            format!("glow-msaa{}x", self.msaa_samples)
        } else {
            "glow".into()
        }
    }

    pub fn resolution(&self) -> (u32, u32) {
        self.size
    }

    /// True cuando las ortofotos PNOA están subidas y la escena lista para capturas/banco.
    pub fn scene_ready(&self) -> bool {
        self.scene_ready
    }

    /// Registra la textura resuelta una sola vez (solo cuando `frame.gl()` es `Some`).
    pub fn ensure_texture(
        &mut self,
        frame: &mut eframe::Frame,
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        frame.gl()?;
        let id = *self
            .registered_id
            .get_or_insert_with(|| frame.register_native_glow_texture(self.resolve_tex));
        Some((id, egui::vec2(self.size.0 as f32, self.size.1 as f32)))
    }

    /// Renderiza un fotograma de la escena desde `pose`, lo resuelve a la textura nativa
    /// y, solo si `want_readback` es true, programa una lectura asíncrona por doble PBO
    /// devolviendo el `RgbFrame` 960×540 del cuadro anterior (1 frame de latencia, sin parón).
    pub fn render(
        &mut self,
        gl: &glow::Context,
        pose: &Pose,
        size: (u32, u32),
        fast_render: bool,
        want_readback: bool,
    ) -> Result<Option<RgbFrame>, String> {
        // SAFETY: se ejecuta en el hilo UI con el contexto GL activo y restaura el estado.
        unsafe {
            let saved = SavedGlState::save(gl);
            self.poll_and_upload_ortho(gl);
            if size != self.size || fast_render != self.fast_render {
                if let Err(error) = configure_fbo(
                    gl,
                    size,
                    self.msaa_samples,
                    fast_render,
                    self.resolve_fbo,
                    self.resolve_tex,
                    self.msaa_fbo,
                    self.msaa_color,
                    self.depth_rbo,
                ) {
                    // The old attachments were resized in place. Do not draw
                    // or count a frame from an incomplete framebuffer.
                    saved.restore(gl);
                    return Err(error);
                }
                self.size = size;
                self.fast_render = fast_render;
            }
            self.draw_scene(gl, pose);
            let readback = if want_readback {
                self.step_pbo_readback(gl)
            } else {
                self.pbo_state.reset();
                None
            };
            saved.restore(gl);
            Ok(readback)
        }
    }

    unsafe fn step_pbo_readback(&mut self, gl: &glow::Context) -> Option<RgbFrame> {
        let (sw, sh) = (self.size.0 as i32, self.size.1 as i32);
        let (rw, rh) = (READBACK_SIZE.0 as i32, READBACK_SIZE.1 as i32);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.resolve_fbo));
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.readback_fbo));
        gl.blit_framebuffer(
            0,
            0,
            sw,
            sh,
            0,
            0,
            rw,
            rh,
            glow::COLOR_BUFFER_BIT,
            glow::LINEAR,
        );

        let (read_slot, write_slot) = self.pbo_state.step();
        let mut out = None;
        if let Some(r_idx) = read_slot {
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(self.pbos[r_idx]));
            let ptr = gl.map_buffer_range(
                glow::PIXEL_PACK_BUFFER,
                0,
                READBACK_RGBA_BYTES,
                glow::MAP_READ_BIT,
            );
            if !ptr.is_null() {
                let bytes = std::slice::from_raw_parts(ptr, READBACK_RGBA_BYTES as usize);
                out = Some(rgba_to_rgb(bytes, READBACK_SIZE.0, READBACK_SIZE.1));
                gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
            }
        }

        // Lanza la copia asíncrona del cuadro actual al otro PBO.
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.readback_fbo));
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(self.pbos[write_slot]));
        gl.read_pixels(
            0,
            0,
            rw,
            rh,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::BufferOffset(0),
        );
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        out
    }

    /// Libera todos los recursos GL al cerrar la aplicación.
    pub fn destroy(&mut self, gl: &glow::Context) {
        // SAFETY: contexto GL aún válido durante `on_exit`.
        unsafe {
            gl.delete_program(self.sky_prog);
            gl.delete_program(self.terrain_prog);
            gl.delete_program(self.tree_prog);
            gl.delete_program(self.shadow_prog);
            gl.delete_vertex_array(self.sky_vao);
            gl.delete_framebuffer(self.resolve_fbo);
            // Registering the output transfers texture ownership to eframe.
            if self.registered_id.is_none() {
                gl.delete_texture(self.resolve_tex);
            }
            if let Some(fbo) = self.msaa_fbo.take() {
                gl.delete_framebuffer(fbo);
            }
            if let Some(rbo) = self.msaa_color.take() {
                gl.delete_renderbuffer(rbo);
            }
            gl.delete_renderbuffer(self.depth_rbo);
            gl.delete_texture(self.height_tex);
            for r in self.rings.drain(..) {
                gl.delete_vertex_array(r.vao);
                gl.delete_buffer(r.vbo);
                gl.delete_buffer(r.ibo);
            }
            for o in &mut self.orthos {
                if let Some(og) = o.take() {
                    gl.delete_texture(og.tex);
                }
            }
            gl.delete_buffer(self.instance_vbo);
            for m in [
                &self.encina_hi,
                &self.encina_lo,
                &self.pino_hi,
                &self.pino_lo,
                &self.matorral_hi,
                &self.matorral_lo,
            ] {
                gl.delete_vertex_array(m.vao);
                gl.delete_buffer(m.vbo);
                gl.delete_buffer(m.ibo);
            }
            gl.delete_framebuffer(self.readback_fbo);
            gl.delete_renderbuffer(self.readback_rbo);
            for pbo in self.pbos {
                gl.delete_buffer(pbo);
            }
            gl.delete_framebuffer(self.shadow_fbo);
            gl.delete_texture(self.shadow_tex);
        }
    }

    unsafe fn poll_and_upload_ortho(&mut self, gl: &glow::Context) {
        if self.scene_ready {
            return;
        }
        if let Some(rx) = &self.ortho_rx {
            match rx.try_recv() {
                Ok(Some((mosaics, mean))) => {
                    self.ortho_mean = mean;
                    self.ortho_rx = None;
                    // Subir primero el más grueso (z15) y por último el fino (z19),
                    // uno por cuadro para evitar un parón de subida al arrancar.
                    self.pending_mosaics = mosaics.into_iter().enumerate().collect();
                }
                Ok(None) => {
                    self.ortho_rx = None;
                    self.scene_ready = true;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ortho_rx = None;
                    self.scene_ready = true;
                    return;
                }
            }
        }
        if let Some((idx, mosaic)) = self.pending_mosaics.pop() {
            if idx < 3 {
                if let Ok(og) = upload_ortho_tex(gl, &mosaic, self.aniso_max) {
                    self.orthos[idx] = Some(og);
                    self.ortho_ready_mask |= 1 << idx;
                }
            }
        }
        if self.ortho_rx.is_none() && self.pending_mosaics.is_empty() {
            self.scene_ready = true;
        }
    }

    unsafe fn bake_static_shadows(&self, gl: &glow::Context) {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.shadow_fbo));
        gl.viewport(0, 0, SHADOW_SIZE, SHADOW_SIZE);
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.enable(glow::DEPTH_TEST);
        gl.depth_mask(true);
        gl.depth_func(glow::LESS);
        gl.disable(glow::CULL_FACE);
        gl.clear(glow::DEPTH_BUFFER_BIT);

        gl.use_program(Some(self.shadow_prog));
        set_mat4(gl, self.shadow_prog, "u_light_vp", &self.light_vp);

        let mut encina = Vec::new();
        let mut pino = Vec::new();
        let mut matorral = Vec::new();
        for t in self.world.trees() {
            if t.e.abs() > f64::from(SHADOW_HALF_M) || t.n.abs() > f64::from(SHADOW_HALF_M) {
                continue;
            }
            let inst = TreeInstance::from_tree(t);
            match t.kind {
                Kind::Encina => encina.push(inst),
                Kind::Pino => pino.push(inst),
                Kind::Matorral => matorral.push(inst),
            }
        }
        self.draw_shadow_batch(gl, &self.encina_hi, &encina, [0.62, 0.38]);
        self.draw_shadow_batch(gl, &self.pino_hi, &pino, [0.82, 0.18]);
        self.draw_shadow_batch(gl, &self.matorral_hi, &matorral, [0.50, 0.50]);
    }

    unsafe fn draw_shadow_batch(
        &self,
        gl: &glow::Context,
        mesh: &TreeMeshGpu,
        instances: &[TreeInstance],
        crown_frac: [f32; 2],
    ) {
        if instances.is_empty() {
            return;
        }
        set_vec2(gl, self.shadow_prog, "u_crown_frac", crown_frac);
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(instances), glow::STREAM_DRAW);
        bind_indexed_mesh(gl, mesh.vao, mesh.ibo);
        gl.draw_elements_instanced(
            glow::TRIANGLES,
            mesh.index_count,
            glow::UNSIGNED_INT,
            0,
            instances.len() as i32,
        );
    }

    unsafe fn draw_scene(&self, gl: &glow::Context, pose: &Pose) {
        let target_fbo = self.msaa_fbo.unwrap_or(self.resolve_fbo);
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target_fbo));
        gl.viewport(0, 0, w, h);
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.disable(glow::FRAMEBUFFER_SRGB);
        gl.disable(glow::SAMPLE_ALPHA_TO_COVERAGE);
        gl.disable(glow::POLYGON_OFFSET_FILL);
        gl.depth_mask(true);
        gl.clear_depth(1.0);
        gl.clear(glow::DEPTH_BUFFER_BIT);

        let view_cam = View::new(pose);
        let aspect = self.size.0 as f32 / self.size.1.max(1) as f32;
        let view = Mat4::view_from(&view_cam);
        let proj = Mat4::perspective_flipped(aspect, pose.hfov_tan() as f32, 0.25, 4500.0);
        let vp = proj.mul(view);
        let inv_vp = vp.invert().unwrap_or(Mat4([0.0; 16]));
        let cam_pos = view_cam.pos.map(|c| c as f32);
        let sun = SUN.map(|c| c as f32);

        // 1) Cielo (triángulo a pantalla completa sin depth test).
        gl.disable(glow::DEPTH_TEST);
        gl.depth_mask(false);
        gl.disable(glow::CULL_FACE);
        gl.use_program(Some(self.sky_prog));
        set_mat4(gl, self.sky_prog, "u_inv_vp", &inv_vp);
        set_vec3(gl, self.sky_prog, "u_cam_pos", cam_pos);
        set_vec3(gl, self.sky_prog, "u_sun", sun);
        gl.bind_vertex_array(Some(self.sky_vao));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);

        // 2) Terreno (anillos L0/L1/L2 con ortofoto, relieve, sombras y sombra del dron).
        gl.enable(glow::DEPTH_TEST);
        gl.depth_mask(true);
        gl.depth_func(glow::LESS);
        gl.enable(glow::CULL_FACE);
        gl.cull_face(glow::BACK);
        // Proyección con Y invertida → las caras CCW del mundo salen CW en pantalla.
        gl.front_face(glow::CW);

        let (nx, ny, cell, west, south, _) = self.world.grid();
        gl.use_program(Some(self.terrain_prog));
        set_mat4(gl, self.terrain_prog, "u_vp", &vp);
        set_mat4(gl, self.terrain_prog, "u_light_vp", &self.light_vp);
        set_vec2(
            gl,
            self.terrain_prog,
            "u_grid_origin",
            [west as f32, south as f32],
        );
        set_f32(gl, self.terrain_prog, "u_grid_cell", cell as f32);
        set_ivec2(gl, self.terrain_prog, "u_grid_size", [nx as i32, ny as i32]);
        set_vec3(gl, self.terrain_prog, "u_cam_pos", cam_pos);
        set_vec3(
            gl,
            self.terrain_prog,
            "u_drone_pos",
            [pose.e as f32, pose.n as f32, pose.up as f32],
        );
        set_vec3(gl, self.terrain_prog, "u_sun", sun);
        set_i32(
            gl,
            self.terrain_prog,
            "u_ortho_ready",
            self.ortho_ready_mask,
        );
        set_vec3(gl, self.terrain_prog, "u_ortho_mean", self.ortho_mean);

        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(self.height_tex));
        set_i32(gl, self.terrain_prog, "u_heightmap", 0);

        gl.active_texture(glow::TEXTURE4);
        gl.bind_texture(glow::TEXTURE_2D, Some(self.shadow_tex));
        set_i32(gl, self.terrain_prog, "u_shadow_map", 4);

        let ortho_units = [glow::TEXTURE1, glow::TEXTURE2, glow::TEXTURE3];
        let ortho_names = ["u_ortho0", "u_ortho1", "u_ortho2"];
        let mut xforms = [0.0f32; 12];
        let mut fades = [0.0f32; 6];
        for i in 0..3 {
            gl.active_texture(ortho_units[i]);
            if let Some(og) = &self.orthos[i] {
                gl.bind_texture(glow::TEXTURE_2D, Some(og.tex));
                xforms[i * 4..i * 4 + 4].copy_from_slice(&og.xform);
                fades[i * 2..i * 2 + 2].copy_from_slice(&og.fade);
            } else {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.height_tex));
            }
            set_i32(gl, self.terrain_prog, ortho_names[i], (i + 1) as i32);
        }
        if let Some(loc) = gl
            .get_uniform_location(self.terrain_prog, "u_ortho_xform")
            .or_else(|| gl.get_uniform_location(self.terrain_prog, "u_ortho_xform[0]"))
        {
            gl.uniform_4_f32_slice(Some(&loc), &xforms);
        }
        if let Some(loc) = gl
            .get_uniform_location(self.terrain_prog, "u_ortho_fade")
            .or_else(|| gl.get_uniform_location(self.terrain_prog, "u_ortho_fade[0]"))
        {
            gl.uniform_2_f32_slice(Some(&loc), &fades);
        }

        // Ligerísimo polygon offset en los anillos exteriores para eliminar z-fighting en solapes.
        for (i, ring) in self.rings.iter().enumerate() {
            if i > 0 {
                gl.enable(glow::POLYGON_OFFSET_FILL);
                gl.polygon_offset(1.0 * i as f32, 1.5 * i as f32);
            } else {
                gl.disable(glow::POLYGON_OFFSET_FILL);
            }
            let origin = snap_origin([view_cam.pos[0], view_cam.pos[1]], ring.snap_step);
            set_vec2(gl, self.terrain_prog, "u_ring_origin", origin);
            bind_indexed_mesh(gl, ring.vao, ring.ibo);
            gl.draw_elements(glow::TRIANGLES, ring.index_count, glow::UNSIGNED_INT, 0);
        }
        gl.disable(glow::POLYGON_OFFSET_FILL);

        // 3) Árboles instanciados con LOD y fundido por tramado.
        gl.disable(glow::CULL_FACE);
        gl.use_program(Some(self.tree_prog));
        set_mat4(gl, self.tree_prog, "u_vp", &vp);
        set_mat4(gl, self.tree_prog, "u_light_vp", &self.light_vp);
        set_vec3(gl, self.tree_prog, "u_cam_pos", cam_pos);
        set_vec3(gl, self.tree_prog, "u_sun", sun);
        gl.active_texture(glow::TEXTURE4);
        gl.bind_texture(glow::TEXTURE_2D, Some(self.shadow_tex));
        set_i32(gl, self.tree_prog, "u_shadow_map", 4);

        let buckets = select_lod(self.world.trees(), [view_cam.pos[0], view_cam.pos[1]]);
        let hi_fade = [0.0, 0.0, LOD_SPLIT_START_M as f32, LOD_SPLIT_END_M as f32];
        let lo_fade = [
            LOD_SPLIT_START_M as f32,
            LOD_SPLIT_END_M as f32,
            TREE_FAR_START_M as f32,
            TREE_FAR_END_M as f32,
        ];
        // Encina: verde oliva mediterráneo; Pino: verde oscuro; Matorral: verde-pardo.
        self.draw_tree_batch(
            gl,
            &self.encina_hi,
            &buckets.encina_hi,
            [0.62, 0.38],
            [84.0 / 255.0, 98.0 / 255.0, 48.0 / 255.0],
            hi_fade,
        );
        self.draw_tree_batch(
            gl,
            &self.encina_lo,
            &buckets.encina_lo,
            [0.62, 0.38],
            [84.0 / 255.0, 98.0 / 255.0, 48.0 / 255.0],
            lo_fade,
        );
        self.draw_tree_batch(
            gl,
            &self.pino_hi,
            &buckets.pino_hi,
            [0.82, 0.18],
            [54.0 / 255.0, 81.0 / 255.0, 53.0 / 255.0],
            hi_fade,
        );
        self.draw_tree_batch(
            gl,
            &self.pino_lo,
            &buckets.pino_lo,
            [0.82, 0.18],
            [54.0 / 255.0, 81.0 / 255.0, 53.0 / 255.0],
            lo_fade,
        );
        self.draw_tree_batch(
            gl,
            &self.matorral_hi,
            &buckets.matorral_hi,
            [0.50, 0.50],
            [112.0 / 255.0, 112.0 / 255.0, 60.0 / 255.0],
            hi_fade,
        );
        self.draw_tree_batch(
            gl,
            &self.matorral_lo,
            &buckets.matorral_lo,
            [0.50, 0.50],
            [112.0 / 255.0, 112.0 / 255.0, 60.0 / 255.0],
            lo_fade,
        );

        // 4) Resolver MSAA → textura de salida.
        if let Some(msaa) = self.msaa_fbo {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(msaa));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.resolve_fbo));
            gl.blit_framebuffer(
                0,
                0,
                w,
                h,
                0,
                0,
                w,
                h,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }
    }

    unsafe fn draw_tree_batch(
        &self,
        gl: &glow::Context,
        mesh: &TreeMeshGpu,
        instances: &[TreeInstance],
        crown_frac: [f32; 2],
        leaf_tint: [f32; 3],
        fade_range: [f32; 4],
    ) {
        if instances.is_empty() {
            return;
        }
        set_vec2(gl, self.tree_prog, "u_crown_frac", crown_frac);
        set_vec3(gl, self.tree_prog, "u_leaf_tint", leaf_tint);
        set_vec4(gl, self.tree_prog, "u_fade_range", fade_range);
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(instances), glow::STREAM_DRAW);
        bind_indexed_mesh(gl, mesh.vao, mesh.ibo);
        gl.draw_elements_instanced(
            glow::TRIANGLES,
            mesh.index_count,
            glow::UNSIGNED_INT,
            0,
            instances.len() as i32,
        );
    }
}

// ---------------------------------------------------------------------------
// Helpers GL internos
// ---------------------------------------------------------------------------

unsafe fn compile_program(
    gl: &glow::Context,
    header: &str,
    vert_body: &str,
    frag_body: &str,
) -> Result<glow::Program, String> {
    let prog = gl
        .create_program()
        .map_err(|e| format!("create_program: {e}"))?;
    let vs = compile_shader(gl, glow::VERTEX_SHADER, &format!("{header}{vert_body}"))?;
    let fs = match compile_shader(
        gl,
        glow::FRAGMENT_SHADER,
        &format!("{header}{SURFACE_NOISE}{frag_body}"),
    ) {
        Ok(s) => s,
        Err(e) => {
            gl.delete_shader(vs);
            gl.delete_program(prog);
            return Err(e);
        }
    };
    gl.attach_shader(prog, vs);
    gl.attach_shader(prog, fs);
    gl.link_program(prog);
    gl.detach_shader(prog, vs);
    gl.detach_shader(prog, fs);
    gl.delete_shader(vs);
    gl.delete_shader(fs);
    if !gl.get_program_link_status(prog) {
        let log = gl.get_program_info_log(prog);
        gl.delete_program(prog);
        return Err(format!("link shader: {log}"));
    }
    Ok(prog)
}

unsafe fn compile_shader(gl: &glow::Context, ty: u32, src: &str) -> Result<glow::Shader, String> {
    let sh = gl
        .create_shader(ty)
        .map_err(|e| format!("create_shader: {e}"))?;
    gl.shader_source(sh, src);
    gl.compile_shader(sh);
    if !gl.get_shader_compile_status(sh) {
        let log = gl.get_shader_info_log(sh);
        gl.delete_shader(sh);
        return Err(format!("compile shader: {log}"));
    }
    Ok(sh)
}

#[allow(clippy::too_many_arguments)]
unsafe fn configure_fbo(
    gl: &glow::Context,
    size: (u32, u32),
    msaa_samples: i32,
    fast_render: bool,
    resolve_fbo: glow::Framebuffer,
    resolve_tex: glow::Texture,
    msaa_fbo: Option<glow::Framebuffer>,
    msaa_color: Option<glow::Renderbuffer>,
    depth_rbo: glow::Renderbuffer,
) -> Result<(), String> {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let filter = if fast_render {
        glow::NEAREST
    } else {
        glow::LINEAR
    } as i32;

    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(resolve_tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        w,
        h,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );

    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(resolve_fbo));
    gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::TEXTURE_2D,
        Some(resolve_tex),
        0,
    );

    if let (Some(mfbo), Some(mcol)) = (msaa_fbo, msaa_color) {
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        if status != glow::FRAMEBUFFER_COMPLETE {
            return Err(format!("resolve FBO incompleto: 0x{status:x}"));
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(mfbo));
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(mcol));
        gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, msaa_samples, glow::RGBA8, w, h);
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::RENDERBUFFER,
            Some(mcol),
        );
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_rbo));
        gl.renderbuffer_storage_multisample(
            glow::RENDERBUFFER,
            msaa_samples,
            glow::DEPTH_COMPONENT24,
            w,
            h,
        );
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::DEPTH_ATTACHMENT,
            glow::RENDERBUFFER,
            Some(depth_rbo),
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        if status != glow::FRAMEBUFFER_COMPLETE {
            return Err(format!("MSAA FBO incompleto: 0x{status:x}"));
        }
    } else {
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_rbo));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, w, h);
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::DEPTH_ATTACHMENT,
            glow::RENDERBUFFER,
            Some(depth_rbo),
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        if status != glow::FRAMEBUFFER_COMPLETE {
            return Err(format!("FBO incompleto: 0x{status:x}"));
        }
    }
    Ok(())
}

unsafe fn upload_heightmap(gl: &glow::Context, world: &World) -> Result<glow::Texture, String> {
    let (nx, ny, _, _, _, heights) = world.grid();
    let tex = gl
        .create_texture()
        .map_err(|e| format!("heightmap tex: {e}"))?;
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    let (w, h, data): (i32, i32, &[f32]) = if nx >= 2 && ny >= 2 && heights.len() == nx * ny {
        (nx as i32, ny as i32, heights)
    } else {
        (2, 2, &[0.0, 0.0, 0.0, 0.0])
    };
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::R32F as i32,
        w,
        h,
        0,
        glow::RED,
        glow::FLOAT,
        glow::PixelUnpackData::Slice(Some(as_bytes(data))),
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::NEAREST as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::NEAREST as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );
    Ok(tex)
}

unsafe fn upload_ring(
    gl: &glow::Context,
    cells: u32,
    half_m: f32,
    hole_m: f32,
) -> Result<RingGpu, String> {
    let (verts, indices) = build_ring_mesh(cells, half_m, hole_m);
    let vao = gl
        .create_vertex_array()
        .map_err(|e| format!("ring VAO: {e}"))?;
    let vbo = gl.create_buffer().map_err(|e| format!("ring VBO: {e}"))?;
    let ibo = gl.create_buffer().map_err(|e| format!("ring IBO: {e}"))?;
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(&verts), glow::STATIC_DRAW);
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
    gl.buffer_data_u8_slice(
        glow::ELEMENT_ARRAY_BUFFER,
        as_bytes(&indices),
        glow::STATIC_DRAW,
    );
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
    gl.bind_vertex_array(None);
    Ok(RingGpu {
        vao,
        vbo,
        ibo,
        index_count: indices.len() as i32,
        snap_step: (2.0 * f64::from(half_m)) / f64::from(cells),
    })
}

unsafe fn upload_tree_mesh(
    gl: &glow::Context,
    mesh: &TreeMesh,
    instance_vbo: glow::Buffer,
) -> Result<TreeMeshGpu, String> {
    let vao = gl
        .create_vertex_array()
        .map_err(|e| format!("tree VAO: {e}"))?;
    let vbo = gl.create_buffer().map_err(|e| format!("tree VBO: {e}"))?;
    let ibo = gl.create_buffer().map_err(|e| format!("tree IBO: {e}"))?;
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(&mesh.verts), glow::STATIC_DRAW);
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
    gl.buffer_data_u8_slice(
        glow::ELEMENT_ARRAY_BUFFER,
        as_bytes(&mesh.indices),
        glow::STATIC_DRAW,
    );
    let stride = std::mem::size_of::<TreeVertex>() as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, stride, 24);

    // Atributos por instancia (locations 3 y 4, divisor = 1).
    let istride = std::mem::size_of::<TreeInstance>() as i32;
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(instance_vbo));
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 4, glow::FLOAT, false, istride, 0);
    gl.vertex_attrib_divisor(3, 1);
    gl.enable_vertex_attrib_array(4);
    gl.vertex_attrib_pointer_f32(4, 4, glow::FLOAT, false, istride, 16);
    gl.vertex_attrib_divisor(4, 1);

    gl.bind_vertex_array(None);
    Ok(TreeMeshGpu {
        vao,
        vbo,
        ibo,
        index_count: mesh.indices.len() as i32,
    })
}

unsafe fn upload_ortho_tex(
    gl: &glow::Context,
    mosaic: &GpuMosaic,
    aniso_max: f32,
) -> Result<OrthoGpu, String> {
    let tex = gl.create_texture().map_err(|e| format!("ortho tex: {e}"))?;
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGB8 as i32,
        mosaic.width as i32,
        mosaic.height as i32,
        0,
        glow::RGB,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(&mosaic.rgb)),
    );
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
    gl.generate_mipmap(glow::TEXTURE_2D);
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR_MIPMAP_LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );
    if aniso_max > 1.0 {
        gl.tex_parameter_f32(glow::TEXTURE_2D, GL_TEXTURE_MAX_ANISOTROPY_EXT, aniso_max);
    }
    let w = f64::from(mosaic.width);
    let h = f64::from(mosaic.height);
    Ok(OrthoGpu {
        tex,
        xform: [
            (mosaic.home_px[0] / w) as f32,
            (mosaic.home_px[1] / h) as f32,
            (mosaic.px_per_m / w) as f32,
            (mosaic.px_per_m / h) as f32,
        ],
        fade: [(48.0 / w) as f32, (48.0 / h) as f32],
    })
}

unsafe fn create_readback_resources(
    gl: &glow::Context,
) -> Result<(glow::Framebuffer, glow::Renderbuffer, [glow::Buffer; 2]), String> {
    let fbo = gl
        .create_framebuffer()
        .map_err(|e| format!("readback FBO: {e}"))?;
    let rbo = gl
        .create_renderbuffer()
        .map_err(|e| format!("readback RBO: {e}"))?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rbo));
    gl.renderbuffer_storage(
        glow::RENDERBUFFER,
        glow::RGBA8,
        READBACK_SIZE.0 as i32,
        READBACK_SIZE.1 as i32,
    );
    gl.framebuffer_renderbuffer(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::RENDERBUFFER,
        Some(rbo),
    );
    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
    if status != glow::FRAMEBUFFER_COMPLETE {
        return Err(format!("readback FBO incompleto: 0x{status:x}"));
    }
    let pbo0 = gl.create_buffer().map_err(|e| format!("PBO 0: {e}"))?;
    let pbo1 = gl.create_buffer().map_err(|e| format!("PBO 1: {e}"))?;
    for pbo in [pbo0, pbo1] {
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(pbo));
        gl.buffer_data_size(
            glow::PIXEL_PACK_BUFFER,
            READBACK_RGBA_BYTES,
            glow::STREAM_READ,
        );
    }
    gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
    Ok((fbo, rbo, [pbo0, pbo1]))
}

unsafe fn create_shadow_map(
    gl: &glow::Context,
    is_es: bool,
) -> Result<(glow::Framebuffer, glow::Texture), String> {
    let fbo = gl
        .create_framebuffer()
        .map_err(|e| format!("shadow FBO: {e}"))?;
    let tex = gl
        .create_texture()
        .map_err(|e| format!("shadow tex: {e}"))?;
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::DEPTH_COMPONENT24 as i32,
        SHADOW_SIZE,
        SHADOW_SIZE,
        0,
        glow::DEPTH_COMPONENT,
        glow::UNSIGNED_INT,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::NEAREST as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::NEAREST as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );

    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::DEPTH_ATTACHMENT,
        glow::TEXTURE_2D,
        Some(tex),
        0,
    );
    if is_es {
        gl.draw_buffers(&[glow::NONE]);
    } else {
        gl.draw_buffer(glow::NONE);
    }
    gl.read_buffer(glow::NONE);
    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
    if status != glow::FRAMEBUFFER_COMPLETE {
        return Err(format!("shadow FBO incompleto: 0x{status:x}"));
    }
    Ok((fbo, tex))
}

unsafe fn set_mat4(gl: &glow::Context, prog: glow::Program, name: &str, m: &Mat4) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_matrix_4_f32_slice(Some(&loc), false, &m.0);
    }
}

unsafe fn set_vec2(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 2]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_2_f32(Some(&loc), v[0], v[1]);
    }
}

unsafe fn set_ivec2(gl: &glow::Context, prog: glow::Program, name: &str, v: [i32; 2]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_2_i32(Some(&loc), v[0], v[1]);
    }
}

unsafe fn set_vec3(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 3]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_3_f32(Some(&loc), v[0], v[1], v[2]);
    }
}

unsafe fn set_vec4(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 4]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_4_f32(Some(&loc), v[0], v[1], v[2], v[3]);
    }
}

unsafe fn set_f32(gl: &glow::Context, prog: glow::Program, name: &str, v: f32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_1_f32(Some(&loc), v);
    }
}

unsafe fn set_i32(gl: &glow::Context, prog: glow::Program, name: &str, v: i32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_1_i32(Some(&loc), v);
    }
}

fn as_bytes<T>(slice: &[T]) -> &[u8] {
    // SAFETY: los tipos pasados son `#[repr(C)]` o primitivos f32/u32 sin relleno no inicializado.
    unsafe { std::slice::from_raw_parts(slice.as_ptr().cast::<u8>(), std::mem::size_of_val(slice)) }
}

// ---------------------------------------------------------------------------
// Pruebas unitarias puras (sin contexto GL)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_and_benchmark_prefer_gpu_unless_cpu_is_explicit() {
        for renderer in [None, Some(""), Some(" gpu "), Some("Auto")] {
            assert!(prefer_gpu(renderer));
        }
        assert!(!prefer_gpu(Some(" Cpu ")));
    }

    #[test]
    fn flipped_projection_places_sky_at_top_and_inverts_cleanly() {
        let pose = Pose {
            e: 0.0,
            n: 0.0,
            up: 3.0,
            yaw: 0.0, // mirando al norte (+Y)
            gimbal: 0.0,
            ..Pose::default()
        };
        let v = View::new(&pose);
        let vp = Mat4::perspective_flipped(
            16.0 / 9.0,
            cometa_core::demo_sim::HFOV_TAN as f32,
            0.25,
            4500.0,
        )
        .mul(Mat4::view_from(&v));
        // Un punto 20 m al norte y 6 m más arriba que la cámara.
        let p = [
            v.pos[0] as f32,
            v.pos[1] as f32 + 20.0,
            v.pos[2] as f32 + 6.0,
            1.0,
        ];
        let clip = vp.mul_vec4(p);
        assert!(clip[3] > 0.0, "delante de la cámara");
        let ndc = [clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3]];
        assert!(ndc[0].abs() < 1e-4, "centrado en X: {}", ndc[0]);
        assert!(
            ndc[1] < -0.1,
            "por encima del horizonte va a ndc.y < 0 (fila 0 del FBO = arriba en egui): {}",
            ndc[1]
        );
        assert!(
            (-1.0..=1.0).contains(&ndc[2]),
            "profundidad en NDC: {}",
            ndc[2]
        );

        // Un punto a la derecha (+X = este) va a ndc.x > 0.
        let right = [
            v.pos[0] as f32 + 10.0,
            v.pos[1] as f32 + 20.0,
            v.pos[2] as f32,
            1.0,
        ];
        let c_r = vp.mul_vec4(right);
        assert!(c_r[0] / c_r[3] > 0.4, "este a la derecha");

        // La inversa devuelve el punto original.
        let inv = vp.invert().expect("matriz invertible");
        let back = inv.mul_vec4(clip);
        for k in 0..3 {
            assert!((back[k] / back[3] - p[k]).abs() < 1e-3, "eje {k}");
        }
    }

    #[test]
    fn terrain_rings_omit_inner_hole_and_snap_to_grid() {
        let (v0, i0) = build_ring_mesh(16, 160.0, 0.0);
        assert_eq!(v0.len(), 17 * 17);
        assert_eq!(i0.len(), 16 * 16 * 6);
        let (_, i1) = build_ring_mesh(16, 160.0, 80.0);
        assert!(i1.len() < i0.len() && !i1.is_empty());
        // Con paso 10 m, dos posiciones dentro de la misma celda encajan igual.
        assert_eq!(snap_origin([12.1, -18.4], 10.0), [10.0, -20.0]);
        assert_eq!(snap_origin([14.9, -15.1], 10.0), [10.0, -20.0]);
    }

    #[test]
    fn tree_meshes_are_valid_and_lod_reduces_triangles() {
        // Presupuesto de la encina original: 9 lóbulos, 2 tramos y 3 ramas.
        let original_triangles = 9 * 8 * 12 * 2 + 2 * 10 * 2 + 3 * 6 * 2;
        assert!(build_oak_mesh(true).indices.len() <= original_triangles * 3);
        for (hi, lo) in [
            (build_oak_mesh(true), build_oak_mesh(false)),
            (build_pine_mesh(true), build_pine_mesh(false)),
            (build_shrub_mesh(true), build_shrub_mesh(false)),
        ] {
            assert!(!hi.verts.is_empty() && !hi.indices.is_empty());
            assert!(hi.indices.len() % 3 == 0 && lo.indices.len() % 3 == 0);
            assert!(
                lo.indices.len() < hi.indices.len(),
                "LOD bajo ({}) debe tener menos triángulos que alto ({})",
                lo.indices.len(),
                hi.indices.len()
            );
            for &idx in &hi.indices {
                assert!((idx as usize) < hi.verts.len());
            }
            for v in &hi.verts {
                assert!(v.pos.iter().all(|c| c.is_finite()));
                assert!(v.normal.iter().all(|c| c.is_finite()));
            }
        }
    }

    #[test]
    fn lod_selection_overlaps_transition_band_and_culls_far_trees() {
        let mk = |e: f64, kind: Kind, hero: u8| Tree {
            e,
            n: 0.0,
            base: 0.0,
            height: 7.0,
            crown_r: 3.5,
            kind,
            hero,
            seed: 42,
        };
        let trees = [
            mk(20.0, Kind::Encina, 0),   // solo alto
            mk(90.0, Kind::Encina, 0),   // banda de solape [85, 95]: ambos
            mk(160.0, Kind::Encina, 0),  // solo bajo
            mk(15.0, Kind::Encina, 1),   // protagonista cerca: solo alto
            mk(350.0, Kind::Pino, 0),    // descartado (>265 m)
            mk(15.0, Kind::Matorral, 0), // matorral alto
        ];
        let b = select_lod(&trees, [0.0, 0.0]);
        assert_eq!(b.encina_hi.len(), 3, "20 m, 90 m y protagonista a 15 m");
        assert_eq!(b.encina_lo.len(), 2, "90 m y 160 m");
        assert!(b.pino_hi.is_empty() && b.pino_lo.is_empty());
        assert_eq!(b.matorral_hi.len(), 1);
    }

    #[test]
    fn target_resolution_respects_ppp_scale_and_1080p_cap() {
        // Legion Go: 1920×1200 físicos (1280×800 a 1.5 ppp) al 75 % → 1440×900.
        assert_eq!(target_resolution([1280.0, 800.0], 1.5, 0.75), (1440, 900));
        // Retina 2× a 100 % → acotado a 1920×1080 manteniendo relación.
        let (w, h) = target_resolution([1600.0, 900.0], 2.0, 1.0);
        assert_eq!((w, h), (1920, 1080));
        // Ventana diminuta → suelo 320×180 par.
        assert_eq!(target_resolution([100.0, 50.0], 1.0, 0.5), (320, 180));
    }

    #[test]
    fn bench_report_computes_percentiles_stalls_and_valid_json() {
        let samples = [4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 12.0, 55.0, 62.5];
        let r = BenchReport::from_samples(
            "AMD Radeon 780M".into(),
            "glow-msaa4x".into(),
            [1440, 900],
            Some(&samples),
            &[100.; 10],
            1.,
            0.,
        );
        assert_eq!(r.frames, 10);
        assert_eq!(r.observed_fps, 10.);
        assert_eq!(r.frame_interval_p95_ms, 100.);
        assert_eq!(r.sample_kind, "gpu_render");
        assert_eq!(r.stalls_over_50ms, 2);
        assert!((r.max_ms - 62.5).abs() < 1e-6);
        assert!(r.p95_ms >= 55.0);
        let parsed: serde_json::Value = serde_json::from_str(&r.to_json()).unwrap();
        for key in [
            "gpu",
            "renderer",
            "resolution",
            "frames",
            "p50_ms",
            "p95_ms",
            "max_ms",
            "stalls_over_50ms",
        ] {
            assert!(parsed.get(key).is_some(), "falta clave {key}");
        }
    }

    #[test]
    fn pbo_ring_alternates_slots_and_resets_when_idle() {
        let mut pbo = PboState::default();
        assert_eq!(pbo.step(), (None, 0));
        assert_eq!(pbo.step(), (Some(0), 1));
        assert_eq!(pbo.step(), (Some(1), 0));
        pbo.reset();
        assert_eq!(pbo.step(), (None, 1));
        assert_eq!(pbo.step(), (Some(1), 0));
    }

    #[test]
    fn rgba_to_rgb_strips_alpha_in_row_order() {
        let rgba = [
            10, 20, 30, 255, 40, 50, 60, 128, 70, 80, 90, 0, 1, 2, 3, 255,
        ];
        let frame = rgba_to_rgb(&rgba, 2, 2);
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(frame.rgb, [10, 20, 30, 40, 50, 60, 70, 80, 90, 1, 2, 3]);
    }
}
