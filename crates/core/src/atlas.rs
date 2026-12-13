//! Explicit, bounded offline sheets. No online requests while browsing a map.
pub mod cartography;
pub mod packs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
pub type Point = [f64; 2];
const R: f64 = 6378137.;
pub const PX: u32 = 1280;
pub fn project([lat, lon]: Point) -> Point {
    [
        R * lon.to_radians(),
        R * lat
            .clamp(-85.05112878, 85.05112878)
            .to_radians()
            .tan()
            .asinh(),
    ]
}
pub fn unproject([x, y]: Point) -> Point {
    [(y / R).sinh().atan().to_degrees(), (x / R).to_degrees()]
}
pub fn distance([a, b]: Point, [c, d]: Point) -> f64 {
    let h = ((a - c).to_radians() / 2.).sin().powi(2)
        + a.to_radians().cos() * c.to_radians().cos() * ((b - d).to_radians() / 2.).sin().powi(2);
    2. * 6371008.8 * h.clamp(0., 1.).sqrt().asin()
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layer {
    Satellite,
    #[default]
    Aerial,
    Topo,
    Forest,
}
impl Layer {
    pub const ALL: [Self; 4] = [Self::Satellite, Self::Aerial, Self::Topo, Self::Forest];
    pub fn label(self) -> &'static str {
        match self {
            Self::Satellite => "Satélite",
            Self::Aerial => "Ortofoto",
            Self::Topo => "Topográfico",
            Self::Forest => "Cubierta forestal",
        }
    }
    pub fn credit(self) -> &'static str {
        match self {
            Self::Forest => "ICGC · Cobertes del sòl 2024 · Catalunya · CC BY 4.0",
            Self::Satellite => "IGN / CNIG · Sentinel-2 · CC BY 4.0 scne.es",
            Self::Aerial => "PNOA · IGN / CNIG · CC BY 4.0 scne.es",
            Self::Topo => "MTN · IGN / CNIG · CC BY 4.0 scne.es",
        }
    }
    pub fn span(self) -> f64 {
        match self {
            Self::Satellite => 64000.,
            Self::Topo => 12000.,
            Self::Aerial => 2400.,
            Self::Forest => 5000.,
        }
    }
    pub fn covers(self, [lat, lon]: Point) -> bool {
        if self == Self::Forest {
            return (40.48..=42.91).contains(&lat) && (0.12..=3.42).contains(&lon);
        }
        ((35.0..=44.0).contains(&lat) && (-9.6..=4.5).contains(&lon))
            || ((27.4..=29.6).contains(&lat) && (-18.4..=-13.2).contains(&lon))
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sheet {
    pub layer: Layer,
    pub center: Point,
    pub span: f64,
}
impl Sheet {
    pub fn new(layer: Layer, location: Point) -> Self {
        Self {
            layer,
            center: project(location),
            span: layer.span(),
        }
    }
    pub fn name(&self) -> String {
        let [lat, lon] = unproject(self.center);
        format!("{:.5}, {:.5}", lat, lon)
    }
    pub fn url(&self) -> String {
        let (endpoint, layer, format) = match self.layer {
            Layer::Aerial | Layer::Satellite => (
                "www.ign.es/wms-inspire/pnoa-ma",
                "OI.OrthoimageCoverage",
                "jpeg",
            ),
            Layer::Topo => (
                "www.ign.es/wms-inspire/mapa-raster",
                "mtn_rasterizado",
                "jpeg",
            ),
            Layer::Forest => (
                "geoserveis.icgc.cat/servei/catalunya/cobertes-sol/wms",
                "cobertes_2024",
                "png",
            ),
        };
        let [x, y] = self.center;
        let h = self.span / 2.;
        format!("https://{endpoint}?SERVICE=WMS&VERSION=1.1.1&REQUEST=GetMap&LAYERS={layer}&STYLES=&SRS=EPSG:3857&BBOX={:.2},{:.2},{:.2},{:.2}&WIDTH={PX}&HEIGHT={PX}&FORMAT=image/{format}",x-h,y-h,x+h,y+h)
    }
    pub fn base(&self, dir: &Path) -> PathBuf {
        dir.join(crate::update::sha256_hex(self.url().as_bytes()))
    }
    pub fn inside(&self, point: Point) -> bool {
        self.center
            .iter()
            .zip(point)
            .all(|(a, b)| (a - b).abs() <= self.span / 2.)
    }
    pub fn cached(&self, dir: &Path) -> Result<image::RgbImage, String> {
        let path = self.base(dir).with_extension("map");
        if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > MAX {
            return Err("Mapa demasiado grande".into());
        }
        decode(&std::fs::read(path).map_err(|e| e.to_string())?)
    }
    pub async fn fetch(&self, dir: &Path) -> Result<image::RgbImage, String> {
        if self.span != self.layer.span() || !self.layer.covers(unproject(self.center)) {
            return Err("Fuera de cobertura".into());
        }
        let mut response = reqwest::Client::builder()
            .https_only(true)
            .timeout(std::time::Duration::from_secs(30))
            .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?
            .get(self.url())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.without_url().to_string())?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            if (bytes.len() + chunk.len()) as u64 > MAX {
                return Err("Mapa demasiado grande".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let rgb = decode(&bytes)?;
        if rgb.pixels().all(|px| px == rgb.get_pixel(0, 0)) {
            return Err("Sin cartografía en esta zona".into());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let base = self.base(dir);
        let tmp = base.with_extension("download");
        std::fs::write(&tmp, bytes)
            .and_then(|_| std::fs::rename(tmp, base.with_extension("map")))
            .map_err(|e| e.to_string())?;
        crate::cred::atomic_write_text(
            &base.with_extension("json"),
            &serde_json::to_string(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        Ok(rgb)
    }
}
const MAX: u64 = 12 * 1024 * 1024;
fn decode(bytes: &[u8]) -> Result<image::RgbImage, String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if reader.into_dimensions().ok() != Some((PX, PX)) {
        return Err("Respuesta cartográfica no válida".into());
    }
    image::load_from_memory(bytes)
        .map(|p| p.into_rgb8())
        .map_err(|e| e.to_string())
}
pub fn list(dir: &Path) -> Vec<Sheet> {
    let mut sheets: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let path = f.path();
            if path.extension()?.to_str()? != "json" || f.metadata().ok()?.len() > 1024 {
                return None;
            }
            let sheet: Sheet = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
            (sheet.span == sheet.layer.span()
                && sheet.base(dir).with_extension("json") == path
                && path.with_extension("map").is_file())
            .then_some(sheet)
        })
        .collect();
    sheets.sort_by(|a, b| {
        a.center[0]
            .total_cmp(&b.center[0])
            .then_with(|| a.span.total_cmp(&b.span))
    });
    sheets
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_and_scope() {
        let gps = [41.5, 2.1];
        let xy = project(gps);
        let [a, b] = unproject(xy);
        assert!((a - gps[0]).abs() < 1e-8 && (b - gps[1]).abs() < 1e-8);
        assert!(Sheet::new(Layer::Topo, gps).inside(xy));
        assert!(!Layer::Forest.covers([39., -3.]));
        assert!(decode(b"<html>").is_err());
        assert!((distance([0., 0.], [0., 1.]) - 111195.).abs() < 1.);
    }
    #[test]
    #[ignore = "explicit WMS requests with a fixed public test location"]
    fn wms_offline_roundtrip() {
        let path = crate::cred::config_dir().join("maps");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for layer in Layer::ALL {
            let s = Sheet::new(layer, [41.470, 2.045]);
            let image = rt.block_on(s.fetch(&path)).unwrap();
            assert_eq!(image, s.cached(&path).unwrap());
            assert!(list(&path).iter().any(|entry| entry.layer == layer));
            println!("Cached {:?}", layer);
        }
    }
}
