//! An articulated hiker in the simulator's local east/north/up coordinates.
//! The camera, terrain, light and clock are shared with the virtual scene.

use cometa_core::{
    demo_guide::{Guide, Task},
    demo_sim::{Pose, View},
    demo_world::{World, SUN},
};
use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Ui, Vec2};

type Point = [f64; 3];

struct Camera {
    view: View,
    center: Pos2,
    focal: f64,
}

impl Camera {
    fn project(&self, q: Point) -> (Pos2, f32) {
        let v: Point = std::array::from_fn(|i| q[i] - self.view.pos[i]);
        let dot = |a: Point| v[0] * a[0] + v[1] * a[1] + v[2] * a[2];
        let scale = (self.focal / dot(self.view.f).max(0.25)) as f32;
        let offset = Vec2::new(dot(self.view.r) as f32, -dot(self.view.u) as f32);
        (self.center + scale * offset, scale)
    }
}

// One short sight line through the height map and the nearby solid trees.
// Approximate foliage with the same ellipsoid as the simulator's collision test.
fn visible(world: &World, camera: Point, chest: Point) -> bool {
    let v: Point = std::array::from_fn(|i| chest[i] - camera[i]);
    let len = v[0].hypot(v[1]);
    let at = |t: f64| -> Point { std::array::from_fn(|i| camera[i] + v[i] * t) };
    for i in 1..12 {
        let [e, n, z] = at(i as f64 / 12.);
        if z <= world.ground_h(e, n) {
            return false;
        }
    }
    let [e, n, _] = at(0.5);
    for tree in world.trees_near(e, n, len * 0.5) {
        let t =
            ((tree.e - camera[0]) * v[0] + (tree.n - camera[1]) * v[1]) / (len * len).max(0.001);
        let [x, y, z] = at(t.clamp(0., 1.));
        let r = (x - tree.e).hypot(y - tree.n);
        let (center, height) = tree.crown();
        let dz = z - tree.base - center;
        if (r < tree.trunk_r() && dz <= 0.)
            || (r / tree.crown_r).powi(2) + (dz / height).powi(2) < 1.
        {
            return false;
        }
    }
    true
}

// Local garment cross-sections, from the ground up. All parts go in a
// single small mesh. Drop back faces so a far sleeve cannot shade its front.
fn garment(mesh: &mut Mesh, project: &impl Fn(Point) -> Pos2, rgb: [u8; 3], rings: &[[f64; 5]]) {
    const SIDES: u32 = 8;
    for (row, &[x, y, z, w, d]) in rings.iter().enumerate() {
        let start = mesh.vertices.len() as u32;
        for i in 0..SIDES {
            let (s, c) = (std::f64::consts::TAU * f64::from(i) / f64::from(SIDES)).sin_cos();
            let p = project([x + c * w, y + s * d, z]);
            let light = if row + 1 == rings.len() {
                1.18
            } else {
                0.67 + 0.35 * (c * SUN[0] + s * SUN[1]).max(0.) + 0.055 * row as f64
            };
            let [r, g, b] = rgb.map(|channel| (f64::from(channel) * light) as u8);
            mesh.colored_vertex(p, crate::theme::rgba([r, g, b, 255]));
        }
        if row == 0 {
            continue;
        }
        for i in 0..SIDES {
            let a = start + i;
            let b = start + (i + 1) % SIDES;
            for [i, j, k] in [[a - SIDES, b - SIDES, b], [a - SIDES, b, a]] {
                let [a, b, c] = [i, j, k].map(|index| mesh.vertices[index as usize].pos);
                let ab = b - a;
                let ac = c - a;
                if ab.x * ac.y < ab.y * ac.x {
                    mesh.add_triangle(i, j, k);
                }
            }
        }
    }
}

pub(super) fn draw(ui: &Ui, video: Rect, pose: &Pose, guide: &Guide) {
    if guide.end().is_some() || !ui.is_rect_visible(video) {
        return;
    }
    let world = World::bundled();
    let [e, n] = match guide.task() {
        Task::Follow => guide.target(),
        Task::Watch => match guide.visitor_at(guide.elapsed()) {
            Some(v) => v,
            None => return,
        },
        Task::Search => return,
    };
    let ground = world.ground_h(e, n);
    let cam = Camera {
        view: View::new(pose),
        center: video.center(),
        focal: f64::from(video.width()) / (2. * pose.hfov_tan()),
    };
    let chest = [e, n, ground + 1.2];
    let depth: f64 = (0..3)
        .map(|i| (chest[i] - cam.view.pos[i]) * cam.view.f[i])
        .sum();
    let (screen, scale) = cam.project(chest);
    if depth < 2.
        || !video.expand(scale * 1.5).contains(screen)
        || !visible(world, cam.view.pos, chest)
    {
        return;
    }
    let painter = ui.painter_at(video);
    let samples = guide.samples();
    let prev = match samples {
        [.., previous, _] => guide.visitor_at(previous.t).unwrap_or(previous.target),
        _ => [pose.e, pose.n],
    };
    let (s, c) = (e - prev[0]).atan2(n - prev[1]).sin_cos();
    let point = |[x, y, z]: Point| [e + x * c + y * s, n - x * s + y * c, ground + z];
    let project = |v| cam.project(point(v)).0;
    let shadow = |v| {
        let [x, y, z] = point(v);
        let h = (z - world.ground_h(x, y)).max(0.) / SUN[2];
        let (x, y) = (x - SUN[0] * h, y - SUN[1] * h);
        cam.project([x, y, world.ground_h(x, y)]).0
    };

    let mut mesh = Mesh::default();
    mesh.vertices.reserve(640);
    mesh.indices.reserve(1800);
    let mut part = |color, rows: &[[f64; 5]]| garment(&mut mesh, &project, color, rows);
    let phase = samples.last().map_or(0., |s| s.t) / 1.12;
    let sway = 0.032 * (std::f64::consts::TAU * phase).sin();
    let hip = 0.91 - 0.026 * (std::f64::consts::TAU * 2. * phase).cos();
    let jacket = [242, 128, 27];
    let pack = [37, 62, 65];
    let shade = Color32::from_black_alpha(65);
    painter.line_segment(
        [shadow([0., 0., hip]), shadow([0., 0.07, hip + 0.75])],
        Stroke::new(scale * 0.31, shade),
    );

    // The planted foot stays almost fixed in the world at the walker's 1.2 m/s.
    // The returning foot clears the ground. Each knee bends between two bones.
    for side in [-1., 1.] {
        let t = (phase + if side > 0. { 0.5 } else { 0. }).fract();
        let swing = std::f64::consts::PI * ((t - 0.57) / 0.43).max(0.);
        let y = if t < 0.57 {
            0.383 - 1.344 * t
        } else {
            -0.383 * swing.cos()
        };
        let x = side * 0.105;
        let [east, north, _] = point([x, y, 0.]);
        let foot = world.ground_h(east, north) - ground + swing.sin() * 0.13;
        let dz = hip - foot - 0.08;
        let length = dz.hypot(y).max(0.01);
        let bend = (0.46_f64.powi(2) - 0.25 * length * length).max(0.).sqrt() / length;
        let knee = [x, 0.5 * y + bend * dz, hip - 0.5 * dz + bend * y];
        let ankle = [x, y, foot + 0.08];
        painter.add(Shape::line(
            vec![shadow(ankle), shadow(knee), shadow([x, 0., hip])],
            Stroke::new(scale * 0.105, shade),
        ));
        part(
            [74, 47, 30],
            &[
                [x, y + 0.055, foot, 0.066, 0.139],
                [x, y + 0.055, foot + 0.055, 0.072, 0.14],
                [x, y, foot + 0.14, 0.061, 0.071],
            ],
        );
        part(
            [40, 47, 55],
            &[
                [x, y, foot + 0.106, 0.063, 0.075],
                [x, knee[1], knee[2], 0.081, 0.086],
                [x + sway, 0., hip, 0.098, 0.116],
            ],
        );
        let a = side * 0.22 + sway;
        let elbow = -y * 0.49;
        let shoulder = 0.053 - y * 0.085;
        let wrist = [
            a + 0.04 * side,
            -y * 0.85 + 0.08,
            hip - 0.064 + 0.34 * y * y,
        ];
        part(
            [187, 125, 86],
            &[
                [wrist[0], wrist[1] + 0.025, wrist[2] - 0.09, 0.046, 0.05],
                [wrist[0], wrist[1], wrist[2] + 0.026, 0.047, 0.055],
            ],
        );
        part(
            jacket,
            &[
                [wrist[0], wrist[1], wrist[2], 0.057, 0.065],
                [a + 0.045 * side, elbow, hip + 0.19, 0.07, 0.08],
                [a, shoulder, hip + 0.49, 0.087, 0.092],
                [a, shoulder, hip + 0.56, 0., 0.],
            ],
        );
    }
    // Jacket, raised collar, hair, cap and a two-tone hiking pack.
    part(
        jacket,
        &[
            [sway, 0., hip - 0.04, 0.204, 0.148],
            [sway, 0.012, hip + 0.12, 0.18, 0.14],
            [sway, 0.054, hip + 0.455, 0.234, 0.163],
            [sway, 0.07, hip + 0.557, 0.185, 0.133],
            [sway, 0.07, hip + 0.588, 0., 0.],
        ],
    );
    part(
        [69, 44, 31],
        &[
            [sway, 0.078, hip + 0.545, 0.078, 0.065],
            [sway, 0.092, hip + 0.65, 0.106, 0.109],
            [sway, 0.095, hip + 0.764, 0.099, 0.098],
        ],
    );
    part(
        [255, 177, 49],
        &[
            [sway, 0.083, hip + 0.707, 0.118, 0.117],
            [sway, 0.083, hip + 0.761, 0.113, 0.115],
            [sway, 0.09, hip + 0.820, 0.074, 0.072],
            [sway, 0.09, hip + 0.844, 0., 0.],
        ],
    );
    part(
        [201, 88, 23],
        &[
            [sway, 0.08, hip + 0.706, 0.121, 0.123],
            [sway, 0.08, hip + 0.738, 0.122, 0.122],
        ],
    );
    part(
        [226, 102, 17],
        &[
            [sway, 0., hip + 0.51, 0.14, 0.142],
            [sway, 0., hip + 0.592, 0.147, 0.133],
            [sway, 0.032, hip + 0.611, 0.105, 0.09],
        ],
    );
    for sign in [-1., 1.] {
        part(
            pack,
            &[
                [sway + sign * 0.126, -0.083, hip + 0.373, 0.028, 0.039],
                [sway + sign * 0.163, -0.054, hip + 0.502, 0.027, 0.041],
                [sway + sign * 0.15, 0.02, hip + 0.565, 0.023, 0.04],
            ],
        );
    }
    part(
        pack,
        &[
            [sway, -0.149, hip + 0.035, 0.134, 0.096],
            [sway, -0.141, hip + 0.189, 0.163, 0.113],
            [sway, -0.099, hip + 0.482, 0.152, 0.119],
            [sway, -0.090, hip + 0.545, 0.108, 0.092],
            [sway, -0.09, hip + 0.562, 0., 0.],
        ],
    );
    part(
        [64, 97, 96],
        &[
            [sway, -0.244, hip + 0.086, 0.119, 0.024],
            [sway, -0.232, hip + 0.281, 0.124, 0.047],
            [sway, -0.225, hip + 0.314, 0., 0.],
        ],
    );
    part(
        [216, 197, 135],
        &[
            [sway, -0.208, hip + 0.365, 0.097, 0.027],
            [sway, -0.204, hip + 0.39, 0.097, 0.027],
        ],
    );
    painter.add(Shape::mesh(mesh));
}

#[test]
fn hiker_uses_the_scene_camera_during_follow_and_the_scripted_crossing() {
    use cometa_core::{demo::demo_snapshot, demo_guide::End, demo_sim::Sim};

    let mut sim = Sim::with_world(&demo_snapshot(), World::bundled());
    sim.hover_at_home();
    let ctx = egui::Context::default();
    let video = Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 540.));
    let painted = |guide: &Guide, pose: &Pose| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(video),
                ..Default::default()
            },
            |ui| draw(ui, video, pose, guide),
        );
        out.textures_delta.clear();
        out.shapes.iter().any(|s| matches!(&s.shape, Shape::Mesh(m)
            if m.is_valid() && m.calc_bounds().height() > 60. && video.contains_rect(m.calc_bounds())))
    };
    let pose = sim.pose();
    let mut guide = Guide::new(Task::Follow, &sim);
    assert!(painted(&guide, &pose));
    let mut behind = pose;
    behind.yaw += 180.;
    assert!(!painted(&guide, &behind));
    guide.finish(End::Lost);
    assert!(!painted(&guide, &pose));
    assert!(!painted(&Guide::new(Task::Search, &sim), &pose));
    let mut watch = Guide::new(Task::Watch, &sim);
    for _ in 0..280 {
        let input = watch.step(&sim, 0.025);
        sim.step(
            0.025,
            &input,
            &cometa_core::demo_sim::SimConfig {
                gain: 0.6,
                batt_land_soc: 20,
                geofence_alt_m: 60.,
                geofence_dist_m: 60.,
                geofence_land: false,
            },
        );
        watch.after_step(&sim);
    }
    assert!(watch.visitor_inside(watch.elapsed()));
    assert!(painted(&watch, &sim.pose()));
    watch.finish(End::Manual);
    assert!(!painted(&watch, &sim.pose()));
}
