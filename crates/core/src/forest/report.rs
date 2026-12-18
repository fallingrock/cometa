//! Salidas del análisis: CSV, GeoJSON, PNG de vigor y HTML.
//! Port de `ally_neo/forest/report.py`.

use std::path::{Path, PathBuf};

use ab_glyph::{point, Font as _, FontVec, PxScale, ScaleFont as _};

use super::{Crown, FlightAnalysis};

const VIGOR_COLORS: [(&str, [u8; 3]); 3] = [
    ("bajo", [220, 40, 40]),
    ("medio", [240, 180, 0]),
    ("alto", [30, 160, 60]),
];

fn fmt(value: Option<f64>, digits: usize) -> String {
    value.map(|v| format!("{v:.digits$}")).unwrap_or_default()
}

fn fmt_fixed(value: f64, digits: usize) -> String {
    format!("{value:.digits$}")
}

fn basename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn write_summary(analysis: &FlightAnalysis, path: &Path) -> std::io::Result<PathBuf> {
    let stats = &analysis.index_stats;
    let payload = serde_json::json!({
        "name": analysis.name,
        "rgb": basename(&analysis.rgb_path),
        "ir": analysis.ir_path.as_ref().map(|p| basename(p)),
        "world": analysis.world_path.as_ref().map(|p| basename(p)),
        "predictions": analysis.predictions_path.as_ref().map(|p| basename(p)),
        "prediction_source":analysis.prediction_source,
        "review_status":"unreviewed",
        "confirmed_tree_count":null,
        "stats": {
            "crowns": analysis.crowns_count,
            "min_score": analysis.min_score,
            "with_ir": analysis.with_ir,
            "with_geo": analysis.with_geo,
            "health_index": analysis.health_index,
            "index_stats": {"min": stats.min, "median": stats.median, "max": stats.max},
            "vigor_counts": {
                "bajo": analysis.vigor_counts.0,
                "medio": analysis.vigor_counts.1,
                "alto": analysis.vigor_counts.2,
            },
            "area_m2_total": analysis.area_m2_total,
            "mean_detection_score": analysis.mean_detection_score,
        },
        "warnings": analysis.warnings,
        "generated_at": chrono::Utc::now().to_rfc3339(),
    });
    std::fs::write(path, serde_json::to_string_pretty(&payload)?)?;
    Ok(path.to_path_buf())
}

pub fn write_csv(analysis: &FlightAnalysis, path: &Path) -> std::io::Result<PathBuf> {
    let mut out = String::from(
        "id,score,xmin,ymin,xmax,ymax,ndvi_mean,ndvi_p25,exg_mean,health_score,vigor,center_lon,center_lat,bbox_area_m2,review_status\n",
    );
    for crown in &analysis.crowns {
        let (xmin, ymin, xmax, ymax) = crown.bbox_px;
        let cells = [
            crown.id.to_string(),
            fmt_fixed(crown.score, 3),
            fmt_fixed(xmin, 2),
            fmt_fixed(ymin, 2),
            fmt_fixed(xmax, 2),
            fmt_fixed(ymax, 2),
            fmt(crown.ndvi_mean, 3),
            fmt(crown.ndvi_p25, 3),
            fmt(crown.exg_mean, 2),
            fmt(crown.health_score, 1),
            crown.vigor.clone().unwrap_or_default(),
            fmt(crown.center_lon, 8),
            fmt(crown.center_lat, 8),
            fmt(crown.area_m2, 1),
            "unreviewed".into(),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    std::fs::write(path, out)?;
    Ok(path.to_path_buf())
}

pub fn write_geojson(analysis: &FlightAnalysis, path: &Path) -> std::io::Result<PathBuf> {
    let features: Vec<serde_json::Value> = analysis
        .crowns
        .iter()
        .filter_map(|crown| {
            let polygon = crown.polygon.as_ref()?;
            Some(serde_json::json!({
                "type": "Feature",
                "geometry": {"type": "Polygon", "coordinates": [polygon]},
                "properties": {
                    "id": crown.id,
                    "review_status":"unreviewed",
                    "score": (crown.score * 1e4).round() / 1e4,
                    "ndvi_mean": crown.ndvi_mean,
                    "ndvi_p25": crown.ndvi_p25,
                    "exg_mean": crown.exg_mean,
                    "health_index": analysis.health_index,
                    "health_score": crown.health_score,
                    "vigor": crown.vigor,
                    "bbox_area_m2": crown.area_m2,
                    "center_lon": crown.center_lon,
                    "center_lat": crown.center_lat,
                },
            }))
        })
        .collect();
    let payload = serde_json::json!({"type": "FeatureCollection", "features": features, "prediction_source":analysis.prediction_source});
    std::fs::write(path, serde_json::to_string_pretty(&payload)?)?;
    Ok(path.to_path_buf())
}

fn vigor_color(vigor: Option<&str>) -> [u8; 3] {
    VIGOR_COLORS
        .iter()
        .find(|(name, _)| Some(*name) == vigor)
        .map(|(_, c)| *c)
        .unwrap_or([160, 160, 160])
}

fn draw_rect(img: &mut image::RgbImage, b: (f64, f64, f64, f64), color: [u8; 3]) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let (xmin, ymin, xmax, ymax) = b;
    let (wf, hf) = (f64::from(w), f64::from(h));
    if xmax < 0.0 || ymax < 0.0 || xmin >= wf || ymin >= hf {
        return;
    }
    let x1 = (xmin.round() as i64).clamp(0, w as i64 - 1) as u32;
    let x2 = (xmax.round() as i64).clamp(0, w as i64 - 1) as u32;
    let y1 = (ymin.round() as i64).clamp(0, h as i64 - 1) as u32;
    let y2 = (ymax.round() as i64).clamp(0, h as i64 - 1) as u32;
    let color = image::Rgb(color);
    for t in 0..2u32 {
        let yy1 = (y1 + t).min(h - 1);
        let yy2 = y2.saturating_sub(t);
        for x in x1..=x2 {
            img.put_pixel(x, yy1, color);
            img.put_pixel(x, yy2, color);
        }
        let xx1 = (x1 + t).min(w - 1);
        let xx2 = x2.saturating_sub(t);
        for y in y1..=y2 {
            img.put_pixel(xx1, y, color);
            img.put_pixel(xx2, y, color);
        }
    }
}

/// PNG con las copas coloreadas por vigor y la leyenda de colores.
/// shortcut: sin texto (#id/NDVI) — no hay rasterizador de fuentes en el workspace;
/// los ids están en el CSV y en la tabla del HTML. Si hace falta, usar `fontdue` + Geist.
pub fn render_vigor_png(analysis: &FlightAnalysis, path: &Path) -> std::io::Result<PathBuf> {
    let mut image = image::open(&analysis.rgb_path)
        .map_err(std::io::Error::other)?
        .to_rgb8();
    for crown in &analysis.crowns {
        let color = vigor_color(crown.vigor.as_deref());
        draw_rect(&mut image, crown.bbox_px, color);
    }
    draw_swatch_legend(&mut image);
    image.save(path).map_err(std::io::Error::other)?;
    Ok(path.to_path_buf())
}

fn draw_swatch_legend(image: &mut image::RgbImage) {
    let mut legend_y = 8u32;
    for (_, color) in VIGOR_COLORS {
        for y in legend_y..legend_y + 12 {
            for x in 8..20u32 {
                if x < image.width() && y < image.height() {
                    image.put_pixel(x, y, image::Rgb(color));
                }
            }
        }
        legend_y += 18;
    }
}

fn blend_pixel(img: &mut image::RgbImage, x: u32, y: u32, rgb: [u8; 3], alpha: f32) {
    if x >= img.width() || y >= img.height() || alpha <= 0.0 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let px = img.get_pixel_mut(x, y);
    for i in 0..3 {
        px.0[i] = (px.0[i] as f32 * (1.0 - a) + rgb[i] as f32 * a).round() as u8;
    }
}

fn blend_rect(
    img: &mut image::RgbImage,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    rgb: [u8; 3],
    alpha: f32,
) {
    let (w, h) = img.dimensions();
    let x0 = (x0.floor() as i64).clamp(0, w as i64);
    let x1 = (x1.ceil() as i64).clamp(0, w as i64);
    let y0 = (y0.floor() as i64).clamp(0, h as i64);
    let y1 = (y1.ceil() as i64).clamp(0, h as i64);
    for y in y0..y1 {
        for x in x0..x1 {
            blend_pixel(img, x as u32, y as u32, rgb, alpha);
        }
    }
}

/// Dibuja texto con ab_glyph; (x, y) es la esquina superior izquierda y
/// `y_baseline` la línea de base. La cobertura del rasterizador se mezcla
/// sobre el RGB existente.
fn draw_text(
    img: &mut image::RgbImage,
    font: &FontVec,
    text: &str,
    x: f64,
    y_baseline: f64,
    scale: f32,
    rgb: [u8; 3],
) {
    let scaled = font.as_scaled(PxScale::from(scale));
    let mut pen_x = x as f32;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        let glyph =
            id.with_scale_and_position(PxScale::from(scale), point(pen_x, y_baseline as f32));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let min = outlined.px_bounds().min;
            outlined.draw(|gx, gy, coverage| {
                let px = min.x + gx as f32;
                let py = min.y + gy as f32;
                if px < 0.0 || py < 0.0 {
                    return;
                }
                blend_pixel(img, px as u32, py as u32, rgb, coverage);
            });
        }
        pen_x += scaled.h_advance(id);
    }
}

/// Etiqueta con backing oscuro para que el texto se lea sobre cualquier foto.
fn draw_label(img: &mut image::RgbImage, font: &FontVec, text: &str, x: f64, y: f64, scale: f32) {
    let scaled = font.as_scaled(PxScale::from(scale));
    let width: f64 = text
        .chars()
        .map(|c| scaled.h_advance(font.glyph_id(c)) as f64)
        .sum();
    let height = scaled.height() as f64;
    let pad = scale as f64 * 0.3;
    blend_rect(
        img,
        x - pad,
        y - pad,
        x + width + pad,
        y + height + pad,
        [10, 12, 16],
        0.62,
    );
    draw_text(
        img,
        font,
        text,
        x,
        y + scaled.ascent() as f64,
        scale,
        [255, 255, 255],
    );
}

/// PNG con las copas coloreadas por vigor, etiquetas `#id + vigor` sobre
/// backing oscuro y leyenda textual (Bajo/Medio/Alto) con `ab_glyph`.
/// Sin `font_bytes` la salida equivale a [`render_vigor_png`].
pub fn render_vigor_png_with_font(
    analysis: &FlightAnalysis,
    path: &Path,
    font_bytes: Option<&[u8]>,
) -> std::io::Result<PathBuf> {
    let mut image = image::open(&analysis.rgb_path)
        .map_err(std::io::Error::other)?
        .to_rgb8();
    for crown in &analysis.crowns {
        let color = vigor_color(crown.vigor.as_deref());
        draw_rect(&mut image, crown.bbox_px, color);
    }
    let Some(bytes) = font_bytes else {
        draw_swatch_legend(&mut image);
        image.save(path).map_err(std::io::Error::other)?;
        return Ok(path.to_path_buf());
    };
    let font =
        FontVec::try_from_vec(bytes.to_vec()).map_err(|e| std::io::Error::other(e.to_string()))?;
    let scale = (image.width() as f32 / 90.0).clamp(9.0, 20.0);
    for crown in &analysis.crowns {
        let (xmin, ymin, _, _) = crown.bbox_px;
        let text = format!("#{} {}", crown.id, crown.vigor.as_deref().unwrap_or("?"));
        let label_h = scale as f64 * 1.6;
        let y = if ymin - label_h - 2.0 >= 0.0 {
            ymin - label_h - 2.0
        } else {
            ymin + 2.0
        };
        draw_label(&mut image, &font, &text, xmin, y, scale);
    }
    // Leyenda textual arriba a la izquierda: muestra + Bajo/Medio/Alto.
    let mut legend_y = 8.0f64;
    for (name, color) in [
        ("Bajo", VIGOR_COLORS[0].1),
        ("Medio", VIGOR_COLORS[1].1),
        ("Alto", VIGOR_COLORS[2].1),
    ] {
        blend_rect(&mut image, 8.0, legend_y, 20.0, legend_y + 12.0, color, 1.0);
        draw_label(&mut image, &font, name, 24.0, legend_y - 2.0, scale);
        legend_y += scale as f64 * 1.8 + 4.0;
    }
    image.save(path).map_err(std::io::Error::other)?;
    Ok(path.to_path_buf())
}

fn image_data_uri(path: &Path) -> std::io::Result<String> {
    let data = std::fs::read(path)?;
    Ok(format!("data:image/png;base64,{}", base64_encode(&data)))
}

/// Base64 estándar (alfabeto +/, padding =), sin dependencia extra.
fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        let mut chars = [
            ALPHABET[(n >> 18) as usize & 63] as char,
            ALPHABET[(n >> 12) as usize & 63] as char,
            '=',
            '=',
        ];
        if chunk.len() > 1 {
            chars[2] = ALPHABET[(n >> 6) as usize & 63] as char;
        }
        if chunk.len() > 2 {
            chars[3] = ALPHABET[n as usize & 63] as char;
        }
        out.extend(chars);
    }
    out
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn write_html(
    analysis: &FlightAnalysis,
    path: &Path,
    vigor_png: &Path,
) -> std::io::Result<PathBuf> {
    let mut crowns: Vec<&Crown> = analysis.crowns.iter().collect();
    crowns.sort_by(|a, b| {
        a.health_score
            .unwrap_or(999.0)
            .total_cmp(&b.health_score.unwrap_or(999.0))
            .then(a.id.cmp(&b.id))
    });
    let rows: String = crowns
        .iter()
        .map(|crown| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                crown.id,
                fmt_fixed(crown.score, 3),
                fmt(crown.ndvi_mean, 3),
                fmt(crown.exg_mean, 1),
                fmt(crown.health_score, 1),
                html_escape(crown.vigor.as_deref().unwrap_or("")),
                fmt(crown.area_m2, 1),
            )
        })
        .collect();
    let warnings: String = analysis
        .warnings
        .iter()
        .map(|w| format!("<li>{}</li>", html_escape(w)))
        .collect();
    let stats = &analysis.index_stats;
    let vig = analysis.vigor_counts;
    let mut doc = format!(
        "<!doctype html><html lang='es'><head><meta charset='utf-8'>\
<meta name='viewport' content='width=device-width, initial-scale=1'>\
<title>Análisis forestal · {name}</title><style>\
body{{font-family:system-ui,-apple-system,sans-serif;margin:24px;color:#1f2937;background:#f8fafc}}\
h1{{margin:0 0 4px}} .sub{{color:#64748b;margin-bottom:20px}}\
.cards{{display:flex;flex-wrap:wrap;gap:12px;margin:16px 0 24px}}\
.card{{background:#fff;border:1px solid #e2e8f0;border-radius:10px;padding:12px 16px;min-width:150px}}\
.card b{{display:block;font-size:24px}} .card span{{color:#64748b;font-size:13px}}\
table{{border-collapse:collapse;width:100%;background:#fff;font-size:14px}}\
th,td{{border-bottom:1px solid #e2e8f0;padding:8px;text-align:left}}\
th{{background:#f1f5f9}} img{{max-width:100%;border-radius:10px;border:1px solid #e2e8f0;margin-top:12px}}\
.warn{{background:#fff7ed;border:1px solid #fed7aa;border-radius:10px;padding:12px;margin:16px 0}}\
.note{{color:#64748b;font-size:13px;margin-top:16px}}\
</style></head><body>\
<h1>Análisis forestal · {name}</h1>\
<div class='sub'>Método declarado · {method} · {model}</div>\
<div class='sub'>RGB: {rgb} · IR: {ir} · índice: {index}</div>\
<div class='cards'>\
<div class='card'><b>{crowns}</b><span>copas candidatas · sin revisar</span></div>\
<div class='card'><b>{median}</b><span>mediana del índice</span></div>\
<div class='card'><b>{bajo}</b><span>vigor bajo</span></div>\
<div class='card'><b>{medio}</b><span>vigor medio</span></div>\
<div class='card'><b>{alto}</b><span>vigor alto</span></div>\
<div class='card'><b>{area}</b><span>m² de cajas</span></div>\
</div>",
        name = html_escape(&analysis.name),
        method=html_escape(analysis.prediction_source.method.as_deref().unwrap_or("desconocido")),
        model=html_escape(analysis.prediction_source.model.as_deref().unwrap_or("modelo desconocido")),
        rgb = html_escape(&basename(&analysis.rgb_path)),
        ir = analysis
            .ir_path
            .as_ref()
            .map(|p| html_escape(&basename(p)))
            .unwrap_or_else(|| "no".into()),
        index = analysis.health_index.to_uppercase(),
        crowns = analysis.crowns_count,
        median = fmt(stats.median, 3),
        bajo = vig.0,
        medio = vig.1,
        alto = vig.2,
        area = fmt(analysis.area_m2_total, 0),
    );
    if !analysis.warnings.is_empty() {
        doc.push_str(&format!(
            "<div class='warn'><b>Avisos</b><ul>{warnings}</ul></div>"
        ));
    }
    doc.push_str(&format!(
        "<img src='{}' alt='Mapa de vigor por copa'>",
        image_data_uri(vigor_png)?
    ));
    doc.push_str(
        "<h2>Copas ordenadas por salud</h2><table><thead><tr><th>ID</th><th>score</th>\
<th>NDVI</th><th>ExG</th><th>salud</th><th>vigor</th><th>m² caja</th></tr></thead><tbody>",
    );
    doc.push_str(&rows);
    doc.push_str("</tbody></table><p class='note'>La salud es un <b>rango percentil relativo</b> \
dentro de este vuelo. El NDVI es un proxy de falso color sin calibración radiométrica; no es un diagnóstico. \
El área es la de la caja de detección, no la de la copa segmentada. \
Valida en campo antes de tomar decisiones de tala o tratamiento.</p></body></html>");
    std::fs::write(path, doc)?;
    Ok(path.to_path_buf())
}

/// Escribe todas las salidas en `out_dir` y devuelve las rutas por tipo.
pub fn write_all(
    analysis: &FlightAnalysis,
    out_dir: &Path,
) -> std::io::Result<std::collections::BTreeMap<String, PathBuf>> {
    std::fs::create_dir_all(out_dir)?;
    let mut paths = std::collections::BTreeMap::new();
    paths.insert(
        "csv".into(),
        write_csv(analysis, &out_dir.join("crowns.csv"))?,
    );
    paths.insert(
        "summary".into(),
        write_summary(analysis, &out_dir.join("summary.json"))?,
    );
    let vigor_png = render_vigor_png(analysis, &out_dir.join("vigor.png"))?;
    paths.insert("vigor_png".into(), vigor_png.clone());
    if analysis.with_geo {
        paths.insert(
            "geojson".into(),
            write_geojson(analysis, &out_dir.join("crowns.geojson"))?,
        );
    }
    paths.insert(
        "html".into(),
        write_html(analysis, &out_dir.join("analysis.html"), &vigor_png)?,
    );
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forest::Crown;

    /// Fuente real del repo (la que usa la UI para este mismo render).
    const FONT: &[u8] = include_bytes!("../../../cometa/assets/fonts/GeistMono-SemiBold.ttf");

    #[test]
    fn old_predictions_remain_unreviewed_without_an_invented_method() {
        let dir = tempfile::tempdir().unwrap();
        let a = analysis(dir.path(), &[Some("alto")]);
        let out = write_all(&a, dir.path()).unwrap();
        let html = std::fs::read_to_string(&out["html"]).unwrap();
        assert!(html.contains("desconocido") && html.contains("sin revisar"));
        assert!(!html.contains(&dir.path().to_string_lossy().to_string()));
        let path = dir.path().join("metadata.json");
        write_summary(&a, &path).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(json["review_status"], "unreviewed");
        assert!(
            json["confirmed_tree_count"].is_null() && json["prediction_source"]["method"].is_null()
        );
        let meta = serde_json::json!({"model":"DeepForest","revision":"1234","method":"detector","sha256":"invalid"});
        let src = crate::forest::PredictionSource::from_json(&meta);
        assert!(src.sha256.is_none());
        assert_eq!(src.model.as_deref(), Some("DeepForest"));
        assert_eq!(src.revision.as_deref(), Some("1234"));
    }

    fn analysis(dir: &Path, vigors: &[Option<&str>]) -> FlightAnalysis {
        let rgb = dir.join("ortho.png");
        image::RgbImage::from_pixel(120, 120, image::Rgb([90, 120, 70]))
            .save(&rgb)
            .unwrap();
        let crowns: Vec<Crown> = vigors
            .iter()
            .copied()
            .enumerate()
            .map(|(i, v)| {
                let x = 8.0 + i as f64 * 30.0;
                let mut c = Crown::new(i as u64 + 1, (x, x, x + 24.0, x + 24.0), 0.9);
                c.vigor = v.map(str::to_string);
                c
            })
            .collect();
        FlightAnalysis {
            name: "test".into(),
            rgb_path: rgb,
            ir_path: None,
            world_path: None,
            predictions_path: None,
            prediction_source: Default::default(),
            crowns_count: crowns.len(),
            min_score: 0.3,
            with_ir: false,
            with_geo: false,
            health_index: "exg".into(),
            index_stats: crate::forest::IndexStats {
                min: None,
                median: None,
                max: None,
            },
            vigor_counts: (0, 0, 0),
            area_m2_total: None,
            mean_detection_score: 0.9,
            warnings: vec![],
            world: None,
            crowns,
        }
    }

    #[test]
    fn vigor_png_with_font_draws_text_and_legend() {
        let dir = std::env::temp_dir().join(format!("cometa-vigor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = analysis(&dir, &[Some("bajo"), Some("medio"), Some("alto"), None]);

        // Sin fuente equivale a render_vigor_png (mismos píxeles).
        let plain = render_vigor_png(&a, &dir.join("plain.png")).unwrap();
        let nofont = render_vigor_png_with_font(&a, &dir.join("nofont.png"), None).unwrap();
        assert_eq!(
            std::fs::read(&plain).unwrap(),
            std::fs::read(&nofont).unwrap()
        );

        // Con fuente: se dibuja texto, así que difiere del plano y es un PNG válido.
        let labeled = render_vigor_png_with_font(&a, &dir.join("labeled.png"), Some(FONT)).unwrap();
        let img = image::open(&labeled).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (120, 120));
        assert_ne!(
            std::fs::read(&plain).unwrap(),
            std::fs::read(&labeled).unwrap()
        );
        // El backing oscuro de las etiquetas aparece en la zona de la leyenda.
        let dark = img
            .pixels()
            .take(60 * 30)
            .filter(|p| p.0.iter().all(|c| *c < 60))
            .count();
        assert!(dark > 0, "no dark label backing drawn");

        // Font bytes inválidos: error claro, no pánico.
        let err = render_vigor_png_with_font(&a, &dir.join("bad.png"), Some(b"nope")).unwrap_err();
        assert!(!err.to_string().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
