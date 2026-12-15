//! Inicio y cabina. Ninguna acción de navegación emite una orden de vuelo.
use super::*;
use crate::{
    brand,
    deck::{action, Surface::*},
    i18n::t,
};

impl CometaApp {
    pub(super) fn at_start(&self) -> bool {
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
        self.menu_tab = tab;
        self.menu_open = true;
    }
    pub(super) fn draw_start(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        p.rect_filled(r, 0., G0);
        let x = r.center().x;
        let y = |k: f32| r.top() + r.height() * k / 800.;
        let compact = r.height() < 700. || r.width() < 1100.;
        let scaling = (r.height() / 800.).clamp(0.76, 1.08);
        let horizon = Rect::from_min_max(Pos2::new(r.left(), y(352.)), r.max);
        brand::hills(&p, horizon);
        brand::signature(
            &p,
            Rect::from_center_size(Pos2::new(x, y(214.)), Vec2::new(426., 118.) * scaling),
        );
        let top = r.top() + if compact { 32. } else { 39. };
        let off = Pos2::new(r.left() + 42., top);
        widgets::icon(&p, "wifi-off", off, 21., DIM);
        p.text(
            off + Vec2::new(22., 0.),
            Align2::LEFT_CENTER,
            t("Sin conexión"),
            proportional(crate::theme::FONT_FIELD),
            MUT,
        );
        let link = |ui: &mut Ui, dx: f32, w: f32, icon, label| {
            action(
                ui,
                Rect::from_center_size(Pos2::new(r.right() - dx, top), Vec2::new(w, 46.)),
                icon,
                label,
                "",
                Bare,
                15.,
            )
            .clicked()
        };
        if link(ui, 355., 158., "orbit", "Autopilot") {
            self.show_tab(Tab::Autopilot);
        }
        if link(ui, 208., 128., "settings", "Ajustes") {
            self.show_tab(Tab::Settings);
        }
        p.vline(
            r.right() - 132.,
            top - 13. ..=top + 13.,
            Stroke::new(1., G2),
        );
        if link(ui, 68., 116., "menu", "Menú") {
            self.menu_open = true;
        }
        p.text(
            Pos2::new(x, y(321.)),
            Align2::CENTER_CENTER,
            t("Enciende el dron y espera a que termine el autochequeo."),
            proportional(if compact { 16. } else { 18. }),
            MUT,
        );
        let main = |dx| {
            Rect::from_center_size(
                Pos2::new(x + dx, y(409.)),
                Vec2::new(238., if compact { 52. } else { 60. }),
            )
        };
        if action(
            ui,
            main(-127.),
            "bluetooth",
            "Conectar dron",
            "",
            Light,
            17.,
        )
        .clicked()
        {
            self.connect_brand = "dji".into();
            self.connect(ConnectKind::Ble);
        }
        if action(ui, main(127.), "link", "Otros enlaces", "", Button, 17.).clicked() {
            self.show_tab(Tab::Connection);
        }
        if action(
            ui,
            Rect::from_center_size(Pos2::new(x, y(483.)), Vec2::new(326., 46.)),
            "pad",
            "Volar en simulador",
            "F9",
            Bare,
            16.,
        )
        .clicked()
        {
            self.toggle_demo(ui.ctx());
        }
        let w = (r.width() - 64.).min(1056.);
        let bottom = r.bottom() - if compact { 48. } else { 58. };
        p.hline(x - w * 0.5..=x + w * 0.5, bottom - 46., Stroke::new(1., G2));
        for (i, (icon, title, key)) in [
            ("history", "Misiones", "F4"),
            ("map", "Estudio de mapas", "⇧ M"),
            ("vision", "Ejemplos de visión", "F2"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = Rect::from_center_size(
                Pos2::new(x + (i as f32 - 1.) * w / 3., bottom),
                Vec2::new(w / 3., 58.),
            );
            if i > 0 {
                p.vline(
                    row.left(),
                    bottom - 18. ..=bottom + 18.,
                    Stroke::new(1., LINE),
                );
            }
            if action(
                ui,
                row.shrink2(Vec2::new(8., 0.)),
                icon,
                title,
                if i == 2 { "" } else { key },
                Bare,
                16.,
            )
            .clicked()
            {
                match i {
                    0 => self.show_tab(Tab::Replay),
                    1 => self.map_studio.toggle(),
                    _ => {
                        self.toggle_demo(ui.ctx());
                        if self.demo.is_some() {
                            self.set_demo_video(String::new());
                        }
                    }
                }
            }
        }
    }
    pub(super) fn draw_topbar(&mut self, ui: &mut Ui, frame: deck::Frame) {
        let [brand_rect, link, clock, ap, age, battery, menu] = frame.slots();
        let p = ui.painter_at(frame.top);
        for at in [brand_rect.right(), menu.left()] {
            p.vline(at, frame.top.y_range(), Stroke::new(1., G2));
        }
        for at in [link.right(), age.right()] {
            p.vline(
                at,
                frame.top.center().y - 13. ..=frame.top.center().y + 13.,
                Stroke::new(1., G2),
            );
        }
        p.hline(
            frame.top.x_range(),
            frame.top.bottom() - 0.5,
            Stroke::new(1., G2),
        );
        if brand::wordmark(ui, brand_rect, frame.compact).clicked() {
            self.show_start();
        }
        let src = if self.demo.is_some() {
            "Simulador"
        } else if self.capture.is_some() {
            "HDMI"
        } else {
            format::driver_badge(&self.snapshot.method, false)
        };
        let mid = |r: Rect| r.shrink2(Vec2::new(2., 11.));
        let (title, _, _) = format::connection_summary(
            Some(&self.snapshot),
            &self.banner_stage,
            &self.banner_text,
            self.video_live,
            self.fps,
        );
        let detail =
            format::chip_summary(&title, Some(&self.snapshot), &self.banner_stage, self.fps);
        if action(
            ui,
            mid(link),
            if self.demo.is_some() { "pad" } else { "link" },
            src,
            "",
            Bare,
            15.,
        )
        .on_hover_text(format!(
            "{} · {}",
            crate::i18n::text(detail),
            t("Abrir Conexión (F1)")
        ))
        .clicked()
        {
            if self.is_elrs() {
                self.connect_brand = "betafpv".into();
            }
            self.show_tab(Tab::Connection);
        }
        let errors = self.log_counts.1.saturating_sub(self.errs_seen);
        let time = fmt_clock(self.snapshot.flight_time_s);
        if action(
            ui,
            mid(clock),
            "log",
            &time,
            "",
            if errors > 0 { Cut } else { Bare },
            17.,
        )
        .on_hover_text(t("Registro"))
        .clicked()
        {
            self.show_tab(Tab::Log);
        }
        let ap = ap.shrink2(Vec2::new(0., 11.));
        let guide = self.guide_label();
        if action(
            ui,
            ap,
            "orbit",
            guide.unwrap_or("Autopilot"),
            "",
            if guide.is_some() { Live } else { Ice },
            16.,
        )
        .on_hover_text("Autopilot · F10")
        .clicked()
        {
            self.show_tab(Tab::Autopilot);
        }
        let age_s = self
            .snapshot
            .link_age_s
            .filter(|n| n.is_finite() && *n >= 0.);
        let age_text = match age_s {
            Some(v) if v >= 1. => format!("{v:.1} s"),
            Some(v) => format!("{:.0} ms", v * 1000.),
            None => "—".into(),
        };
        let tone = match age_s {
            Some(v) if v > 1. => RED,
            Some(_) => GRN,
            None => DIM,
        };
        let c = age.center();
        for i in 0..4 {
            let h = 5. + 4.5 * i as f32;
            p.rect_filled(
                Rect::from_min_size(
                    c + Vec2::new(-46. + 6. * i as f32, 10. - h),
                    Vec2::new(4., h),
                ),
                1.,
                tone,
            );
        }
        p.text(
            c - Vec2::new(15., 0.),
            Align2::LEFT_CENTER,
            age_text,
            mono_bold(crate::theme::FONT_TITLE),
            tone,
        );
        ui.interact(age, ui.scope_id().with("telemetry_age"), Sense::hover())
            .on_hover_text(t("Tiempo desde la última telemetría"));
        self.draw_battery(ui, battery);
        let update = matches!(
            self.updater.state(),
            cometa_core::update::UpdateState::Available(_)
        );
        let new_version = update
            && !self.menu_open
            && !self.update_prompt.announced()
            && self.demo.is_none()
            && !self.update_blocked();
        if action(
            ui,
            mid(menu),
            "menu",
            if new_version { "Novedad" } else { "Menú" },
            "",
            Bare,
            17.,
        )
        .on_hover_text(t("Abrir o cerrar el menú (M)"))
        .clicked()
        {
            if new_version {
                self.show_settings(menu::SettingsPage::System);
            } else {
                self.menu_open = !self.menu_open;
            }
        }
    }

    pub(super) fn draw_battery(&self, ui: &mut Ui, r: Rect) {
        let lost =
            self.snapshot.stage == Stage::Live && self.snapshot.link_age_s.unwrap_or(0.) > 4.;
        let batt = self.snapshot.batt.filter(|_| !lost);
        let soc = batt.map(|b| b.soc);
        let fg = match battery_state(soc) {
            "ok" => GRN,
            "warn" | "crit" => RED,
            _ => DIM,
        };
        let p = ui.painter_at(r);
        let b = Rect::from_center_size(r.center() - Vec2::new(33., 0.), Vec2::new(34., 20.));
        p.rect_stroke(b, 3., Stroke::new(1.7, fg), StrokeKind::Inside);
        p.vline(
            b.right() + 3.,
            b.center().y - 4. ..=b.center().y + 4.,
            Stroke::new(2.5, fg),
        );
        if let Some(s) = soc {
            let fill = b.shrink(4.);
            p.rect_filled(
                fill.with_max_x(fill.left() + fill.width() * (s.min(100) as f32 / 100.)),
                1.,
                fg,
            );
        }
        let label = soc.map_or_else(|| "—".into(), |s| format!("{s} %"));
        p.text(
            r.center() - Vec2::new(6., 0.),
            Align2::LEFT_CENTER,
            label,
            mono_bold(crate::theme::FONT_BAR),
            fg,
        );
        let value = batt.map_or_else(
            || "—".to_owned(),
            |b| format!("{:.2} V", b.voltage_mv as f64 / 1000.),
        );
        ui.interact(r, ui.scope_id().with("battery"), Sense::hover())
            .on_hover_text(format!("{} · {value}", t("Batería")));
    }
    pub(super) fn draw_mode(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let sport = self.snapshot.sport_mode;
        if widgets::touch(
            ui,
            Vec2::new(w, h),
            if sport { "Sport" } else { "Normal" },
            &format!("{:.0} %", self.snapshot.gain * 100.),
            if sport { Kind::Selected } else { Kind::Normal },
            14.,
            0.,
            true,
        )
        .on_hover_text(format!(
            "{} · {}",
            format::mode_chip(Some(&self.snapshot)),
            t("Cambiar SPORT / NORMAL (Tab)")
        ))
        .clicked()
        {
            self.toggle_sport();
        }
    }
}
impl CometaApp {
    pub(super) fn stream_action(&mut self, ui: &mut Ui, area: Rect) {
        let (label, surface) = if self.stream.interrupted() {
            ("Corte simulado", Cut)
        } else if self.stream.live() {
            ("Directo simulado", Live)
        } else {
            ("Emitir", Ice)
        };
        if action(ui, area, "radio", label, "", surface, 15.)
            .on_hover_text(format!("{} · ⇧ E", t("Simulación local")))
            .clicked()
        {
            self.show_settings(menu::SettingsPage::Stream);
        }
    }
}
