//! Georeferenced PNOA imagery from the simulator. The second mosaic
//! decodes on demand only when the viewport extends past the fine sheet.
use super::*;

const ORTHO: &[u8] = include_bytes!("../../../core/assets/demo-ortho-z19.jpg");
// Tiles in the bundled mosaic. See scripts/build-demo-ortho.py.
const M_PER_TILE: f64 = WORLD / (1 << 19) as f64;
const NW: Point = [
    256_840. * M_PER_TILE - WORLD / 2.,
    WORLD / 2. - 197_289. * M_PER_TILE,
];
const SPAN: f64 = 9. * M_PER_TILE;
const SURROUND: &[u8] = include_bytes!("../../../core/assets/demo-ortho-z17.jpg");
const WIDE_TILE: f64 = M_PER_TILE * 4.;
const WIDE_NW: Point = [
    64_208. * WIDE_TILE - WORLD / 2.,
    WORLD / 2. - 49_320. * WIDE_TILE,
];

pub(crate) fn covers([x, y]: Point) -> bool {
    (NW[0]..=NW[0] + SPAN).contains(&x) && (NW[1] - SPAN..=NW[1]).contains(&y)
}

/// The aerial photo that covers a box of the simulator's surroundings: its
/// name, its north-west corner and its side, in projected metres.
pub(crate) fn photo([x, y]: Point, wide: f64, high: f64) -> Option<(&'static str, Point, f64)> {
    let holds = |nw: Point, side: f64| {
        x - wide / 2. >= nw[0]
            && x + wide / 2. <= nw[0] + side
            && y + high / 2. <= nw[1]
            && y - high / 2. >= nw[1] - side
    };
    if holds(NW, SPAN) {
        return Some(("demo-ortho-z19.jpg", NW, SPAN));
    }
    let side = 7. * WIDE_TILE;
    holds(WIDE_NW, side).then_some(("demo-ortho-z17.jpg", WIDE_NW, side))
}

/// Both photos with their north-west corner and their side, the finest first.
pub(crate) const PHOTOS: [(&str, Point, f64, &[u8]); 2] = [
    ("demo-ortho-z19.jpg", NW, SPAN, ORTHO),
    ("demo-ortho-z17.jpg", WIDE_NW, 7. * WIDE_TILE, SURROUND),
];

/// The same photos for the page, under `world/`.
pub(crate) fn lend(name: &str) -> Option<crate::bridge::Loan> {
    let jpeg = match name {
        "demo-ortho-z19.jpg" => ORTHO,
        "demo-ortho-z17.jpg" => SURROUND,
        _ => return None,
    };
    Some(crate::bridge::Loan::Bytes("image/jpeg", jpeg.into()))
}

#[derive(Default)]
pub(crate) struct Ortho {
    detail: Mosaic,
    wide: Mosaic,
}

#[derive(Default)]
struct Mosaic {
    texture: Option<TextureHandle>,
    decoded: Option<JoinHandle<Option<egui::ColorImage>>>,
    failed: bool,
}

impl Ortho {
    pub(crate) fn loading(&self) -> bool {
        [&self.detail, &self.wide]
            .into_iter()
            .any(|sheet| sheet.decoded.as_ref().is_some_and(|job| !job.is_finished()))
    }

    pub(crate) fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        center: Point,
        span: f64,
    ) -> bool {
        if span > SPAN * 6. || !covers(center) {
            return false;
        }
        let bounds = |nw, size| {
            let at = merc_to_screen(nw, rect, center, span);
            Rect::from_min_size(at, Vec2::splat(rect.width() * (size / span) as f32))
        };
        let detail = bounds(NW, SPAN);
        let wide = !detail.contains_rect(rect)
            && self.wide.paint(
                painter,
                bounds(WIDE_NW, 7. * WIDE_TILE),
                SURROUND,
                "pnoa-wide",
            );
        self.detail.paint(painter, detail, ORTHO, "pnoa-encinar") || wide
    }
}

impl Mosaic {
    fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        jpeg: &'static [u8],
        name: &'static str,
    ) -> bool {
        if self.failed {
            return false;
        }
        let ctx = painter.ctx();
        if self.decoded.as_ref().is_some_and(JoinHandle::is_finished) {
            let frame = self
                .decoded
                .take()
                .and_then(|job| job.join().ok())
                .flatten();
            let Some(frame) = frame else {
                self.failed = true;
                return false;
            };
            self.texture = Some(ctx.load_texture(
                name,
                frame,
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            ));
        }
        let Some(texture) = self.texture.as_ref() else {
            if self.decoded.is_none() {
                // The source is only 2304 px. Unnecessary resampling here
                // delayed the first HUD frame on the handheld.
                let max = preview_limit(ctx);
                self.decoded = std::thread::Builder::new()
                    .name("cometa-map-ortho".into())
                    .spawn(move || {
                        let img =
                            image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
                                .ok()?
                                .into_rgb8();
                        Some(map_preview(img, max))
                    })
                    .ok();
                self.failed = self.decoded.is_none();
            }
            ctx.request_repaint_after(Duration::from_millis(32));
            return false;
        };
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE,
        );
        true
    }
}

// The bundled scene uses a smoothed MDT05, ±600 m around the simulated
// origin. It is suitable for the example only. Never feed these interpolated
// values back into navigation, clearance checks, or plan exports.
const M_PER_DEG: f64 = 111_320.;
pub(crate) const CREDIT: &str = "PNOA · MDT05 · IGN/CNIG · CC BY 4.0 scne.es";
use cometa_core::{demo::HOME, demo_world::World};

pub(crate) fn elevation([lat, lon]: Point) -> Option<f64> {
    let east = (lon - HOME[1]) * M_PER_DEG * HOME[0].to_radians().cos();
    let north = (lat - HOME[0]) * M_PER_DEG;
    if east.abs() > 600. || north.abs() > 600. {
        return None;
    }
    let scene = World::bundled();
    let (nx, ny, cell, x, y, _) = scene.grid();
    if nx < 2
        || ny < 2
        || !(x..=x + cell * (nx - 1) as f64).contains(&east)
        || !(y..=y + cell * (ny - 1) as f64).contains(&north)
    {
        return None;
    }
    Some(scene.home_h + scene.ground_h(east, north))
}

fn project_local(e: f64, n: f64) -> Point {
    atlas::project([
        HOME[0] + n / M_PER_DEG,
        HOME[1] + e / (M_PER_DEG * HOME[0].to_radians().cos()),
    ])
}

pub(super) fn inventory(painter: &egui::Painter, rect: Rect, center: Point, span: f64) -> usize {
    let factor = rect.width() / (HOME[0].to_radians().cos() * span) as f32;
    let mut count = 0;
    for tree in World::bundled().trees() {
        if tree.kind == cometa_core::demo_world::Kind::Matorral {
            continue;
        }
        let pt = merc_to_screen(project_local(tree.e, tree.n), rect, center, span);
        if rect.contains(pt) {
            let r = (tree.crown_r as f32 * factor).clamp(2., 40.);
            painter.circle(pt, r, crate::theme::CANOPY_FILL, Stroke::new(1.0, GRN));
            count += 1;
        }
    }
    count
}

type Segment = [Pos2; 2];

#[derive(Default)]
pub(super) struct Terrain {
    tex: Option<TextureHandle>,
    lines: Vec<Segment>,
    job: Option<JoinHandle<(egui::ColorImage, Vec<Segment>)>>,
    failed: bool,
}

// Interpolate the crossings of the 2 m contours on each native MDT05
// cell edge. Save normalized coordinates, so zooming or dragging a split
// never magnifies pixels or requires another run over the height grid.
fn contours(world: &World) -> Vec<Segment> {
    let (nx, ny, _, _, _, heights) = world.grid();
    let mut lines = Vec::new();
    if nx < 2 || ny < 2 {
        return lines;
    }
    let dx = 1. / (nx - 1) as f32;
    let dy = 1. / (ny - 1) as f32;
    for y in 0..ny - 1 {
        for x in 0..nx - 1 {
            let origin = y * nx + x;
            let h = [origin, origin + 1, origin + nx + 1, origin + nx]
                .map(|i| (f64::from(heights[i]) + world.home_h) / 2.);
            let low = h.iter().copied().fold(f64::INFINITY, f64::min).floor() as i32;
            let high = h.iter().copied().fold(f64::NEG_INFINITY, f64::max).floor() as i32;
            if low == high {
                continue;
            }
            let col = x as f32 * dx;
            let row = 1. - y as f32 * dy;
            let vertices = [
                Pos2::new(col, row),
                Pos2::new(col + dx, row),
                Pos2::new(col + dx, row - dy),
                Pos2::new(col, row - dy),
            ];
            for level in low + 1..=high {
                let v = f64::from(level);
                let mut hits = [Pos2::ZERO; 4];
                let mut count = 0;
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    if (h[i] < v) != (h[j] < v) {
                        let ratio = ((v - h[i]) / (h[j] - h[i])) as f32;
                        hits[count] = vertices[i].lerp(vertices[j], ratio);
                        count += 1;
                    }
                }
                // A saddle can give two disconnected lines. Resolve the
                // ambiguity using the interpolated centre of the cell.
                if count == 4 && (h[0] < v) != (h.iter().sum::<f64>() < 4. * v) {
                    hits.rotate_left(1);
                }
                for ab in hits[..count].as_chunks::<2>().0 {
                    if ab[0] != ab[1] {
                        lines.push(*ab);
                    }
                }
            }
        }
    }
    lines
}

fn raster() -> (egui::ColorImage, Vec<Segment>) {
    let world = World::bundled();
    // Increasing y runs south, as in the actual orthophoto. The slope
    // texture uses two samples per native DEM cell, independent of zoom.
    let side = 480;
    let mut rgb = Vec::with_capacity(side * side * 3);
    for j in 0..side {
        let n = 600. - (j as f64 + 0.5) * 1200. / side as f64;
        for i in 0..side {
            let e = (i as f64 + 0.5) * 1200. / side as f64 - 600.;
            let d = world.normal(e, n);
            let light = (d[1] - d[0]) * 58.;
            rgb.extend([34., 54., 45.].map(|c| (c + light).clamp(8., 190.) as u8));
        }
    }
    (
        egui::ColorImage::from_rgb([side, side], &rgb),
        contours(world),
    )
}

impl Terrain {
    pub(super) fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        center: Point,
        span: f64,
        opacity: f32,
    ) {
        if self.failed || elevation(atlas::unproject(center)).is_none() {
            return;
        }
        let ctx = painter.ctx();
        if self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            let frame = self.job.take().and_then(|job| job.join().ok());
            let Some((frame, lines)) = frame else {
                self.failed = true;
                return;
            };
            self.lines = lines;
            self.tex = Some(ctx.load_texture("mdt05-encinar", frame, egui::TextureOptions::LINEAR));
        }
        let Some(tex) = self.tex.as_ref() else {
            if self.job.is_none() {
                self.job = std::thread::Builder::new()
                    .name("cometa-map-contours".into())
                    .spawn(raster)
                    .ok();
                self.failed = self.job.is_none();
            }
            ctx.request_repaint_after(Duration::from_millis(32));
            return;
        };
        let corner = |e, n| merc_to_screen(project_local(e, n), rect, center, span);
        let bounds = Rect::from_two_pos(corner(-600., 600.), corner(600., -600.));
        painter.image(
            tex.id(),
            bounds,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::from_white_alpha((opacity * 255.) as u8),
        );
        let unit = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));
        let transform = egui::emath::RectTransform::from_to(unit, bounds);
        let visible = transform
            .inverse()
            .transform_rect(painter.clip_rect().expand(1.));
        let stroke = Stroke::new(1.1, Color32::from_white_alpha((opacity * 102.) as u8));
        painter.extend(
            self.lines
                .iter()
                .filter(|[a, b]| visible.intersects(Rect::from_two_pos(*a, *b)))
                .map(|[a, b]| egui::Shape::line_segment([transform * *a, transform * *b], stroke)),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contour_endpoints_are_on_the_actual_two_metre_levels() {
        let world = World::bundled();
        let lines = contours(world);
        assert!(lines.len() > 100);
        for [a, b] in lines {
            let level = |uv: Pos2| {
                let e = f64::from(uv.x) * 1200. - 600.;
                let n = 600. - f64::from(uv.y) * 1200.;
                world.home_h + world.ground_h(e, n)
            };
            let h = level(a);
            assert!((h - (h / 2.).round() * 2.).abs() < 0.001);
            assert!((h - level(b)).abs() < 0.001);
        }
    }

    #[test]
    fn native_sheet_covers_the_example_inside_its_nine_by_nine_tiles() {
        assert_eq!(
            image::ImageReader::with_format(std::io::Cursor::new(ORTHO), image::ImageFormat::Jpeg)
                .into_dimensions()
                .unwrap(),
            (9 * 256, 9 * 256)
        );
        assert_eq!(
            image::ImageReader::with_format(
                std::io::Cursor::new(SURROUND),
                image::ImageFormat::Jpeg
            )
            .into_dimensions()
            .unwrap(),
            (7 * 256, 7 * 256)
        );
        assert_eq!(
            elevation(HOME),
            Some(World::bundled().home_h + World::bundled().ground_h(0., 0.))
        );
        assert_eq!(elevation([HOME[0] + 0.01, HOME[1]]), None);
        assert!(covers(atlas::project(cometa_core::demo::HOME)));
        assert!(!covers(atlas::project([41., -4.])));
        for row in include_str!("../../../../docs/examples/oaks.csv")
            .lines()
            .skip(1)
        {
            let mut cols = row.split(',').skip(1);
            let xy = std::array::from_fn(|_| cols.next().unwrap().parse().unwrap());
            assert!(covers(atlas::project(xy)));
        }
    }
}
