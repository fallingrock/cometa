//! Self-contained A4 report with a vector track and locally cached imagery.
//! Built-in PDF fonts keep field reports readable without a browser or OS service.
use crate::mission::{display, Mission};
use cometa_core::{
    atlas::{self, cartography, packs, Point},
    cred,
    file_set::{self, check_path},
};
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
// The colours of the app, on paper.
const INK: &str = "0.043 0.039 0.031";
const WHITE: &str = "1 1 1";
const MUTED: &str = "0.36 0.35 0.32";
const LINE: &str = "0.86 0.85 0.83";
const FLARE: &str = "1 0.353 0.165";
const AMBER: &str = "1 0.706 0.361";
const LEFT: f64 = 40.;
const WIDTH: f64 = 515.;

fn stream(attributes: &str, bytes: &[u8]) -> Vec<u8> {
    let mut blob = format!("<< {attributes} /Length {} >>\nstream\n", bytes.len()).into_bytes();
    blob.extend_from_slice(bytes);
    blob.extend_from_slice(b"\nendstream");
    blob
}
#[derive(Default)]
struct Page {
    body: String,
    images: Vec<Vec<u8>>,
}
impl Page {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: &str) {
        let _ = writeln!(self.body, "{color} rg {x:.2} {y:.2} {w:.2} {h:.2} re f");
    }
    /// Points from the lower left corner; sizes from 11 up are bold.
    fn text(&mut self, x: f64, y: f64, size: u8, color: &str, text: &str) {
        let safe: String = text
            .chars()
            .map(|ch| match ch {
                '(' | ')' | '\\' => format!("\\{ch}"),
                ' '..='~' => ch.to_string(),
                '\u{a0}'..='\u{ff}' => format!("\\{:03o}", ch as u32),
                // WinAnsi keeps these outside Latin-1.
                '‘' => "\\221".into(),
                '’' => "\\222".into(),
                '“' => "\\223".into(),
                '”' => "\\224".into(),
                '–' => "\\226".into(),
                '—' => "\\227".into(),
                _ => "-".to_string(),
            })
            .collect();
        let font = if size >= 11 { "F2" } else { "F1" };
        let _ = writeln!(
            self.body,
            "BT /{font} {size} Tf {color} rg {x:.1} {y:.1} Td ({safe}) Tj ET"
        );
    }
    fn dot(&mut self, x: f64, y: f64, r: f64, color: &str) {
        let k = r * 0.5523;
        let _ = writeln!(self.body, "{color} rg {:.2} {y:.2} m", x + r);
        for [(ax, ay), (bx, by), (cx, cy)] in [
            [(r, k), (k, r), (0., r)],
            [(-k, r), (-r, k), (-r, 0.)],
            [(-r, -k), (-k, -r), (0., -r)],
            [(k, -r), (r, -k), (r, 0.)],
        ] {
            let _ = writeln!(
                self.body,
                "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                x + ax,
                y + ay,
                x + bx,
                y + by,
                x + cx,
                y + cy
            );
        }
        self.body.push_str("f\n");
    }
    /// The kite of the logo with flat faces. `y` is its top edge.
    fn kite(&mut self, x: f64, y: f64, size: f64) {
        let k = size / 116.;
        let _ = writeln!(self.body, "q {k:.4} 0 0 {:.4} {x:.1} {y:.1} cm", -k);
        self.body.push_str(concat!(
            "0.02 0.58 0.88 rg 56.84 82.36 m 52.2 98.02 15.08 83.52 0 115.42 c ",
            "20.3 95.12 48.14 110.2 56.84 82.36 c f\n",
            "0.34 0.36 0.38 rg 87.58 31.32 m 115.42 46.4 l 55.68 84.68 l f\n",
            "0.62 0.63 0.65 rg 60.9 15.08 m 87.58 31.32 l 55.68 84.68 l f\n",
            "0.76 0.77 0.78 rg 106.72 0 m 115.42 46.4 l 87.58 31.32 l f\n",
            "0.86 0.86 0.87 rg 60.9 15.08 m 106.72 0 l 87.58 31.32 l f\nQ\n",
        ));
    }
    fn image(&mut self, img: &image::RgbImage, x: f64, y: f64, w: f64, h: f64) {
        let mut bytes = Vec::new();
        if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 86)
            .encode_image(img)
            .is_err()
        {
            return;
        }
        self.images.push(stream(&format!("/Type /XObject /Subtype /Image /ColorSpace /DeviceRGB /Width {} /Height {} /BitsPerComponent 8 /Filter /DCTDecode",img.width(),img.height()),&bytes));
        let _ = writeln!(
            self.body,
            "q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /I{} Do Q",
            self.images.len()
        );
    }
    fn finish(self) -> Vec<u8> {
        let images: String = (1..=self.images.len())
            .map(|i| format!("/I{i} {} 0 R ", 6 + i))
            .collect();
        let mut objects=vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_vec(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R /F2 5 0 R >> /XObject << {images} >> >> /Contents 6 0 R >>").into_bytes(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
            stream("",self.body.as_bytes()),
        ];
        objects.extend(self.images);
        let mut doc = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = vec![];
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(doc.len());
            doc.extend(format!("{} 0 obj\n", i + 1).bytes());
            doc.extend(obj);
            doc.extend(b"\nendobj\n");
        }
        let xref = doc.len();
        doc.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
        for pos in offsets {
            doc.extend(format!("{pos:010} 00000 n \n").bytes());
        }
        doc.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        doc
    }
}

pub fn bounds(m: &Mission) -> Option<(Point, Point)> {
    let mut it = m.points().map(atlas::project);
    let mut min = it.next()?;
    let mut max = min;
    for p in it {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    Some((min, max))
}

fn draw_map(pdf: &mut Page, m: &Mission, cache: &Path, tr: &dyn Fn(&str) -> String) {
    let (x, y, w, h) = (LEFT, 414., WIDTH, 300.);
    // The plate of the app: two corners cut on the diagonal.
    let _ = writeln!(
        pdf.body,
        "q {} {} m {} {} l {} {} l {} {} l {x} {y} l {x} {} l W n",
        x + 16.,
        y + h,
        x + w,
        y + h,
        x + w,
        y + 16.,
        x + w - 16.,
        y,
        y + h - 16.
    );
    pdf.rect(x, y, w, h, INK);
    let Some((lo, hi)) = bounds(m) else {
        pdf.text(x + 24., y + h / 2., 15, WHITE, &tr("Sin posición GPS"));
        pdf.body.push_str("Q\n");
        return;
    };
    let mid = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
    let scale = ((w - 74.) / (hi[0] - lo[0]).max(160.)).min((h - 58.) / (hi[1] - lo[1]).max(100.));
    let project = |[a, b]: Point| {
        (
            x + w / 2. + (a - mid[0]) * scale,
            y + h / 2. + (b - mid[1]) * scale,
        )
    };
    let mut sheets = atlas::list(cache);
    // Sharpest cached sheet first: resolution beats raw span.
    sheets.sort_by(|a, b| a.resolution_m_per_px().total_cmp(&b.resolution_m_per_px()));
    let mut credit = tr("Solo trazado · WGS84");
    let mut painted = false;
    for sheet in sheets {
        if !sheet.inside(lo) || !sheet.inside(hi) {
            continue;
        }
        if let Ok(img) = sheet.cached(cache) {
            let (cx, cy) = project(sheet.center);
            let side = sheet.span * scale;
            pdf.image(&img, cx - side / 2., cy - side / 2., side, side);
            credit = sheet.layer.credit().into();
            painted = true;
            break;
        }
    }
    if !painted {
        // No WMS sheet covers the track: fall back to the offline vector map.
        // Three pixels per point: the same shape as the frame, so the chart
        // lines up with the track drawn over it.
        let span = w / scale;
        let view = cartography::View {
            center: mid,
            span,
            width: (w * 3.) as u32,
            height: (h * 3.) as u32,
        };
        if let Some(chart) = cartography::render_scaled(view, &packs::list(cache), 2.0) {
            let rgb: Vec<u8> = chart
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|px| [px[0], px[1], px[2]])
                .collect();
            if let Some(img) = image::RgbImage::from_raw(chart.width, chart.height, rgb) {
                pdf.image(&img, x, y, w, h);
                credit = if chart.detail.is_some() {
                    "OpenStreetMap · Protomaps"
                } else {
                    "Natural Earth"
                }
                .into();
            }
        }
    }
    let lines = m.segments();
    for line in &lines {
        let mut path = String::new();
        for (i, p) in line.iter().enumerate() {
            let (x, y) = project(atlas::project(*p));
            let _ = writeln!(path, "{x:.2} {y:.2} {}", if i == 0 { "m" } else { "l" });
        }
        let _ = writeln!(
            pdf.body,
            "1 J 1 j {INK} RG 5 w {path}S {FLARE} RG 2.4 w {path}S"
        );
    }
    if let Some(start) = lines.first().and_then(|line| line.first()) {
        let (x, y) = project(atlas::project(*start));
        pdf.dot(x, y, 5.5, INK);
        pdf.dot(x, y, 4., WHITE);
    }
    for pos in m.photos.iter().filter_map(|f| f.gps) {
        let (x, y) = project(atlas::project(pos));
        pdf.dot(x, y, 5., INK);
        pdf.dot(x, y, 3.5, AMBER);
    }
    pdf.body.push_str("Q\n");
    let credit = format!("{credit} · {}", tr("Norte arriba"));
    pdf.text(x, y - 14., 8, MUTED, &credit);
}
/// With the decimal comma of the languages that use it, and never an invented zero.
fn figure(n: Option<f64>, digits: usize, unit: &str, code: &str) -> String {
    let Some(n) = n else {
        return "—".into();
    };
    let mut n = format!("{n:.digits$}");
    if !matches!(code, "en" | "ru" | "zh") {
        n = n.replace('.', ",");
    }
    format!("{n} {unit}")
}
/// The built-in Helvetica only has Latin-1: Russian and Chinese stay in English.
fn pdf_text(source: &str, code: &str) -> String {
    let code = if matches!(code, "ru" | "zh") {
        "en"
    } else {
        code
    };
    crate::i18n::text_in(source, code)
}

pub fn render(m: &Mission, cache: &Path) -> Vec<u8> {
    render_in(m, cache, crate::i18n::language_code())
}

fn render_in(m: &Mission, cache: &Path, code: &str) -> Vec<u8> {
    let tr = |key: &str| pdf_text(key, code);
    let mut p = Page::default();
    p.kite(LEFT, 806., 20.);
    p.text(LEFT + 28., 791., 13, INK, "Cometa");
    p.text(LEFT, 749., 24, INK, &display(m.first()));
    p.text(
        LEFT,
        730.,
        10,
        MUTED,
        &format!("{} · {}", tr("Informe de vuelo"), m.source),
    );
    draw_map(&mut p, m, cache, &tr);
    let distance = m.distance();
    let distance = match distance {
        Some(d) if d >= 1000. => figure(Some(d / 1000.), 1, "km", code),
        d => figure(d, 0, "m", code),
    };
    let speed = m.max_speed().map(|v| v * 3.6);
    for (i, (name, value)) in [
        ("Duración", m.duration()),
        ("Recorrido", distance),
        ("Altura máxima", figure(m.max_alt(), 1, "m", code)),
        ("Velocidad máxima", figure(speed, 0, "km/h", code)),
        ("Batería mínima", figure(m.min_battery(), 0, "%", code)),
        ("Avistamientos", m.sightings().to_string()),
    ]
    .iter()
    .enumerate()
    {
        let x = LEFT + (i % 3) as f64 * 175.;
        let y = 368. - (i / 3) as f64 * 48.;
        p.text(x, y, 9, MUTED, &tr(name));
        p.text(x, y - 21., 18, INK, value);
    }
    p.rect(LEFT, 280., WIDTH, 0.7, LINE);
    let photos = match m.photos.len() {
        0 => tr("Este vuelo no tiene fotos."),
        n => format!("{} · {n}", tr("Fotos")),
    };
    p.text(
        LEFT,
        256.,
        if m.photos.is_empty() { 10 } else { 13 },
        INK,
        &photos,
    );
    for (i, f) in m.photos.iter().take(3).enumerate() {
        let x = LEFT + i as f64 * 174.;
        if let Ok(image) = crate::models::open_image(&f.path) {
            if let Some(rgb) =
                image::RgbImage::from_raw(image.width, image.height, image.rgb.into_vec())
            {
                let thumb = image::DynamicImage::ImageRgb8(rgb).resize_to_fill(
                    400,
                    225,
                    image::imageops::FilterType::Triangle,
                );
                p.image(&thumb.into_rgb8(), x, 148., 167., 94.);
            }
        }
        let label = if f.model.is_empty() {
            tr("Foto")
        } else {
            f.model.chars().take(24).collect()
        };
        p.text(x, 131., 11, INK, &label);
        let location = f
            .gps
            .map_or(tr("Sin GPS"), |[a, b]| format!("{a:.5}, {b:.5}"));
        p.text(x, 117., 9, MUTED, &location);
        if let Some(value) = f
            .confidence
            .filter(|_| !f.model.eq_ignore_ascii_case("manual"))
        {
            p.text(
                x,
                104.,
                9,
                MUTED,
                &format!("{} · {:.0} %", tr("Puntuación del modelo"), value * 100.),
            );
        }
    }
    p.rect(LEFT, 76., WIDTH, 0.7, LINE);
    let notes = [
        tr("Los datos son estimaciones de los sensores y del modelo: revísalos."),
        tr("Este informe lleva la posición del vuelo: tenlo en cuenta antes de compartirlo."),
        format!("Cometa {}", env!("CARGO_PKG_VERSION")),
    ];
    for (i, note) in notes.iter().enumerate() {
        p.text(LEFT, 58. - i as f64 * 13., 8, MUTED, note);
    }
    p.finish()
}

#[derive(Clone, Copy)]
pub(crate) enum ReportFile {
    Pdf,
    GeoJson,
}

impl ReportFile {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Pdf => "report.pdf",
            Self::GeoJson => "track.geojson",
        }
    }

    // Recheck the file and its directory chain at click time. GeoJSON
    // opens its folder so no registered viewer is needed.
    pub(crate) fn open_target(self, root: &Path, folder: &Path) -> Option<PathBuf> {
        let id = folder.file_name()?.to_str()?;
        if report_dir(root, id, false).ok()? != folder {
            return None;
        }
        let file = folder.join(self.name());
        if file_set::pending(folder).ok()? {
            return None;
        }
        for item in [Self::Pdf, Self::GeoJson] {
            check_path(&folder.join(item.name()), false).ok()?;
        }
        std::path::absolute(match self {
            Self::Pdf => &file,
            Self::GeoJson => folder,
        })
        .ok()
    }
}

/// CSV identity is content-based, but the photos and clips attached to it
/// belong to its own directory. Keep reports separate without putting a
/// user path in the report name or doing filesystem I/O during UI rendering.
pub(crate) fn report_id(m: &Mission) -> String {
    let Some(parent) = m.csv_path.as_deref().and_then(Path::parent) else {
        return m.id.clone();
    };
    let digest = cometa_core::update::sha256_hex(parent.as_os_str().as_encoded_bytes());
    format!("{}-{}", m.id, &digest[..32])
}

fn valid_report_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn report_dir(root: &Path, id: &str, create: bool) -> io::Result<PathBuf> {
    if !valid_report_id(id) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // The flight root is chosen at startup. Never create its descendants
    // through a redirected reports directory or a redirected mission.
    check_path(root, true)?;
    let reports = root.join("reports");
    let folder = reports.join(id);
    for dir in [&reports, &folder] {
        if create {
            match std::fs::create_dir(dir) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
        }
        check_path(dir, true)?;
    }
    Ok(folder)
}

pub fn export(m: &Mission, root: &Path) -> Result<PathBuf, String> {
    if !valid_report_id(&m.id) {
        return Err("invalid report id".into());
    }
    let geo = serde_json::to_string_pretty(&m.geojson()).map_err(|e| e.to_string())?;
    let pdf = render(m, &cred::config_dir().join("maps"));
    save_report(root, &report_id(m), &geo, &pdf).map_err(|e| e.to_string())
}

fn save_report(root: &Path, id: &str, geo: &str, pdf: &[u8]) -> io::Result<PathBuf> {
    let folder = report_dir(root, id, true)?;
    let track = folder.join(ReportFile::GeoJson.name());
    let document = folder.join(ReportFile::Pdf.name());
    file_set::publish([(&track, geo.as_bytes()), (&document, pdf)])?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::Sample;
    #[test]
    fn copies_with_different_media_keep_separate_reports() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let a = root.join("original").join("local");
        let b = root.join("copia").join("local");
        for folder in [&a, &b] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("vuelo.csv"), "ts,alt_m\n0,1\n1,2\n").unwrap();
        }
        let mut original = Mission::csv(&a.join("vuelo.csv")).unwrap();
        let copy = Mission::csv(&b.join("vuelo.csv")).unwrap();
        assert_eq!(original.id, copy.id);
        original.photos.push(crate::mission::Photo {
            gps: Some([41., 2.]),
            model: "test".into(),
            time: 0.,
            confidence: Some(0.7),
            path: a.join("missing.png"),
        });
        let first = export(&original, root).unwrap();
        let track = first.join("track.geojson");
        let doc = first.join("report.pdf");
        let geo = std::fs::read(&track).unwrap();
        let pdf = std::fs::read(&doc).unwrap();
        let second = export(&copy, root).unwrap();
        assert_ne!(first, second);
        assert_ne!(geo, std::fs::read(second.join("track.geojson")).unwrap());
        assert_eq!(geo, std::fs::read(track).unwrap());
        assert_eq!(pdf, std::fs::read(doc).unwrap());
        assert!(!report_id(&original).contains("original"));
        original.csv_path = Some(a.join("renamed.csv"));
        assert_eq!(first, root.join("reports").join(report_id(&original)));
        let ordinary = mission();
        assert_eq!(report_id(&ordinary), ordinary.id);
    }

    fn mission() -> Mission {
        let mut m = Mission {
            id: "report-test".into(),
            source: "test".into(),
            ..Default::default()
        };
        for i in 0..10 {
            m.samples.push(Sample {
                time: i as f64,
                gps: Some([41.47 + i as f64 * 0.0004, 2.04 + i as f64 * 0.0004]),
                altitude: Some(10. + i as f64),
                battery: Some(80. - i as f64),
                speed: Some(5. + i as f64),
                ..Default::default()
            });
        }
        m
    }
    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cometa-report-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn jpeg_of(px: u32, color: image::Rgb<u8>) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90)
            .encode_image(&image::RgbImage::from_pixel(px, px, color))
            .unwrap();
        buf.into_inner()
    }
    #[test]
    fn typographic_marks_survive_in_winansi() {
        let mut p = Page::default();
        p.text(0., 0., 10, INK, "d'Andrea — “quoted” a–b");
        assert!(p.body.contains("d'Andrea \\227 \\223quoted\\224 a\\226b"));
    }
    #[test]
    fn report_follows_the_app_language_within_latin_1() {
        let dir = temp("lang");
        let m = mission();
        let pdf = |code: &str| String::from_utf8_lossy(&render_in(&m, &dir, code)).into_owned();
        // Accents go out as WinAnsi octal escapes: o acute = \363, e acute = \351.
        let es = pdf("es");
        assert!(es.contains("Informe de vuelo") && es.contains("Duraci\\363n"));
        assert!(es.contains("19,0 m") && !es.contains("Flight report"));
        let fr = pdf("fr");
        assert!(fr.contains("Rapport de vol") && fr.contains("Dur\\351e"));
        assert!(pdf("de").contains("Flugbericht"));
        assert!(pdf("ca").contains("Informe de vol"));
        // Cyrillic and Chinese cannot be drawn with Helvetica: English, not "----".
        for code in ["en", "ru", "zh"] {
            let text = pdf(code);
            assert!(
                text.contains("Flight report") && text.contains("19.0 m"),
                "{code}"
            );
        }
    }
    #[test]
    fn report_falls_back_to_vector_map() {
        let dir = temp("vector");
        let m = mission();
        let pdf = render(&m, &dir);
        let text = String::from_utf8_lossy(&pdf);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(text.contains("Natural Earth"));
        assert!(!text.contains("OpenStreetMap"));
        assert!(text.contains("/Subtype /Image"));
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn report_prefers_sharpest_cached_sheet() {
        let dir = temp("wms");
        // Legacy sheet: no width, no format, no metadata.
        let [cx, cy] = atlas::project([41.47, 2.04]);
        let legacy = format!(r#"{{"layer":"Topo","center":[{cx},{cy}],"span":12000.0}}"#);
        let topo: atlas::Sheet = serde_json::from_str(&legacy).unwrap();
        assert_eq!(topo.width, atlas::PX);
        let base = topo.base(&dir);
        std::fs::write(
            base.with_extension("map"),
            jpeg_of(atlas::PX, image::Rgb([9, 9, 9])),
        )
        .unwrap();
        std::fs::write(base.with_extension("json"), legacy.as_bytes()).unwrap();
        // Same span at 4K: sharper, so its credit must win.
        let sat = atlas::Sheet::with_spec(
            atlas::Layer::Satellite,
            [41.47, 2.04],
            12_000.,
            4096,
            atlas::SheetFormat::Jpeg,
        );
        let base = sat.base(&dir);
        std::fs::write(
            base.with_extension("map"),
            jpeg_of(4096, image::Rgb([30, 60, 90])),
        )
        .unwrap();
        std::fs::write(
            base.with_extension("json"),
            serde_json::to_string(&sat).unwrap(),
        )
        .unwrap();
        let m = mission();
        let pdf = render(&m, &dir);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("PNOA"));
        assert!(!text.contains("Sentinel-2"));
        assert!(!text.contains("MTN"));
        assert!(!text.contains("Natural Earth"));
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn report_links_check_the_root_and_available_file_and_allow_regeneration() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "flight-A";
        assert!(save_report(root, "../other", "", b"").is_err());
        let dir = save_report(root, id, "old track", b"old report").unwrap();
        let pdf = dir.join("report.pdf");
        let geo = dir.join("track.geojson");
        let other = root.join("other");
        std::fs::create_dir(&other).unwrap();
        save_report(&other, id, "other track", b"other report").unwrap();
        assert!(ReportFile::Pdf.open_target(&other, &dir).is_none());
        assert_eq!(ReportFile::Pdf.open_target(root, &dir), Some(pdf.clone()));
        assert_eq!(
            ReportFile::GeoJson.open_target(root, &dir),
            Some(dir.clone())
        );
        let note = dir.join("notes.txt");
        std::fs::write(&note, "unchanged").unwrap();
        save_report(root, id, "new track", b"new report").unwrap();
        assert_eq!(std::fs::read(&pdf).unwrap(), b"new report");
        assert_eq!(std::fs::read(&geo).unwrap(), b"new track");
        assert_eq!(std::fs::read(&note).unwrap(), b"unchanged");
        std::fs::remove_file(&pdf).unwrap();
        assert!(ReportFile::Pdf.open_target(root, &dir).is_none());
        assert!(ReportFile::GeoJson.open_target(root, &dir).is_none());
        std::fs::create_dir(&pdf).unwrap();
        assert!(save_report(root, id, "blocked", b"blocked").is_err());
        assert_eq!(std::fs::read(&geo).unwrap(), b"new track");
        std::fs::remove_file(&geo).unwrap();
        assert!(ReportFile::GeoJson.open_target(root, &dir).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn linked_report_components_never_redirect_open_or_replace_previous_files() {
        use std::{fs, os::unix::fs::symlink};
        for component in [
            "",
            "reports",
            "reports/flight-A",
            "reports/flight-A/report.pdf",
            "reports/flight-A/track.geojson",
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("flights");
            fs::create_dir(&root).unwrap();
            let dir = save_report(&root, "flight-A", "original track", b"original pdf").unwrap();
            let path = if component.is_empty() {
                root.clone()
            } else {
                root.join(component)
            };
            let moved = tmp.path().join("moved");
            fs::rename(&path, &moved).unwrap();
            symlink(&moved, &path).unwrap();
            assert!(save_report(&root, "flight-A", "changed", b"changed").is_err());
            for file in [ReportFile::Pdf, ReportFile::GeoJson] {
                if path.is_dir() || path.ends_with(file.name()) {
                    assert!(file.open_target(&root, &dir).is_none());
                }
            }
            assert_eq!(fs::read(dir.join("report.pdf")).unwrap(), b"original pdf");
            assert_eq!(
                fs::read(dir.join("track.geojson")).unwrap(),
                b"original track"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn regenerating_never_uses_a_preexisting_partial_pdf() {
        use std::{fs, os::unix::fs::symlink};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let folder = save_report(root, "flight-A", "old track", b"old report").unwrap();
        let other = root.join("other");
        fs::write(&other, b"private").unwrap();
        let partial = folder.join("report.pdf.part");
        symlink(&other, &partial).unwrap();
        save_report(root, "flight-A", "new track", b"new report").unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"private");
        assert!(partial.is_symlink());
        assert_eq!(fs::read(folder.join("report.pdf")).unwrap(), b"new report");
    }

    #[test]
    #[cfg(windows)]
    fn a_pdf_open_without_delete_sharing_cannot_leave_a_new_track() {
        use std::{fs, os::windows::fs::OpenOptionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = save_report(root, "flight-A", "old track", b"old report").unwrap();
        let pdf = dir.join("report.pdf");
        let geo = dir.join("track.geojson");
        // FILE_SHARE_READ allows validation but prevents moving the open file.
        let viewer = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(&pdf)
            .unwrap();
        assert!(save_report(root, "flight-A", "new track", b"new report").is_err());
        assert_eq!(fs::read(&pdf).unwrap(), b"old report");
        assert_eq!(fs::read(&geo).unwrap(), b"old track");
        assert!(!file_set::pending(&dir).unwrap());
        drop(viewer);
        save_report(root, "flight-A", "new track", b"new report").unwrap();
        assert_eq!(fs::read(&pdf).unwrap(), b"new report");
        assert_eq!(fs::read(&geo).unwrap(), b"new track");
    }

    #[test]
    fn export_writes_pdf_and_track() {
        let root = temp("export");
        let mut m = mission();
        m.id = "t1".into();
        let folder = export(&m, &root).unwrap();
        assert!(folder.join("report.pdf").is_file());
        assert!(folder.join("track.geojson").is_file());
        assert!(!folder.join("report.pdf.part").exists());
        std::fs::remove_dir_all(&root).ok();
    }
}
