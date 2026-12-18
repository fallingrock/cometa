//! An ExG mask is a colour measurement over a regular grid. It deliberately
//! has no detection scores, bounding boxes, species or tree-count fields.
use super::{Layer, Sheet};
use image::RgbImage;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const CELL: u32 = 64;
const STRIDE: u32 = 4;
const THRESHOLD: f64 = 18.0;

#[derive(Debug, Serialize)]
pub struct GreenCover {
    pub green_cells: usize,
    pub total_cells: usize,
    pub fraction: f64,
    pub approximate_area_m2: f64,
    pub cell_side_m: f64,
}

pub struct VegetationMap {
    pub sheet: Sheet,
    pub cover: GreenCover,
    pub png: PathBuf,
    pub rgb: RgbImage,
}

/// Use the sharpest saved aerial image covering the centre, never a thematic
/// map (where green can be a symbol), or an arbitrary first cached file.
pub fn source(sheets: &[Sheet], center: super::Point) -> Option<&Sheet> {
    sheets
        .iter()
        .filter(|s| is_imagery(s) && s.inside(center))
        .min_by(|a, b| {
            a.resolution_m_per_px()
                .total_cmp(&b.resolution_m_per_px())
                .then_with(|| b.downloaded_at.cmp(&a.downloaded_at))
        })
}

fn is_imagery(s: &Sheet) -> bool {
    matches!(s.layer, Layer::Aerial | Layer::Satellite)
}

// Annotate in place. Each cell is measured before tinting its disjoint area.
// Count actual pixels, including partial edge cells.
fn measure(rgb: &mut RgbImage, resolution: f64) -> GreenCover {
    let (w, h) = rgb.dimensions();
    let mut green_cells = 0;
    let mut pixels = 0_u64;
    for y0 in (0..h).step_by(CELL as usize) {
        for x0 in (0..w).step_by(CELL as usize) {
            let x1 = (x0 + CELL).min(w);
            let y1 = (y0 + CELL).min(h);
            let mut sum = 0_i32;
            let mut count = 0;
            for y in (y0..y1).step_by(STRIDE as usize) {
                for x in (x0..x1).step_by(STRIDE as usize) {
                    let [r, g, b] = rgb.get_pixel(x, y).0.map(i32::from);
                    sum += 2 * g - r - b;
                    count += 1;
                }
            }
            if f64::from(sum) <= THRESHOLD * f64::from(count) {
                continue;
            }
            green_cells += 1;
            pixels += u64::from((x1 - x0) * (y1 - y0));
            for y in y0..y1 {
                for x in x0..x1 {
                    let px = rgb.get_pixel_mut(x, y);
                    let [r, g, b] = px.0.map(u16::from);
                    *px = image::Rgb([
                        ((r * 3 + 32) / 4) as u8,
                        ((g * 3 + 242) / 4) as u8,
                        ((b * 3 + 187) / 4) as u8,
                    ]);
                }
            }
        }
    }
    GreenCover {
        green_cells,
        total_cells: (w.div_ceil(CELL) * h.div_ceil(CELL)) as usize,
        fraction: pixels as f64 / (u64::from(w) * u64::from(h)).max(1) as f64,
        approximate_area_m2: pixels as f64 * resolution.powi(2),
        cell_side_m: f64::from(CELL) * resolution,
    }
}

pub fn analyze(sheet: Sheet, root: &Path) -> Result<VegetationMap, String> {
    if !is_imagery(&sheet) {
        return Err("Selecciona una ortofoto".into());
    }
    if !super::valid_width(sheet.width)
        || !sheet.span.is_finite()
        || !(sheet.layer.min_span()..=sheet.layer.max_span()).contains(&sheet.span)
    {
        return Err("Hoja de ortofoto no válida".into());
    }
    let mut rgb = sheet.cached(root)?;
    let resolution = sheet.resolution_m_per_px();
    let cover = measure(&mut rgb, resolution);
    let out = super::default_exports_dir(root).join("forest");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let png = out.join(format!("exg-{}.png", sheet.export_stem()));
    let mut tmp = tempfile::NamedTempFile::new_in(&out).map_err(|e| e.to_string())?;
    rgb.write_to(tmp.as_file_mut(), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    tmp.as_file_mut().sync_all().map_err(|e| e.to_string())?;
    tmp.into_temp_path()
        .persist(&png)
        .map_err(|e| e.to_string())?;
    let cleanup = |png: &Path| {
        let _ = std::fs::remove_file(png);
        for ext in ["pgw", "jgw", "prj", "json"] {
            let _ = std::fs::remove_file(png.with_extension(ext));
        }
    };
    if let Err(e) = super::write_world_sidecars(&png, &sheet) {
        cleanup(&png);
        return Err(e);
    }
    let metadata = serde_json::json!({
        "method":"ExG","version":1,"formula":"mean(2G-R-B)","threshold_gt":THRESHOLD,
        "sample_step_px":STRIDE,"cell_size_px":CELL,"unit":"grid cells","cover":cover,
        "review_status":"unreviewed","tree_count":null,"model":null,
        "source":sheet.layer.credit(),"crs":"EPSG:3857","downloaded_at_unix_s":sheet.downloaded_at,
        "approximate_resolution_m_per_px":resolution,"image_width_px":rgb.width(),
    });
    if let Err(e) =
        crate::cred::atomic_write_text(&png.with_extension("json"), &metadata.to_string())
    {
        cleanup(&png);
        return Err(e.to_string());
    }
    Ok(VegetationMap {
        sheet,
        cover,
        png,
        rgb,
    })
}

#[cfg(test)]
mod tests {
    use super::super::SheetFormat;
    use super::*;
    #[test]
    fn green_cells_measure_coverage_at_different_scales() {
        for n in [128, 256] {
            let mut green = RgbImage::from_pixel(n, n, image::Rgb([40, 150, 40]));
            let c = measure(&mut green, 256. / f64::from(n));
            assert_eq!(c.green_cells, (n / 64).pow(2) as usize);
            assert_eq!(c.fraction, 1.);
            assert_eq!(c.approximate_area_m2, 65536.);
            let mut gray = RgbImage::from_pixel(n, n, image::Rgb([80, 80, 80]));
            let c = measure(&mut gray, 1.);
            assert_eq!(c.green_cells, 0);
            assert_eq!(c.fraction, 0.);
        }
        let mut edge = RgbImage::from_fn(65, 64, |x, _| {
            if x == 64 {
                image::Rgb([0, 200, 0])
            } else {
                image::Rgb([0, 0, 0])
            }
        });
        let c = measure(&mut edge, 1.);
        assert_eq!(c.total_cells, 2);
        assert_eq!(c.approximate_area_m2, 64.);
    }

    #[test]
    fn correct_source_and_portable_export() {
        let root = tempfile::tempdir().unwrap();
        let gps = [40., -3.];
        let s = Sheet::with_spec(Layer::Aerial, gps, 256., 256, SheetFormat::Png);
        let all = [
            Sheet::new(Layer::Forest, gps),
            Sheet::new(Layer::Aerial, [48., 1.]),
            Sheet::new(Layer::Satellite, gps),
            s.clone(),
        ];
        assert_eq!(source(&all, s.center).unwrap().cache_key(), s.cache_key());
        assert!(source(&all[..2], s.center).is_none());
        assert!(analyze(all[0].clone(), root.path()).is_err());
        assert!(analyze(s.clone(), root.path()).is_err());
        for (color, expected) in [([40, 150, 40], 16), ([80, 80, 80], 0)] {
            let img = RgbImage::from_pixel(256, 256, image::Rgb(color));
            img.save_with_format(
                s.base(root.path()).with_extension("map"),
                image::ImageFormat::Png,
            )
            .unwrap();
            let result = analyze(s.clone(), root.path()).unwrap();
            let png = result.png;
            assert_eq!(
                png.parent(),
                Some(
                    super::super::default_exports_dir(root.path())
                        .join("forest")
                        .as_path()
                )
            );
            assert!(
                png.is_file()
                    && png.with_extension("pgw").is_file()
                    && png.with_extension("prj").is_file()
            );
            let j: serde_json::Value =
                serde_json::from_slice(&std::fs::read(png.with_extension("json")).unwrap())
                    .unwrap();
            assert_eq!(j["method"], "ExG");
            assert!(j.get("tree_count").unwrap().is_null());
            assert_eq!(j["cover"]["green_cells"], expected);
            assert!(j.get("detections").is_none());
        }
    }
}
