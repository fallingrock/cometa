//! Self-contained A4 report with a vector track and locally cached imagery.
//! Built-in PDF fonts keep field reports readable without a browser or OS service.
use crate::mission::{display, Mission};
use cometa_core::{
    atlas::{self, Point},
    cred,
};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
const INK: &str = "0.065 0.086 0.082";
const WHITE: &str = "1 1 1";
const MUTED: &str = "0.32 0.37 0.36";
const MINT: &str = "0.56 0.88 0.73";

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
    fn text(&mut self, x: f64, y: f64, size: u8, color: &str, text: &str) {
        let safe: String = text
            .chars()
            .map(|ch| match ch {
                '(' | ')' | '\\' => format!("\\{ch}"),
                ' '..='~' => ch.to_string(),
                '\u{a0}'..='\u{ff}' => format!("\\{:03o}", ch as u32),
                _ => "-".into(),
            })
            .collect();
        let font = if size >= 11 { "F2" } else { "F1" };
        let _ = writeln!(
            self.body,
            "BT /{font} {size} Tf {color} rg {x:.1} {y:.1} Td ({safe}) Tj ET"
        );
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

fn draw_map(pdf: &mut Page, m: &Mission, cache: &Path) {
    let (x, y, w, h) = (34., 327., 527., 260.);
    pdf.rect(x, y, w, h, INK);
    let Some((lo, hi)) = bounds(m) else {
        pdf.text(56., 472., 15, WHITE, "No GPS fix");
        pdf.text(
            56.,
            448.,
            10,
            MINT,
            "No location was assigned to this mission.",
        );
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
    pdf.body.push_str("q 34 327 527 260 re W n\n");
    for i in 1..=11 {
        pdf.rect(x + 45. * i as f64, y, 0.35, h, "0.20 0.23 0.22");
    }
    for i in 1..=5 {
        pdf.rect(x, y + 45. * i as f64, w, 0.35, "0.20 0.23 0.22");
    }
    let mut sheets = atlas::list(cache);
    sheets.sort_by(|a, b| a.span.total_cmp(&b.span));
    let mut credit = "Track only · WGS84";
    for sheet in sheets {
        if !sheet.inside(lo) || !sheet.inside(hi) {
            continue;
        }
        if let Ok(img) = sheet.cached(cache) {
            let (cx, cy) = project(sheet.center);
            let side = sheet.span * scale;
            pdf.image(&img, cx - side / 2., cy - side / 2., side, side);
            credit = sheet.layer.credit();
            break;
        }
    }
    for line in m.segments() {
        let mut path = String::new();
        for (i, p) in line.into_iter().enumerate() {
            let (x, y) = project(atlas::project(p));
            let _ = writeln!(path, "{x:.2} {y:.2} {}", if i == 0 { "m" } else { "l" });
            if i == 0 {
                pdf.rect(x - 4., y - 4., 8., 8., WHITE);
            }
        }
        let _ = writeln!(
            pdf.body,
            "1 J 1 j {INK} RG 5 w {path}S {MINT} RG 2.4 w {path}S"
        );
    }
    for pos in m.photos.iter().filter_map(|f| f.gps) {
        let (x, y) = project(atlas::project(pos));
        pdf.rect(x - 5., y - 5., 10., 10., INK);
        pdf.rect(x - 3.5, y - 3.5, 7., 7., "1 0.65 0.15");
    }
    pdf.body.push_str("Q\n");
    pdf.text(x, y - 14., 8, MUTED, credit);
    pdf.text(
        x + 353.,
        y - 14.,
        8,
        MUTED,
        "NORTH UP     /     AMBER   Observations",
    );
}
fn format_num(n: Option<f64>, unit: &str) -> String {
    n.map_or_else(|| "-".into(), |n| format!("{n:.1} {unit}"))
}
pub fn render(m: &Mission, cache: &Path) -> Vec<u8> {
    let mut p = Page::default();
    p.rect(0., 731., 595., 111., INK);
    p.text(34., 808., 11, MINT, "C O M E T A      /      FIELD REPORT");
    p.text(34., 758., 23, WHITE, &display(m.first()));
    p.text(
        473.,
        760.,
        13,
        MINT,
        &m.source.chars().take(11).collect::<String>(),
    );
    for (i, (name, value)) in [
        ("DURATION", m.duration()),
        ("TRACK", format_num(m.distance(), "m")),
        ("MAX HEIGHT", format_num(m.max_alt(), "m")),
        ("SIGHTINGS", m.sightings().to_string()),
    ]
    .iter()
    .enumerate()
    {
        let x = 34. + i as f64 * 134.;
        p.text(x, 698., 9, MUTED, name);
        p.text(x, 670., 17, INK, value);
    }
    p.rect(34., 650., 527., 0.7, "0.77 0.80 0.79");
    p.text(34.,623.,10,MUTED,&format!("{} samples      /      Min. battery   {}      /      Peak speed   {}      /      {} photos",m.samples.len(),format_num(m.min_battery(),"%"),format_num(m.max_speed(),"m/s"),m.photos.len()));
    draw_map(&mut p, m, cache);
    p.text(34., 275., 13, INK, "Field notes");
    if m.photos.is_empty() {
        p.text(
            34.,
            247.,
            10,
            MUTED,
            "No photographs or sightings recorded.",
        );
    }
    for (i, f) in m.photos.iter().take(3).enumerate() {
        let x = 34. + i as f64 * 180.;
        if let Ok(image) = crate::models::open_image(&f.path) {
            if let Some(rgb) = image::RgbImage::from_raw(image.width, image.height, image.rgb) {
                let thumb = image::DynamicImage::ImageRgb8(rgb).resize_to_fill(
                    400,
                    225,
                    image::imageops::FilterType::Triangle,
                );
                p.image(&thumb.into_rgb8(), x, 156., 167., 94.);
            }
        }
        let label = if f.model.is_empty() {
            "Photo".to_owned()
        } else {
            f.model.chars().take(24).collect()
        };
        p.text(x, 137., 11, INK, &label);
        let location = f
            .gps
            .map_or("No GPS".to_string(), |[a, b]| format!("{a:.5}, {b:.5}"));
        p.text(x, 118., 9, MUTED, &location);
        if let Some(value) = f.confidence {
            p.text(
                x,
                102.,
                9,
                MUTED,
                &format!("Model score   {:.0}%", value * 100.),
            );
        }
    }
    p.rect(34., 73., 527., 0.7, "0.77 0.80 0.79");
    p.text(34.,52.,9,MUTED,"Sensor estimates and model predictions require review. Check location data before sharing.");
    p.text(
        34.,
        32.,
        8,
        MUTED,
        concat!(
            "COMETA   ",
            env!("CARGO_PKG_VERSION"),
            "    /    LOCAL EXPORT"
        ),
    );
    p.text(531., 32., 8, MUTED, "1 / 1");
    p.finish()
}
pub fn export(m: &Mission, root: &Path) -> Result<PathBuf, String> {
    if m.id.is_empty() || !m.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err("ID inválido".into());
    }
    let folder = root.join("reports").join(&m.id);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let geo = serde_json::to_string_pretty(&m.geojson()).map_err(|e| e.to_string())?;
    cred::atomic_write_text(&folder.join("track.geojson"), &geo).map_err(|e| e.to_string())?;
    let tmp = folder.join("report.pdf.part");
    std::fs::write(&tmp, render(m, &cred::config_dir().join("maps")))
        .and_then(|_| std::fs::rename(tmp, folder.join("report.pdf")))
        .map_err(|e| e.to_string())?;
    Ok(folder)
}
