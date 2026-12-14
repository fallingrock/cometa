//! Replay de la telemetría CSV: parser de series para las gráficas de vuelo.
//! Port de la parte pura de `ally_neo/replay.py` (la ventana Tk la pone la UI egui).

use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct ReplayData {
    pub ts: Vec<f64>,
    pub alt_m: Vec<f64>,
    pub batt_soc: Vec<f64>,
    pub link_age_ms: Vec<f64>,
    /// Posición GPS; `None` cuando la columna no existe o el valor falta.
    pub lat: Vec<Option<f64>>,
    pub lon: Vec<Option<f64>>,
    pub speed_ms: Vec<f64>,
    pub batt_mv: Vec<f64>,
    pub sats: Vec<f64>,
    /// Rumbe en grados; shortcut: sin manejo de vuelta de 360° (un salto
    /// 359→0 interpola por la media, no por el corto); añadir unwrap cuando
    /// la UI pinte aguja de rumbe.
    pub yaw: Vec<f64>,
}

/// Una muestra interpolada del replay en un tiempo relativo.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ReplaySample {
    pub ts: f64,
    pub alt_m: f64,
    pub batt_soc: f64,
    pub link_age_ms: f64,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub speed_ms: f64,
    pub batt_mv: f64,
    pub sats: f64,
    pub yaw: f64,
}

fn lerp(a: f64, b: f64, frac: f64) -> f64 {
    a + (b - a) * frac
}

impl ReplayData {
    pub fn is_empty(&self) -> bool {
        self.ts.is_empty()
    }

    /// Muestra interpolada linealmente en `t` (segundos relativos), recortada
    /// al primer/último sample. `lat`/`lon` solo se interpolan cuando las dos
    /// muestras extremas tienen GPS; si falta una, `None`.
    pub fn sample_at(&self, t: f64) -> ReplaySample {
        if self.ts.is_empty() {
            return ReplaySample::default();
        }
        let t = t.clamp(self.ts[0], *self.ts.last().unwrap());
        let hi = self.ts.partition_point(|&v| v <= t);
        let (a, b, frac) = if hi == 0 {
            (0, 0, 0.0)
        } else if hi >= self.ts.len() {
            let last = self.ts.len() - 1;
            (last, last, 0.0)
        } else {
            let span = self.ts[hi] - self.ts[hi - 1];
            (
                hi - 1,
                hi,
                if span > 0.0 {
                    (t - self.ts[hi - 1]) / span
                } else {
                    0.0
                },
            )
        };
        let lerp_opt = |xs: &Vec<Option<f64>>| match (xs[a], xs[b]) {
            (Some(x), Some(y)) => Some(lerp(x, y, frac)),
            _ => None,
        };
        ReplaySample {
            ts: t,
            alt_m: lerp(self.alt_m[a], self.alt_m[b], frac),
            batt_soc: lerp(self.batt_soc[a], self.batt_soc[b], frac),
            link_age_ms: lerp(self.link_age_ms[a], self.link_age_ms[b], frac),
            lat: lerp_opt(&self.lat),
            lon: lerp_opt(&self.lon),
            speed_ms: lerp(self.speed_ms[a], self.speed_ms[b], frac),
            batt_mv: lerp(self.batt_mv[a], self.batt_mv[b], frac),
            sats: lerp(self.sats[a], self.sats[b], frac),
            yaw: lerp(self.yaw[a], self.yaw[b], frac),
        }
    }
}

fn num(value: Option<&str>) -> Option<f64> {
    let v = value?.trim();
    if v.is_empty() {
        return None;
    }
    v.parse::<f64>().ok()
}

/// Lee el CSV de telemetría y devuelve series numéricas listas para graficar.
pub fn load_csv(path: impl AsRef<Path>) -> ReplayData {
    let mut data = ReplayData::default();
    let Ok(text) = std::fs::read_to_string(path.as_ref()) else {
        return data;
    };
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return data;
    };
    let cols: Vec<&str> = header.split(',').collect();
    let idx = |name: &str| cols.iter().position(|c| c.trim() == name);
    let (i_ts, i_alt, i_soc, i_link) =
        (idx("ts"), idx("alt_m"), idx("batt_soc"), idx("link_age_ms"));
    let (i_lat, i_lon, i_speed, i_mv, i_sats, i_yaw) = (
        idx("lat"),
        idx("lon"),
        idx("speed_ms"),
        idx("batt_mv"),
        idx("sats"),
        idx("yaw"),
    );
    let Some(i_ts) = i_ts else { return data };
    for line in lines {
        let fields: Vec<&str> = line.split(',').collect();
        let get = |i: Option<usize>| i.and_then(|i| fields.get(i)).copied();
        let Some(ts) = num(get(Some(i_ts))) else {
            continue;
        };
        data.ts.push(ts);
        data.alt_m.push(num(get(i_alt)).unwrap_or(0.0));
        data.batt_soc.push(num(get(i_soc)).unwrap_or(0.0));
        data.link_age_ms.push(num(get(i_link)).unwrap_or(0.0));
        data.lat.push(num(get(i_lat)));
        data.lon.push(num(get(i_lon)));
        data.speed_ms.push(num(get(i_speed)).unwrap_or(0.0));
        data.batt_mv.push(num(get(i_mv)).unwrap_or(0.0));
        data.sats.push(num(get(i_sats)).unwrap_or(0.0));
        data.yaw.push(num(get(i_yaw)).unwrap_or(0.0));
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_series_with_gaps() {
        let dir = std::env::temp_dir().join(format!("cometa-replay-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.csv");
        std::fs::write(
            &p,
            "ts,alt_m,batt_soc,link_age_ms\n100.0,12.4,62,12\n100.2,,61,\n100.4,13.0,60,20\nbasura\n",
        )
        .unwrap();
        let d = load_csv(&p);
        assert_eq!(d.ts, vec![100.0, 100.2, 100.4]);
        assert_eq!(d.alt_m, vec![12.4, 0.0, 13.0]);
        assert_eq!(d.batt_soc, vec![62.0, 61.0, 60.0]);
        assert_eq!(d.link_age_ms, vec![12.0, 0.0, 20.0]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_file_is_empty() {
        assert!(load_csv("/no/existe.csv").is_empty());
    }

    #[test]
    fn sample_at_interpolates_clamps_and_keeps_legacy_safe() {
        let dir = std::env::temp_dir().join(format!("cometa-replay2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let full = dir.join("full.csv");
        std::fs::write(
            &full,
            "ts,alt_m,batt_soc,link_age_ms,lat,lon,speed_ms,batt_mv,sats,yaw\n\
             0.0,10.0,80,5,41.380,2.170,0.0,3800,12,0.0\n\
             2.0,12.0,70,15,41.382,2.172,2.5,3700,14,90.0\n",
        )
        .unwrap();
        let d = load_csv(&full);
        // Punto medio: interpolación lineal de todo.
        let mid = d.sample_at(1.0);
        assert!((mid.alt_m - 11.0).abs() < 1e-9);
        assert!((mid.lat.unwrap() - 41.381).abs() < 1e-9);
        assert!((mid.lon.unwrap() - 2.171).abs() < 1e-9);
        assert!((mid.speed_ms - 1.25).abs() < 1e-9);
        assert!((mid.batt_mv - 3750.0).abs() < 1e-9);
        assert!((mid.sats - 13.0).abs() < 1e-9);
        assert!((mid.yaw - 45.0).abs() < 1e-9);
        // Sample exacto: valores tal cual.
        let exact = d.sample_at(2.0);
        assert!((exact.alt_m - 12.0).abs() < 1e-9);
        assert!((exact.yaw - 90.0).abs() < 1e-9);
        // Recorte antes del primero y después del último.
        assert_eq!(d.sample_at(-5.0).alt_m, 10.0);
        assert_eq!(d.sample_at(99.0).alt_m, 12.0);
        // CSV antiguo sin columnas nuevas: lat/lon None, el resto 0.
        let legacy = dir.join("legacy.csv");
        std::fs::write(
            &legacy,
            "ts,alt_m,batt_soc,link_age_ms\n0.0,5.0,50,1\n2.0,7.0,40,2\n",
        )
        .unwrap();
        let old = load_csv(&legacy);
        let s = old.sample_at(1.0);
        assert!(s.lat.is_none() && s.lon.is_none());
        assert_eq!(s.speed_ms, 0.0);
        assert_eq!(s.batt_mv, 0.0);
        assert!((s.alt_m - 6.0).abs() < 1e-9);
        // GPS parcial (una muestra sin lon): no se interpola.
        let partial = dir.join("partial.csv");
        std::fs::write(&partial, "ts,lat,lon\n0.0,41.38,2.17\n2.0,41.382,\n").unwrap();
        let p = load_csv(&partial);
        assert!(p.sample_at(1.0).lon.is_none());
        // Vacío: default sin pánico.
        assert!(ReplayData::default().sample_at(3.0) == ReplaySample::default());
        std::fs::remove_dir_all(&dir).ok();
    }
}
