//! What the page needs to draw El Encinar, built once from the same terrain and
//! trees the simulator collides with, and lent to it as one binary file.

use std::sync::OnceLock;

use cometa_core::demo::HOME;
use cometa_core::demo_ortho;
use cometa_core::demo_world::{Kind, Tree, World, SUN};
use serde_json::{json, Value};

use crate::bridge::Loan;

/// Genera una rejilla plana en `[-half_m, half_m]^2` con `cells × cells` celdas,
/// omitiendo las celdas cuyo centro cae dentro de `[-hole_m, hole_m]^2`.
fn build_ring_mesh(cells: u32, half_m: f32, hole_m: f32) -> (Vec<[f32; 2]>, Vec<u32>) {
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

#[derive(Clone, Copy, Debug)]
struct TreeVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    /// `[part, ao]`: part=0 tronco/ramas, part=1 copa; ao ∈ [0.35, 1.0].
    part_ao: [f32; 2],
}

struct TreeMesh {
    verts: Vec<TreeVertex>,
    indices: Vec<u32>,
}

/// Instancia por árbol (32 bytes, divisor=1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct TreeInstance {
    /// `[e, n, base_z, height]`
    pos_h: [f32; 4],
    /// `[crown_r, trunk_r, yaw_rad, seed_unit]`
    shape: [f32; 4],
}

impl TreeInstance {
    fn from_tree(t: &Tree) -> Self {
        let seed_unit = (t.seed as f64 / f64::from(u32::MAX)) as f32;
        let yaw_rad = seed_unit * std::f32::consts::TAU;
        Self {
            pos_h: [t.e as f32, t.n as f32, t.base as f32, t.height as f32],
            shape: [t.crown_r as f32, t.trunk_r() as f32, yaw_rad, seed_unit],
        }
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

/// Sprigs on each lobe of a near tree.
const LEAVES: u32 = 34;

/// Loose sprigs around a lobe, so a crown does not end in the outline of a ball.
/// Quads start at a multiple of four: the shader reads the corner from the index.
fn push_leaves(mesh: &mut TreeMesh, center: [f32; 3], radii: [f32; 3], count: u32, seed: f32) {
    while !mesh.verts.len().is_multiple_of(4) {
        mesh.verts.push(TreeVertex {
            pos: center,
            normal: [0.0, 0.0, 1.0],
            part_ao: [1.0, 1.0],
        });
    }
    let hash = |n: f32| ((n * 12.9898 + seed * 78.233).sin() * 43_758.547).rem_euclid(1.0);
    for i in 0..count {
        let k = i as f32;
        // Spread over the sphere, a little inside and outside the surface.
        let z = 1.0 - 2.0 * (k + 0.5) / count as f32;
        let turn = k * 2.399_963 + seed;
        let ring = (1.0 - z * z).sqrt();
        let dir = [ring * turn.cos(), ring * turn.sin(), z];
        let out = 0.90 + 0.34 * hash(k);
        let p: [f32; 3] = std::array::from_fn(|a| center[a] + dir[a] * radii[a] * out);
        let side = norm3(cross3(dir, [hash(k + 0.3) - 0.5, hash(k + 0.6) - 0.5, 1.0]));
        let up = cross3(side, dir);
        let size = 0.085 + 0.055 * hash(k + 0.9);
        let normal = norm3([
            p[0] * 0.6 + dir[0] * 0.4,
            p[1] * 0.6 + dir[1] * 0.4,
            p[2] * 0.6 + dir[2] * 0.4 + 0.25,
        ]);
        let ao = (0.66 + 0.34 * (p[2] * 0.5 + 0.5)).clamp(0.5, 1.0);
        let base = mesh.verts.len() as u32;
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            mesh.verts.push(TreeVertex {
                pos: std::array::from_fn(|j| p[j] + (side[j] * a + up[j] * b) * size),
                normal,
                part_ao: [2.0, ao],
            });
        }
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
}

/// Encina mediterránea: tronco con raíz ensanchada, 3 horquillas visibles bajo la copa
/// y lóbulos irregulares con huecos que dejan ver detrás al girar.
fn build_oak_mesh(high: bool) -> TreeMesh {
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
        if high {
            push_leaves(&mut m, c, r, LEAVES, s);
        }
    }
    m
}

/// Pino mediterráneo: tronco recto alto y copa aparasolada en pisos.
fn build_pine_mesh(high: bool) -> TreeMesh {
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
        if high {
            push_leaves(&mut m, c, r, LEAVES, s);
        }
    }
    m
}

/// Matorral bajo irregular (sin tronco visto).
fn build_shrub_mesh(high: bool) -> TreeMesh {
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
        if high {
            push_leaves(&mut m, c, r, LEAVES, s);
        }
    }
    m
}

// ---------------------------------------------------------------------------
// The file: a JSON header, then the arrays it points into.
// ---------------------------------------------------------------------------

/// Side of the blur at the edge of each photo mosaic, in photo pixels.
const FADE_PX: f32 = 48.0;

#[derive(Default)]
struct Arrays(Vec<u8>);

impl Arrays {
    fn add(&mut self, len: usize, bytes: impl Iterator<Item = [u8; 4]>) -> Value {
        let at = self.0.len();
        self.0.extend(bytes.flatten());
        json!({"at": at, "len": len})
    }
    fn floats(&mut self, values: impl ExactSizeIterator<Item = f32>) -> Value {
        self.add(values.len(), values.map(f32::to_le_bytes))
    }
    fn ints(&mut self, values: &[u32]) -> Value {
        self.add(values.len(), values.iter().map(|v| v.to_le_bytes()))
    }
}

fn pack(world: &World, ortho: &[Value], mean: [f32; 3]) -> Vec<u8> {
    let mut data = Arrays::default();
    let (nx, ny, cell, west, south, heights) = world.grid();
    let heights = data.floats(heights.iter().copied());
    // Three rings of ground, finer near the drone: ±240 m, ±850 m and ±3.4 km.
    let rings: Vec<_> = [(160, 240.0, 0.0), (128, 850.0, 215.0), (96, 3400.0, 780.0)]
        .into_iter()
        .map(|(cells, half, hole): (u32, f32, f32)| {
            let (verts, indices) = build_ring_mesh(cells, half, hole);
            let verts: Vec<f32> = verts.into_iter().flatten().collect();
            json!({
                "step": 2.0 * half / cells as f32,
                "verts": data.floats(verts.into_iter()),
                "indices": data.ints(&indices),
            })
        })
        .collect();
    let kinds = [
        (Kind::Encina, build_oak_mesh as fn(bool) -> TreeMesh),
        (Kind::Pino, build_pine_mesh),
        (Kind::Matorral, build_shrub_mesh),
    ];
    let trees: Vec<_> = kinds
        .into_iter()
        .map(|(kind, mesh)| {
            let meshes: Vec<_> = [true, false]
                .into_iter()
                .map(|high| {
                    let mesh = mesh(high);
                    let verts: Vec<f32> = mesh
                        .verts
                        .iter()
                        .flat_map(|v| v.pos.into_iter().chain(v.normal).chain(v.part_ao))
                        .collect();
                    json!({
                        "verts": data.floats(verts.into_iter()),
                        "indices": data.ints(&mesh.indices),
                    })
                })
                .collect();
            let stand: Vec<f32> = world
                .trees()
                .iter()
                .filter(|t| t.kind == kind)
                .flat_map(|t| {
                    let tree = TreeInstance::from_tree(t);
                    tree.pos_h.into_iter().chain(tree.shape)
                })
                .collect();
            let unit = Tree {
                e: 0.0,
                n: 0.0,
                base: 0.0,
                height: 1.0,
                crown_r: 1.0,
                kind,
                hero: 0,
                seed: 0,
            };
            let (at, half) = unit.crown();
            json!({"crown": [at, half], "meshes": meshes, "stand": data.floats(stand.into_iter())})
        })
        .collect();
    let mut head = json!({
        "grid": {"nx": nx, "ny": ny, "cell": cell, "west": west, "south": south, "heights": heights},
        "rings": rings,
        "trees": trees,
        "ortho": ortho,
        "mean": mean,
        "sun": SUN,
    })
    .to_string()
    .into_bytes();
    // The arrays must start on a multiple of four for the page to view them.
    head.resize(head.len().next_multiple_of(4), b' ');
    let mut out = (head.len() as u32).to_le_bytes().to_vec();
    out.extend(head);
    out.extend(data.0);
    out
}

/// Where each photo sits, in its own texture coordinates, and the colour of the
/// ground beyond them.
fn photos() -> (Vec<Value>, [f32; 3]) {
    let Some(mosaics) = demo_ortho::gpu_mosaics(HOME) else {
        return (Vec::new(), [0.54, 0.52, 0.41]);
    };
    let ortho = mosaics
        .iter()
        .map(|m| {
            let (w, h, k) = (m.width as f32, m.height as f32, m.px_per_m);
            json!({
                "xform": [m.home_px[0] as f32 / w, m.home_px[1] as f32 / h, k as f32 / w, k as f32 / h],
                "fade": [FADE_PX / w, FADE_PX / h],
            })
        })
        .collect();
    (ortho, demo_ortho::GPU_MEAN)
}

/// `scene/<version>/…` of the page. Built on the server's thread when first asked.
pub(super) fn lend(rest: &str, _query: &str) -> Option<Loan> {
    static SCENE: OnceLock<Vec<u8>> = OnceLock::new();
    let file = rest
        .strip_prefix(env!("CARGO_PKG_VERSION"))?
        .strip_prefix('/')?;
    if file == "scene.bin" {
        let scene = SCENE.get_or_init(|| {
            let (ortho, mean) = photos();
            pack(World::bundled(), &ortho, mean)
        });
        return Some(Loan::Bytes(
            "application/octet-stream",
            scene.as_slice().into(),
        ));
    }
    let level: usize = file
        .strip_prefix("ortho")?
        .strip_suffix(".jpg")?
        .parse()
        .ok()?;
    let photo = demo_ortho::gpu_jpegs().get(level).copied()?;
    Some(Loan::Bytes("image/jpeg", photo.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_rings_omit_inner_hole() {
        let (v0, i0) = build_ring_mesh(16, 160.0, 0.0);
        assert_eq!(v0.len(), 17 * 17);
        assert_eq!(i0.len(), 16 * 16 * 6);
        let (_, i1) = build_ring_mesh(16, 160.0, 80.0);
        assert!(i1.len() < i0.len() && !i1.is_empty());
    }

    #[test]
    fn tree_meshes_are_valid_and_lod_reduces_triangles() {
        // A few hundred near trees at most: this keeps the scene at 60 frames.
        assert!(build_oak_mesh(true).indices.len() / 3 <= 3000);
        for (hi, lo) in [
            (build_oak_mesh(true), build_oak_mesh(false)),
            (build_pine_mesh(true), build_pine_mesh(false)),
            (build_shrub_mesh(true), build_shrub_mesh(false)),
        ] {
            assert!(!hi.verts.is_empty() && !hi.indices.is_empty());
            assert!(hi.indices.len() % 3 == 0 && lo.indices.len() % 3 == 0);
            assert!(lo.indices.len() < hi.indices.len());
            for &idx in &hi.indices {
                assert!((idx as usize) < hi.verts.len());
            }
            for v in &hi.verts {
                assert!(v.pos.iter().chain(&v.normal).all(|c| c.is_finite()));
            }
            // The corner of a sprig comes from the index of its vertex.
            let first = hi.verts.iter().position(|v| v.part_ao[0] == 2.0).unwrap();
            assert_eq!(first % 4, 0);
        }
    }

    #[test]
    fn the_lent_scene_holds_together_and_only_answers_its_own_names() {
        let url = |file: &str| format!("{}/{file}", env!("CARGO_PKG_VERSION"));
        let Some(Loan::Bytes(_, file)) = lend(&url("scene.bin"), "") else {
            panic!("no scene");
        };
        let length = u32::from_le_bytes(file[..4].try_into().unwrap()) as usize;
        let head: Value = serde_json::from_slice(&file[4..4 + length]).unwrap();
        let data = file.len() - 4 - length;
        fn arrays(value: &Value, out: &mut Vec<(usize, usize)>) {
            if let (Some(at), Some(len)) = (value["at"].as_u64(), value["len"].as_u64()) {
                out.push((at as usize, len as usize));
            }
            match value {
                Value::Array(items) => items.iter().for_each(|v| arrays(v, out)),
                Value::Object(fields) => fields.values().for_each(|v| arrays(v, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        arrays(&head, &mut found);
        assert_eq!(found.len(), 1 + 3 * 2 + 3 * 5);
        assert!(found
            .iter()
            .all(|(at, len)| at % 4 == 0 && at + len * 4 <= data));
        assert_eq!(head["ortho"].as_array().unwrap().len(), 3);
        let stands: usize = (0..3)
            .map(|i| head["trees"][i]["stand"]["len"].as_u64().unwrap() as usize / 8)
            .sum();
        assert_eq!(stands, World::bundled().trees().len());
        for level in 0..3 {
            assert!(lend(&url(&format!("ortho{level}.jpg")), "").is_some());
        }
        for bad in ["ortho3.jpg", "../scene.bin", "scene.bin/x", ""] {
            assert!(lend(&url(bad), "").is_none(), "{bad}");
        }
        assert!(lend("0/scene.bin", "").is_none());
    }
}
