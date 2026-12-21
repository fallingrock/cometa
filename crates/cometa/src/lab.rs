//! Passive USB inventory. Only the explicit controls on the equipment page open devices.
use crate::{
    app::CometaApp,
    i18n::t,
    menu::{DeviceKind, Tab},
    theme::*,
    widgets,
};
use cometa_core::session::Stage;
use egui::{RichText, Ui, Vec2};
use std::time::Instant;

#[derive(Default)]
pub struct Lab {
    pub open: bool,
    started: Option<Instant>,
    first: Option<u128>,
    intervals: std::collections::VecDeque<u128>,
    last: Option<Instant>,
}

impl Lab {
    pub fn new() -> Self {
        Self {
            open: crate::preview_panel("lab"),
            ..Default::default()
        }
    }
    pub fn reset(&mut self, capture: bool) {
        *self = Self {
            open: self.open,
            started: capture.then(Instant::now),
            ..Default::default()
        };
    }
    pub fn frame(&mut self, now: Instant, prev: Option<Instant>) {
        if let Some(start) = self.started.take() {
            self.first = Some(now.duration_since(start).as_millis())
        }
        if let Some(prev) = prev {
            if self.intervals.len() >= 120 {
                self.intervals.pop_front();
            }
            self.intervals
                .push_back(now.duration_since(prev).as_millis());
        }
        self.last = Some(now);
    }
    fn p95(&self) -> Option<u128> {
        let mut v: Vec<_> = self.intervals.iter().copied().collect();
        v.sort_unstable();
        v.get(v.len().saturating_mul(95).div_ceil(100).saturating_sub(1))
            .copied()
    }
}
pub fn radio(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    !flight_controller(label)
        && ["elrs", "expresslrs", "crsf", "micro tx"]
            .iter()
            .any(|key| l.contains(key))
}
pub fn flight_controller(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    [
        "betaflight",
        "flight controller",
        "stm32 virtual com",
        "inav",
    ]
    .iter()
    .any(|key| l.contains(key))
        || cometa_core::ports::FC_VCP
            .iter()
            .any(|(vid, pid)| l.contains(&format!("{vid:04x}:{pid:04x}")))
}

pub fn discover(app: &mut CometaApp) {
    let idle = app.demo.is_none()
        && matches!(
            app.snapshot.stage,
            Stage::Idle | Stage::Error | Stage::Disconnected
        );
    let showing = app.menu_open && app.menu_tab == Tab::Connection;
    if !showing
        || app.connect_brand != "betafpv"
        || app.lab.open
        || app.demo.is_some()
        || app.capture.is_some()
    {
        app.capture_devices.cancel_auto_open();
    }
    app.crsf_ports.discover(
        DeviceKind::Serial,
        idle && (cfg!(windows) || showing),
        if showing { 1 } else { 4 },
    );
    // On macOS listing devices launches the FFmpeg CLI. Only do this on demand.
    app.capture_devices.discover(
        DeviceKind::Video,
        app.capture.is_none()
            && ((idle && (cfg!(windows) || (showing && matches!(app.connect_brand.as_str(), "" | "betafpv"))))
                // Windows: ELRS may already be live when the dongle is plugged in.
                || (cfg!(windows) && showing)),
        4,
    );
}
pub fn show(app: &CometaApp, ui: &mut Ui) {
    let s = &app.snapshot;
    let crsf = app.is_elrs();
    let live = crsf && s.stage == Stage::Live;
    let video = app.capture.is_some() && app.video_live;
    let lab = &app.lab;
    let ports = app.crsf_ports.devices();
    let device = |filter: fn(&str) -> bool| {
        ports
            .iter()
            .find(|(_, l)| filter(l))
            .map(|(id, l)| format!("{id} · {l}"))
    };
    let ms = |m: Option<u128>| m.map_or("—".into(), |v| format!("{v} ms"));
    let pending = || t("Sin confirmar").to_owned();
    let row = |ui: &mut Ui, name: &str, value: String, ok: bool| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            ui.add_sized(
                [144., 25.],
                egui::Label::new(RichText::new(t(name)).font(medium(FONT_BODY)).color(MUT))
                    .halign(egui::Align::Min),
            );
            ui.colored_label(if ok { GRN } else { AMB }, if ok { "●" } else { "○" });
            ui.label(RichText::new(value).font(mono(FONT_CAPTION)).color(TXT));
        });
    };
    ui.spacing_mut().item_spacing.y = 5.;
    widgets::section(ui, "Enlace y telemetría", |ui| {
        row(
            ui,
            "Dron",
            if live {
                t("Telemetría CRSF recibida").into()
            } else {
                device(flight_controller).unwrap_or_else(pending)
            },
            live,
        );
        row(
            ui,
            "Micro TX",
            if crsf {
                crate::i18n::text(&s.status_text)
            } else {
                device(radio).unwrap_or_else(pending)
            },
            live && s.link_health.is_some(),
        );
        row(
            ui,
            "Último paquete",
            if crsf {
                format!(
                    "{}  ·  RX {}   TX {}",
                    ms(s.link_age_s.map(|age| (age * 1000.) as u128)),
                    s.rx_packets,
                    s.tx_packets
                )
            } else {
                "—".into()
            },
            live,
        );
        row(
            ui,
            "Mando",
            app.pad_reading.map_or_else(pending, |p| {
                format!(
                    "L  {:+.2}  {:+.2}    R  {:+.2}  {:+.2}    LT {:.2}   RT {:.2}",
                    p.lx, p.ly, p.rx, p.ry, p.lt, p.rt
                )
            }),
            app.pad_reading.is_some(),
        );
        ui.colored_label(MUT,t("USB solo sugiere el equipo. La telemetría confirma un enlace, no el modelo del dron."));
    });
    ui.add_space(SPACE_2);
    widgets::section(ui, "Vídeo y tiempos", |ui| {
        let source = app.capture_devices.selected_video_text();
        let status = if video {
            app.last_rgb
                .as_ref()
                .map(|f| format!("{} × {}  ·  {:.1} fps", f.width, f.height, app.fps))
        } else {
            app.capture.as_ref().map(|_| t("Sin señal").to_owned())
        };
        row(
            ui,
            "HDMI / USB",
            match (source, status) {
                (Some(name), Some(status)) => format!("{name}  ·  {status}"),
                (Some(text), None) | (None, Some(text)) => text,
                (None, None) => pending(),
            },
            video,
        );
        row(ui, "Primer fotograma", ms(lab.first), lab.first.is_some());
        row(
            ui,
            "Último fotograma",
            ms(lab.last.map(|at| at.elapsed().as_millis())),
            video,
        );
        row(
            ui,
            "Intervalo P95",
            ms(lab.p95()),
            video && !lab.intervals.is_empty(),
        );
        ui.colored_label(MUT,t("Tiempos locales de visualización. El retardo de cámara a pantalla requiere una medición externa."));
        if video {
            if let Some(texture) = app.video_tex.as_ref() {
                ui.add(egui::Image::new(texture).max_size(Vec2::new(360., 196.)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_times_are_per_source() {
        let mut l = Lab::default();
        l.reset(true);
        let t = l.started.unwrap();
        l.frame(t, None);
        for n in 1..=140 {
            l.frame(t + std::time::Duration::from_millis(n), Some(t));
        }
        assert_eq!(l.p95(), Some(134));
        l.reset(false);
        assert_eq!(l.p95(), None);
        assert!(l.first.is_none());
    }
}
