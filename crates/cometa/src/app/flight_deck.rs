//! Inicio y cabina. Ninguna acción de navegación emite una orden de vuelo.
use super::*;
use crate::format::quantity;

pub(super) fn sample_age(seconds: Option<f64>) -> String {
    let seconds = seconds.filter(|s| *s >= 0.);
    match seconds {
        Some(s) if s >= 60. => quantity(Some((s / 60.).floor()), 0, "min"),
        Some(s) if s < 1. => quantity(Some(s * 1000.), 0, "ms"),
        _ => quantity(seconds, 1, "s"),
    }
}

impl CometaApp {
    pub(crate) fn at_start(&self) -> bool {
        self.demo.is_none()
            && self.capture.is_none()
            && self.controller.idle_for_demo()
            && self.auto_connect.is_none()
            && self.snapshot.stage == Stage::Idle
            && self.banner_stage == "idle"
    }

    pub(crate) fn show_start(&mut self) {
        if self.confirm.is_some() {
            return;
        }
        if self.demo.is_some() {
            if let Some(ctx) = self.pending_ctx.clone() {
                self.toggle_demo(&ctx);
            }
        } else if self.at_start() {
            self.menu_open = false;
        } else {
            // En una conexión activa nunca se simula estar desconectado.
            self.show_tab(Tab::Connection);
        }
    }
    pub(super) fn show_tab(&mut self, tab: Tab) {
        if tab == Tab::Connection {
            self.open_connection_picker();
            return;
        }
        self.menu_tab = tab;
        self.menu_open = true;
    }
}
