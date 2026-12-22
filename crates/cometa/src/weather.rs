//! Panel y estado de la meteorología opt-in (Open-Meteo). Solo informa:
//! no envía órdenes al dron ni obtiene ninguna referencia de vuelo.
use crate::app::CometaApp;
use crate::format::quantity;
use crate::i18n::{fill, t, text};
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::weather::{
    self, WeatherAssessment, WeatherConfig, WeatherData, WeatherState, ATTRIBUTION, LIMIT_MEAN_MS,
    WARN_GUST_MS, WARN_MEAN_MS,
};
use egui::{Color32, RichText, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RETRY_S: u64 = 60;
const CACHE_FILE: &str = "weather.json";

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn rounded(lat: f64, lon: f64) -> (i64, i64) {
    ((lat * 100.).round() as i64, (lon * 100.).round() as i64)
}

fn cache_path() -> std::path::PathBuf {
    cometa_core::cred::config_dir().join(CACHE_FILE)
}

type Job = JoinHandle<(u64, Result<Option<WeatherData>, String>)>;

#[derive(Default)]
pub struct Weather {
    pub data: Option<WeatherData>,
    pub error: Option<String>,
    pub loading: bool,
    job: Option<Job>,
    cancel: Option<Arc<AtomicBool>>,
    seq: u64,
    loaded_place: Option<(i64, i64)>,
    last_attempt: Option<Instant>,
    force: bool,
    limit_alerted: bool,
    still_air: bool,
}

impl Weather {
    pub fn request_refresh(&mut self) {
        self.force = true;
    }

    fn cancel_job(&mut self) {
        self.seq = self.seq.wrapping_add(1);
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.job = None;
        self.loading = false;
    }

    fn poll_job(&mut self) {
        let done = self.job.as_ref().is_some_and(JoinHandle::is_finished);
        if !done {
            return;
        }
        let Some(job) = self.job.take() else {
            return;
        };
        // A superseded job is dropped by `cancel_job`, so this one is current.
        let (seq, result) = job.join().unwrap_or_else(|_| {
            (
                self.seq,
                Err("el hilo del tiempo terminó de forma inesperada".into()),
            )
        });
        if seq != self.seq {
            return;
        }
        self.cancel = None;
        self.loading = false;
        self.last_attempt = Some(Instant::now());
        match result {
            Ok(Some(data)) => {
                cometa_core::logbuf::info(
                    "weather",
                    &format!(
                        "fetch_ok icon_age_s={} ifs_age_s={}",
                        data.icon_age_s(now_secs()),
                        data.ifs_age_s(now_secs())
                    ),
                );
                let _ = weather::save_cache(&cache_path(), &data);
                self.data = Some(data);
                self.error = None;
            }
            Ok(None) => {
                cometa_core::logbuf::info("weather", "fetch_cancelled");
            }
            Err(e) => {
                cometa_core::logbuf::warn("weather", &format!("fetch_failed err=\"{e}\""));
                self.error = Some(e);
            }
        }
    }

    pub fn status(&self, demo: bool, enabled: bool, now: i64) -> WeatherState {
        if demo {
            return WeatherState::Demo;
        }
        if !enabled {
            return WeatherState::Off;
        }
        if self.loading && self.data.is_none() {
            return WeatherState::Loading;
        }
        match &self.data {
            Some(data) => data.state(now),
            None if self.loading => WeatherState::Loading,
            None => WeatherState::NoData,
        }
    }

    pub fn data_for(&self, demo: bool, now: i64) -> Option<WeatherData> {
        if demo {
            let mut data = weather::demo_data(now);
            if self.still_air {
                for sample in [
                    &mut data.icon.wind_10m,
                    &mut data.icon.wind_80m,
                    &mut data.icon.wind_120m,
                ] {
                    sample.speed_ms = 0.;
                    sample.gust_ms = sample.gust_ms.map(|_| 0.);
                    sample.direction_deg = None;
                }
            }
            return Some(data);
        }
        self.data.clone()
    }

    pub fn assessment(&self, demo: bool, now: i64) -> Option<WeatherAssessment> {
        if demo {
            return self.data_for(true, now).as_ref().map(weather::assess);
        }
        self.data.as_ref().map(weather::assess)
    }

    pub fn takeoff_blocked(
        &self,
        settings: &cometa_core::Settings,
        demo: bool,
        neo_profile: bool,
        now: i64,
    ) -> bool {
        !demo
            && neo_profile
            && settings.weather_enabled
            && settings.weather_block_takeoff
            && self.status(false, true, now) == WeatherState::Fresh
            && self.assessment(false, now).is_some_and(|a| a.limit)
    }

    /// Called once per frame from `CometaApp::update` through [`tick`].
    fn tick_inner(&mut self, app: &mut CometaApp) {
        let now = now_secs();
        if !app.maybe_flying() {
            self.limit_alerted = false;
        }
        if app.demo.is_some() {
            if self.job.is_some() || self.loading {
                self.cancel_job();
            }
            self.still_air = app.demo.as_ref().is_some_and(|d| d.sim.still_air());
            self.data = self.data_for(true, now);
            self.error = None;
            self.loaded_place = None;
            self.limit_alerted = false;
            return;
        }
        if !app.settings.weather_enabled {
            if self.job.is_some() || self.loading {
                self.cancel_job();
            }
            self.data = None;
            self.error = None;
            self.loading = false;
            self.loaded_place = None;
            self.limit_alerted = false;
            return;
        }
        let Some(loc) = crate::minimap::app_location(app) else {
            if self.job.is_some() || self.loading {
                self.cancel_job();
            }
            self.data = None;
            self.error = None;
            self.loaded_place = None;
            return;
        };
        let (lat2, lon2) = rounded(loc.lat, loc.lon);
        if self.loaded_place != Some((lat2, lon2)) {
            if self.job.is_some() || self.loading {
                self.cancel_job();
            }
            self.loaded_place = Some((lat2, lon2));
            self.last_attempt = None;
            self.force = true;
            self.data = weather::load_cache(&cache_path())
                .filter(|d| rounded(d.latitude, d.longitude) == (lat2, lon2));
            cometa_core::logbuf::info(
                "weather",
                &format!("cache_lookup hit={}", self.data.is_some()),
            );
            self.error = None;
        }
        self.poll_job();
        if !weather::in_domain(lat2 as f64 / 100., lon2 as f64 / 100.) {
            if self.job.is_some() || self.loading {
                self.cancel_job();
            }
            self.data = None;
            return;
        }
        let fresh = self
            .data
            .as_ref()
            .is_some_and(|d| d.state(now) == WeatherState::Fresh);
        let retry_ok = self
            .last_attempt
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(RETRY_S));
        if !self.loading && (self.force || (!fresh && retry_ok)) {
            self.force = false;
            self.seq = self.seq.wrapping_add(1);
            let seq = self.seq;
            let lat = lat2 as f64 / 100.;
            let lon = lon2 as f64 / 100.;
            cometa_core::logbuf::info("weather", "fetch_started models=icon+ifs");
            let cancel = Arc::new(AtomicBool::new(false));
            let cancel_thread = cancel.clone();
            let spawned = std::thread::Builder::new()
                .name("cometa-weather".into())
                .spawn(move || {
                    // Optional commercial key from the user's data folder;
                    // never copied into settings, diagnostics or errors.
                    let key_path = cometa_core::cred::config_dir().join("weather.key");
                    let api_key = std::fs::read_to_string(key_path)
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let config = WeatherConfig {
                        api_key,
                        ..Default::default()
                    };
                    let result = cometa_core::runtime::io().and_then(|rt| {
                        rt.block_on(weather::fetch_cancellable(
                            &config,
                            lat,
                            lon,
                            &cancel_thread,
                        ))
                    });
                    (seq, result)
                });
            match spawned {
                Ok(handle) => {
                    self.loading = true;
                    self.last_attempt = Some(Instant::now());
                    self.job = Some(handle);
                    self.cancel = Some(cancel);
                }
                Err(e) => {
                    cometa_core::logbuf::warn(
                        "weather",
                        &format!("fetch_spawn_failed err=\"{e}\""),
                    );
                    self.error = Some(format!("no se pudo arrancar la consulta: {e}"));
                    self.last_attempt = Some(Instant::now());
                }
            }
        }
        // At most one in-flight notice per flight session, even across refreshes.
        let flying = app.maybe_flying();
        let fresh_limit = neo_profile(app)
            && self.status(false, true, now) == WeatherState::Fresh
            && self.assessment(false, now).is_some_and(|a| a.limit);
        if !flying {
            self.limit_alerted = false;
        } else if fresh_limit && !self.limit_alerted {
            app.toast(t("Viento en el límite de vuelo (≥ 8 m/s)"), Tone::Warn);
            self.limit_alerted = true;
        }
    }
}

/// Advance the weather state without holding two mutable borrows of CometaApp.
pub fn tick(app: &mut CometaApp) {
    let mut weather = std::mem::take(&mut app.weather);
    weather.tick_inner(app);
    app.weather = weather;
}

/// Neo/DJI links (BLE, Wi-Fi, UDP) are the only profiles that use the 5/6/8 m/s
/// thresholds, their colors and the takeoff block. CRSF, MAVLink and the other
/// links still show the reading, without those limits.
pub fn neo_profile(app: &CometaApp) -> bool {
    matches!(app.snapshot.method.as_str(), "ble" | "wifi" | "udp")
}

fn state_label(state: WeatherState) -> &'static str {
    match state {
        WeatherState::Off => t("Desactivado"),
        WeatherState::Loading => t("Consultando…"),
        WeatherState::Fresh => t("Reciente"),
        WeatherState::Stale => t("Antiguo"),
        WeatherState::Expired => t("Caducado"),
        WeatherState::NoData => t("Sin datos"),
        WeatherState::Demo => t("Demo"),
    }
}

fn sky_label(code: Option<u8>) -> &'static str {
    match code {
        Some(0) => t("Despejado"),
        Some(1..=2) => t("Parcialmente nublado"),
        Some(3) => t("Nublado"),
        Some(45 | 48) => t("Niebla"),
        Some(51..=57) => t("Llovizna"),
        Some(61..=67 | 80..=82) => t("Lluvia"),
        Some(71..=77 | 85..=86) => t("Nieve"),
        Some(95..=99) => t("Tormenta"),
        _ => "—",
    }
}

fn minutes(age_s: i64) -> i64 {
    (age_s.max(0) + 30) / 60
}

fn visibility_text(m: Option<f64>) -> String {
    match m {
        Some(v) if v >= 1000. => format!("{:.1} km", v / 1000.),
        Some(v) => format!("{v:.0} m"),
        None => "—".into(),
    }
}

/// Settings › Safety: opt-in, privacy notice, current readings and takeoff block.
pub fn settings(app: &mut CometaApp, ui: &mut Ui) {
    let settings = app.settings.clone();
    let demo = app.demo.is_some();
    let now = now_secs();
    let state = app.weather.status(demo, settings.weather_enabled, now);
    let data = app.weather.data_for(demo, now);
    let assess = app.weather.assessment(demo, now);
    let loading = app.weather.loading && !demo;
    let error = app.weather.error.clone();
    let loc = crate::minimap::app_location(app);
    let neo = neo_profile(app);
    let blocked = app.weather.takeoff_blocked(&app.settings, demo, neo, now);

    widgets::section(ui, "Meteorología", |ui| {
        ui.label(
            RichText::new(t(
                "Consulta viento y visibilidad con tu posición redondeada (aprox. 1 km). Solo si lo activas.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        if !demo {
            if let Some(v) = widgets::switch(
                ui,
                "Activar meteorología (Open-Meteo)",
                "Apagada por defecto. Enviar la posición aproximada autoriza la consulta.",
                settings.weather_enabled,
            ) {
                if v != settings.weather_enabled {
                    app.edit_settings(|s| s.weather_enabled = v);
                }
            }
            if neo {
                if let Some(v) = widgets::switch(
                    ui,
                    "Bloquear despegue con viento en el límite",
                    "Solo con datos frescos y viento ≥ 8 m/s. No bloquea si faltan datos.",
                    settings.weather_block_takeoff,
                ) {
                    if v != settings.weather_block_takeoff {
                        app.edit_settings(|s| s.weather_block_takeoff = v);
                    }
                }
            }
        } else {
            ui.label(
                RichText::new(t("Viento del simulador · sin red."))
                    .font(medium(FONT_SMALL))
                    .color(ICE),
            );
        }
        if settings.weather_enabled || demo {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                ui.label(
                    RichText::new(format!("{} · {}", t("Meteorología"), state_label(state)))
                        .font(mono(FONT_SMALL))
                        .color(match state {
                            WeatherState::Fresh | WeatherState::Demo => GRN,
                            WeatherState::Stale | WeatherState::Loading => ICE,
                            WeatherState::Expired | WeatherState::NoData => AMB,
                            WeatherState::Off => MUT,
                        }),
                );
                if let Some(loc) = &loc {
                    ui.label(
                        RichText::new(format!("{}: {}", t("Ubicación"), text(&loc.label)))
                            .font(mono(FONT_SMALL))
                            .color(MUT),
                    );
                }
                if loading {
                    ui.spinner();
                }
                if !demo
                    && widgets::pill_button(ui, "Actualizar tiempo", Kind::Normal, !loading)
                        .clicked()
                {
                    app.weather.request_refresh();
                }
            });
            if let Some(err) = &error {
                if data.is_none() {
                    ui.label(
                        RichText::new(format!("{} · {}", t("Tiempo sin datos"), text(err)))
                            .font(proportional(FONT_SMALL))
                            .color(AMB),
                    );
                }
            }
            if let Some(data) = &data {
                let icon_age = if demo { 0 } else { data.icon_age_s(now) };
                let ifs_age = if demo { 0 } else { data.ifs_age_s(now) };
                if demo || state != WeatherState::Demo {
                    ui.label(
                        RichText::new(format!(
                            "{} · ICON-EU {} min · IFS {} min",
                            t("Edad"),
                            minutes(icon_age),
                            minutes(ifs_age)
                        ))
                        .font(mono(FONT_SMALL))
                        .color(MUT),
                    );
                }
                let a = assess.unwrap_or_else(|| weather::assess(data));
                let wind_tone = if !neo {
                    TXT
                } else if a.limit {
                    AMB
                } else if a.warning {
                    ICE
                } else {
                    GRN
                };
                ui.label(
                    RichText::new(format!(
                        "{} {:.1} m/s · {} {:.1} m/s · {} {:.0}°",
                        t("Viento 10 m"),
                        data.icon.wind_10m.speed_ms,
                        t("Racha 10 m"),
                        a.gust_ms,
                        t("Dirección"),
                        data.icon.wind_10m.direction_deg.unwrap_or(0.)
                    ))
                    .font(mono(FONT_SMALL))
                    .color(wind_tone),
                );
                ui.label(
                    RichText::new(format!(
                        "{} {:.1} m/s · {} {:.1} m/s",
                        t("Viento 80 m"),
                        data.icon.wind_80m.speed_ms,
                        t("Viento 120 m"),
                        data.icon.wind_120m.speed_ms
                    ))
                    .font(mono(FONT_SMALL))
                    .color(TXT),
                );
                ui.label(
                    RichText::new(format!(
                        "{} · {} {} · ICON-EU/IFS",
                        t("Visibilidad IFS"),
                        visibility_text(data.ifs.visibility_m),
                        sky_label(data.ifs.weather_code)
                    ))
                    .font(mono(FONT_SMALL))
                    .color(MUT),
                );
                if neo {
                    let status = if a.limit {
                        t("Límite: viento ≥ 8 m/s")
                    } else if a.warning {
                        t("Aviso: viento ≥ 5 m/s o racha ≥ 6 m/s")
                    } else {
                        t("Sin aviso de viento")
                    };
                    ui.label(
                        RichText::new(format!(
                            "{status} · Neo {:.0}/{:.0}/{:.0} m/s · {}",
                            WARN_MEAN_MS,
                            WARN_GUST_MS,
                            LIMIT_MEAN_MS,
                            t("media/racha/límite")
                        ))
                        .font(mono(FONT_SMALL))
                        .color(wind_tone),
                    );
                }
                if blocked {
                    ui.colored_label(
                        AMB,
                        RichText::new(t("El despegue está bloqueado por viento"))
                            .font(medium(FONT_BODY)),
                    );
                }
            } else if state == WeatherState::NoData {
                ui.label(
                    RichText::new(t("Tiempo sin datos"))
                        .font(medium(FONT_SMALL))
                        .color(AMB),
                );
            }
        }
        ui.label(
            RichText::new(t(
                "La meteorología es informativa: no es permiso ni orden de vuelo. Fuera del dominio de ICON-EU no hay datos ni otro modelo de respaldo.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        ui.label(
            RichText::new(t(
                "El uso gratuito de Open-Meteo es no comercial (datos CC BY 4.0; servidor AGPL-3). Para uso comercial, coloca tu clave en weather.key dentro de la carpeta de datos.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        if widgets::pill_button(ui, ATTRIBUTION, Kind::Ghost, true).clicked() {
            crate::app::open_url("https://open-meteo.com/");
        }
    });
}

/// Two compact lines in the flight rail. Off means no extra clutter.
/// Alto exacto de las dos líneas del raíl, para reservarlo antes de pintar.
pub fn rail_height(app: &CometaApp, ui: &Ui) -> f32 {
    if app.demo.is_none() && !app.settings.weather_enabled {
        return 0.0;
    }
    let line = ui
        .painter()
        .layout_no_wrap("Ag".into(), mono(FONT_LABEL), MUT)
        .size()
        .y;
    SPACE_1 + line * 2.0
}

fn rail_line(ui: &mut Ui, text: String, color: Color32) {
    ui.add(
        egui::Label::new(
            RichText::new(text.clone())
                .font(mono(FONT_LABEL))
                .color(color),
        )
        .truncate(),
    )
    .on_hover_text(text);
}

pub struct Summary {
    pub primary: String,
    pub secondary: String,
    pub color: Color32,
}

/// Dos líneas de viento para el raíl o la ficha del vídeo. Nada si está apagado.
pub fn summary(app: &CometaApp) -> Option<Summary> {
    let demo = app.demo.is_some();
    if !demo && !app.settings.weather_enabled {
        return None;
    }
    let now = now_secs();
    let state = app.weather.status(demo, app.settings.weather_enabled, now);
    let tone = match state {
        WeatherState::Fresh | WeatherState::Demo => GRN,
        WeatherState::Stale | WeatherState::Loading => ICE,
        WeatherState::Expired | WeatherState::NoData => AMB,
        WeatherState::Off => MUT,
    };
    let data = app.weather.data_for(demo, now);
    let neo = neo_profile(app);
    Some(match data {
        Some(d) => {
            let assess = weather::assess(&d);
            let color = if neo && assess.limit {
                AMB
            } else if neo && assess.warning {
                ICE
            } else {
                tone
            };
            Summary {
                primary: format!("{} · {:.1} m/s", t("Viento 10 m"), d.icon.wind_10m.speed_ms),
                secondary: format!(
                    "{} {:.1} · {:.0}° · {}",
                    t("Racha"),
                    assess.gust_ms,
                    d.icon.wind_10m.direction_deg.unwrap_or(0.),
                    state_label(state)
                ),
                color,
            }
        }
        None => Summary {
            primary: format!("{} · {}", t("Meteorología"), state_label(state)),
            secondary: if state == WeatherState::Loading {
                "—".to_string()
            } else {
                t("Tiempo sin datos").to_string()
            },
            color: tone,
        },
    })
}

/// The wind for the corner of the cockpit, or null when the pilot turned it off.
/// The gust is only worth the room when it is close to what a Neo can take, and
/// an old reading always says so.
pub(crate) fn wind(app: &CometaApp) -> serde_json::Value {
    let demo = app.demo.is_some();
    let now = now_secs();
    let state = app.weather.status(demo, app.settings.weather_enabled, now);
    let mut level = match state {
        WeatherState::Off => return serde_json::Value::Null,
        WeatherState::Fresh | WeatherState::Demo => Tone::Ok,
        WeatherState::Stale | WeatherState::Loading => Tone::Info,
        WeatherState::Expired | WeatherState::NoData => Tone::Warn,
    };
    let data = app.weather.data_for(demo, now);
    let text = data.as_ref().map(|data| {
        let air = weather::assess(data);
        let neo = neo_profile(app);
        if neo && air.limit {
            level = Tone::Warn;
        } else if neo && air.warning && level == Tone::Ok {
            level = Tone::Info;
        }
        let mean = quantity(Some(air.mean_ms), 1, "m/s");
        let gust = data.icon.wind_10m.gust_ms.filter(|_| air.warning);
        let text = match gust {
            Some(_) => fill("~, rachas ~", &[&mean, &quantity(gust, 1, "m/s")]),
            None => mean,
        };
        match state {
            WeatherState::Fresh | WeatherState::Demo => text,
            _ => format!("{text} ({})", state_label(state).to_lowercase()),
        }
    });
    serde_json::json!({
        "text": text.unwrap_or_else(|| fill("Viento: ~", &[&state_label(state).to_lowercase()])),
        "from": data.and_then(|data| data.icon.wind_10m.direction_deg),
        "tone": crate::bridge::tone(level),
    })
}

pub fn rail(app: &CometaApp, ui: &mut Ui) {
    let Some(summary) = summary(app) else {
        return;
    };
    ui.add_space(SPACE_1);
    rail_line(ui, summary.primary, summary.color);
    rail_line(ui, summary.secondary, MUT);
}

/// Small testable summary for the diagnostic summary (no coordinates).
pub fn diagnostic_line(app: &CometaApp, now: i64) -> String {
    let state = app
        .weather
        .status(app.demo.is_some(), app.settings.weather_enabled, now);
    let extra = app
        .weather
        .assessment(app.demo.is_some(), now)
        .map(|a| {
            format!(
                " wind10={:.1} gust10={:.1} warn={} limit={}",
                a.mean_ms, a.gust_ms, a.warning, a.limit
            )
        })
        .unwrap_or_default();
    format!(
        "weather={} enabled={} block_takeoff={}{}",
        state.code(),
        app.settings.weather_enabled,
        app.settings.weather_block_takeoff,
        extra
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::settings::Settings;
    use cometa_core::weather::{IconWind, IfsSky, WindSample};

    fn sample(now: i64, speed: f64, gust: f64, age_s: i64) -> WeatherData {
        WeatherData {
            latitude: 40.42,
            longitude: -3.70,
            icon: IconWind {
                at: now - age_s,
                fetched_at: now - age_s,
                wind_10m: WindSample {
                    speed_ms: speed,
                    gust_ms: Some(gust),
                    direction_deg: Some(250.),
                },
                wind_80m: WindSample {
                    speed_ms: speed,
                    gust_ms: None,
                    direction_deg: None,
                },
                wind_120m: WindSample {
                    speed_ms: speed,
                    gust_ms: None,
                    direction_deg: None,
                },
            },
            ifs: IfsSky {
                at: now - age_s,
                fetched_at: now - age_s,
                visibility_m: Some(15_000.),
                weather_code: Some(1),
            },
        }
    }

    #[test]
    fn off_by_default_and_demo_uses_simulator_wind_without_blocking() {
        let now = 1_791_794_520;
        let w = Weather::default();
        assert_eq!(w.status(false, false, now), WeatherState::Off);
        assert_eq!(w.status(true, false, now), WeatherState::Demo);
        let demo = w.data_for(true, now).unwrap();
        assert_eq!(demo.icon.wind_10m.speed_ms, 3.0);
        assert!(!w.takeoff_blocked(&Settings::default(), false, true, now));
        assert!(!w.takeoff_blocked(&Settings::default(), true, true, now));
    }

    #[test]
    fn takeoff_block_requires_enabled_switch_fresh_data_and_limit() {
        let now = 1_791_794_520;
        let mut w = Weather {
            data: Some(sample(now, 8.0, 9.0, 0)),
            ..Default::default()
        };
        let mut settings = Settings {
            weather_enabled: true,
            weather_block_takeoff: true,
            ..Default::default()
        };
        assert!(w.takeoff_blocked(&settings, false, true, now));
        assert!(!w.takeoff_blocked(&settings, false, false, now));
        settings.weather_block_takeoff = false;
        assert!(!w.takeoff_blocked(&settings, false, true, now));
        settings.weather_block_takeoff = true;
        settings.weather_enabled = false;
        assert!(!w.takeoff_blocked(&settings, false, true, now));
        settings.weather_enabled = true;
        // 15 min and 61 min are no longer fresh.
        w.data = Some(sample(now, 8.0, 9.0, 15 * 60));
        assert!(!w.takeoff_blocked(&settings, false, true, now));
        w.data = Some(sample(now, 8.0, 9.0, 61 * 60));
        assert!(!w.takeoff_blocked(&settings, false, true, now));
        // Gust alone is a warning, not the limit.
        w.data = Some(sample(now, 7.9, 12.0, 0));
        assert!(!w.takeoff_blocked(&settings, false, true, now));
        w.data = Some(sample(now, 8.0, 8.0, 0));
        assert!(w.takeoff_blocked(&settings, false, true, now));
    }

    #[test]
    fn sky_labels_are_defined_for_every_wmo_group() {
        for code in [
            None,
            Some(0),
            Some(2),
            Some(3),
            Some(48),
            Some(55),
            Some(65),
            Some(75),
            Some(82),
            Some(99),
        ] {
            assert!(!sky_label(code).is_empty());
        }
        assert_eq!(sky_label(Some(0)), t("Despejado"));
    }

    #[test]
    fn ui_tick_off_spawns_no_network_job_and_diagnostics_have_no_coordinates() {
        let (mut app, _ctx) = crate::app::interaction::isolated_app();
        app.settings.weather_enabled = false;
        tick(&mut app);
        let now = now_secs();
        assert!(!app.weather.loading);
        assert!(app.weather.data.is_none());
        assert_eq!(app.weather.status(false, false, now), WeatherState::Off);
        let line = diagnostic_line(&app, now);
        assert!(line.contains("weather=off"));
        assert!(!line.contains("latitude"));
        assert!(!line.contains("longitude"));
        assert!(!line.contains(','));
    }

    #[test]
    fn ui_demo_tick_uses_simulator_wind_and_spawns_no_job() {
        let (mut app, ctx) = crate::app::interaction::isolated_app();
        app.toggle_demo(&ctx);
        assert!(app.demo.is_some());
        tick(&mut app);
        let now = now_secs();
        assert!(!app.weather.loading);
        assert!(app.weather.job.is_none());
        assert_eq!(app.weather.status(true, false, now), WeatherState::Demo);
        let data = app.weather.data_for(true, now).unwrap();
        assert_eq!(data.icon.wind_10m.speed_ms, 3.0);
        app.set_demo_profile(cometa_core::demo_sim::SimProfile::MeteorElrs);
        tick(&mut app);
        let calm = app.weather.data_for(true, now).unwrap();
        assert_eq!(calm.icon.wind_10m.speed_ms, 0.);
        assert_eq!(calm.icon.wind_10m.gust_ms, Some(0.));
        assert!(app.weather.job.is_none());
        app.demo.as_mut().unwrap().sim.meteor_wind = true;
        tick(&mut app);
        assert!(
            app.weather
                .data_for(true, now)
                .unwrap()
                .icon
                .wind_10m
                .speed_ms
                > 0.
        );
    }

    #[test]
    fn a_panicked_fetch_does_not_leave_the_panel_loading() {
        let mut w = Weather {
            seq: 3,
            loading: true,
            job: Some(std::thread::spawn(|| panic!("boom"))),
            ..Default::default()
        };
        while !w.job.as_ref().unwrap().is_finished() {
            std::thread::sleep(Duration::from_millis(5));
        }
        w.poll_job();
        assert!(!w.loading);
        assert!(w.error.is_some());
        assert!(w.last_attempt.is_some());
    }

    #[test]
    fn cancel_job_signals_the_running_fetch() {
        let mut w = Weather::default();
        let flag = Arc::new(AtomicBool::new(false));
        w.cancel = Some(flag.clone());
        w.job = Some(std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            (0, Ok(None))
        }));
        w.loading = true;
        w.cancel_job();
        assert!(flag.load(Ordering::Relaxed));
        assert!(!w.loading);
        assert!(w.job.is_none());
        assert!(w.cancel.is_none());
    }

    fn panel_lines(method: &str) -> Vec<(String, egui::Color32)> {
        let (mut app, ctx) = crate::app::interaction::isolated_app();
        app.snapshot.method = method.into();
        app.settings.weather_enabled = true;
        app.settings.weather_block_takeoff = true;
        app.weather.data = Some(sample(now_secs(), 9.0, 10.0, 0));
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| {
                settings(&mut app, ui);
                rail(&app, ui);
            },
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => {
                    let color = text
                        .galley
                        .job
                        .sections
                        .first()
                        .map(|section| section.format.color)
                        .unwrap_or(text.fallback_color);
                    Some((text.galley.text().to_string(), color))
                }
                _ => None,
            })
            .collect()
    }

    fn joined(lines: &[(String, egui::Color32)]) -> String {
        lines
            .iter()
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn neo_thresholds_and_block_are_only_for_neo_links() {
        let (mut app, _) = crate::app::interaction::isolated_app();
        for method in ["ble", "wifi", "udp"] {
            app.snapshot.method = method.into();
            assert!(neo_profile(&app), "{method}");
        }
        for method in ["crsf", "mavlink", "betaflight", "msp"] {
            app.snapshot.method = method.into();
            assert!(!neo_profile(&app), "{method}");
        }

        let neo = panel_lines("ble");
        let text = joined(&neo);
        assert!(text.contains("Neo 5/6/8 m/s"), "{text}");
        assert!(text.contains("Límite: viento ≥ 8 m/s"), "{text}");
        assert!(
            text.contains("Bloquear despegue con viento en el límite"),
            "{text}"
        );
        assert!(
            text.contains("El despegue está bloqueado por viento"),
            "{text}"
        );
        let wind = neo
            .iter()
            .find(|(line, _)| line.contains("Viento 10 m") && line.contains("Racha"))
            .unwrap();
        assert_eq!(wind.1, AMB);

        for method in ["crsf", "mavlink"] {
            let lines = panel_lines(method);
            let text = joined(&lines);
            assert!(text.contains("Viento 10 m"), "{method}: {text}");
            assert!(!text.contains("Neo "), "{method}: {text}");
            assert!(!text.contains("Límite:"), "{method}: {text}");
            assert!(!text.contains("media/racha/límite"), "{method}: {text}");
            assert!(!text.contains("Bloquear despegue"), "{method}: {text}");
            assert!(!text.contains("bloqueado por viento"), "{method}: {text}");
            let wind = lines
                .iter()
                .find(|(line, _)| line.contains("Viento 10 m") && line.contains("Racha"))
                .unwrap();
            assert_eq!(wind.1, TXT, "{method}");
        }
    }

    /// Demo must replace a real `data` reading and drop the in-flight `job`.
    /// A late result from that job must not come back.
    #[test]
    fn demo_replaces_real_data_and_drops_the_in_flight_job() {
        let (mut app, ctx) = crate::app::interaction::isolated_app();
        let now = now_secs();
        app.settings.weather_enabled = true;
        app.weather.data = Some(sample(now, 12.0, 14.0, 0));
        app.weather.loading = true;
        app.weather.seq = 4;
        let flag = Arc::new(AtomicBool::new(false));
        app.weather.cancel = Some(flag.clone());
        app.weather.job = Some(std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(30));
            (4, Ok(Some(sample(1_800_000_000, 12.0, 14.0, 0))))
        }));
        app.toggle_demo(&ctx);
        assert!(app.demo.is_some());
        tick(&mut app);
        assert!(flag.load(Ordering::Relaxed), "la demo cancela el job real");
        assert!(app.weather.job.is_none());
        assert!(!app.weather.loading);
        assert_eq!(
            app.weather.data.as_ref().unwrap().icon.wind_10m.speed_ms,
            3.0
        );
        std::thread::sleep(Duration::from_millis(50));
        tick(&mut app);
        assert!(app.weather.job.is_none());
        assert_eq!(
            app.weather.data.as_ref().unwrap().icon.wind_10m.speed_ms,
            3.0
        );
    }
}
