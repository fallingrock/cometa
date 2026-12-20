//! Inicio y cabina. Ninguna acción de navegación emite una orden de vuelo.
use super::*;
use crate::{
    brand,
    deck::{action, Surface::*},
    i18n::t,
};

fn sample_age(seconds: Option<f64>) -> String {
    match seconds.filter(|s| s.is_finite() && *s >= 0.) {
        Some(s) if s >= 60. => format!("{:.0} min", (s / 60.).floor()),
        Some(s) if s >= 1. => format!("{s:.1} s"),
        Some(s) => format!("{:.0} ms", s * 1000.),
        None => "—".into(),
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
        let status_w = p
            .layout_no_wrap(
                t("Sin conexión").to_string(),
                proportional(crate::theme::FONT_FIELD),
                MUT,
            )
            .size()
            .x;
        let status_right = off.x + 22. + status_w;
        let links = start_header(r, top, status_right);
        let link_top = if links.second_line { top + 50. } else { top };
        let link = |ui: &mut Ui, rect: Rect, icon, label| {
            action(ui, rect, icon, label, "", Bare, 15.).clicked()
        };
        if link(ui, links.autopilot, "orbit", "Autopilot") {
            self.show_tab(Tab::Autopilot);
        }
        if action(ui, links.hud, "video", "HUD", "", Bare, 15.)
            .on_hover_text(t("Diseño del HUD"))
            .clicked()
        {
            self.focus_hud = true;
            self.show_settings(menu::SettingsPage::Video);
        }
        p.vline(
            links.divider_x,
            link_top - 13. ..=link_top + 13.,
            Stroke::new(1., G2),
        );
        if link(ui, links.menu, "menu", "Menú") {
            self.menu_open = true;
        }
        p.text(
            Pos2::new(x, y(321.)),
            Align2::CENTER_CENTER,
            t("Enciende el dron y espera a que termine el autochequeo."),
            proportional(if compact { 16. } else { 18. }),
            MUT,
        );
        let (brand, profile) = match self.settings.last_transport.as_str() {
            "crsf" => ("betafpv", "ELRS"),
            "msp" => ("betaflight", "Betaflight"),
            "mavlink" => ("mavlink", "MAVLink"),
            "wifi" => ("dji", "Neo Wi-Fi"),
            "udp" => ("dji", "Neo UDP"),
            "ble" => ("dji", "Neo BLE"),
            _ => ("dji", ""),
        };
        let reconnect = match profile {
            "" => t("Conectar dron").to_owned(),
            "Neo BLE" | "Neo UDP" => format!("{} · {profile}", t("Conectar")),
            _ => format!("{} · {profile}", t("Conexión")),
        };
        let main = |dx| {
            Rect::from_center_size(
                Pos2::new(x + dx, y(409.)),
                Vec2::new(238., if compact { 52. } else { 60. }),
            )
        };
        if action(
            ui,
            main(-127.),
            if brand == "dji" && matches!(profile, "" | "Neo BLE") {
                "bluetooth"
            } else {
                "link"
            },
            &reconnect,
            "",
            Light,
            17.,
        )
        .clicked()
        {
            self.connect_brand = brand.into();
            if matches!(profile, "" | "Neo BLE") {
                self.connect(ConnectKind::Ble);
            } else if profile == "Neo UDP" {
                self.connect(ConnectKind::Udp);
            } else {
                self.show_tab(Tab::Connection);
            }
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
            ("vision", "Ejemplos en simulador", "F2"),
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
        let age_text = sample_age(age_s);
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
        let status = ui.interact(age, ui.scope_id().with("telemetry_age"), Sense::click());
        let description = t("Tiempo desde la última telemetría");
        status.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled(),
                format!("{description} · {}", sample_age(age_s)),
            )
        });
        if status.hovered() || status.has_focus() {
            p.rect_stroke(
                age.shrink(4.),
                RADIUS,
                Stroke::new(
                    if status.has_focus() { 2. } else { 1. },
                    if status.has_focus() { ACCENT } else { LINE },
                ),
                egui::StrokeKind::Inside,
            );
        }
        egui::Popup::menu(&status).show(|ui| {
            ui.set_width(344.);
            self.link_diagnostics(ui);
        });
        status
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(description);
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

    pub(crate) fn link_diagnostics(&self, ui: &mut Ui) {
        let s = &self.snapshot;
        let age = sample_age;
        ui.strong(format!(
            "{} · {} · {}",
            if s.method.is_empty() {
                t("Sin conexión").to_string()
            } else {
                s.method.to_uppercase()
            },
            t(self.settings.input_source.label_es()),
            t(if self.is_mavlink() || self.is_elrs() {
                if s.motors_running() {
                    "En vuelo"
                } else {
                    "En tierra"
                }
            } else if self.dry {
                "SEGURO"
            } else {
                "ARMADO"
            })
        ));
        let stale = self.demo.is_none() && s.batt.is_some() && s.stale_neo_battery();
        let dropped = s.video_dropped.saturating_add(s.video_queue_drops);
        let frame_age = self.last_frame_at.map(|at| at.elapsed().as_secs_f64());
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = SPACE_1;
            for (label, value, warning) in [
                (
                    "Enlace",
                    age(s.link_age_s),
                    s.link_age_s.is_some_and(|v| v > 1.),
                ),
                ("OSD", age(s.osd_age_s), false),
                ("Batería", age(s.battery_age_s), stale),
                ("Vídeo", format!("{:.1} fps", self.fps), s.video_recovering),
                ("Último fotograma", age(frame_age), false),
                ("Decodificados", s.video_decoded.to_string(), false),
                (
                    "Errores",
                    s.video_decode_errors.to_string(),
                    s.video_decode_errors > 0,
                ),
                ("Descartados", dropped.to_string(), false),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(t(label))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(value)
                                .font(mono(FONT_SMALL))
                                .color(if warning { AMB } else { TXT }),
                        );
                    });
                });
            }
        });
        if let Some(drops) = self.hevc_drops() {
            ui.label(format!(
                "HEVC · GPU {} · {} {} · {} {}",
                drops.frames_gpu,
                t("En espera de referencia"),
                drops.waiting,
                t("Sustituidos antes de mostrar"),
                drops.replaced
            ));
        }
        if crate::weather::neo_profile(self) && !s.motors_running() {
            if let Some(why) = self.preflight_block() {
                ui.colored_label(AMB, crate::i18n::text(why));
            }
        }
        if let Some(worker) = self.video_worker() {
            ui.label(if worker.stats.hw_mode.load(Ordering::Relaxed) == 1 {
                "D3D11VA"
            } else {
                "CPU"
            });
        }
        if s.video_recovering {
            ui.colored_label(AMB, t("Recuperando vídeo"));
        }
        if self.is_elrs() {
            ui.label(t(self.elrs_control_label()));
        } else if self.is_mavlink() {
            ui.label(t(
                "Sin validación de banco. Quitar SEGURO no arma ni despega.",
            ));
        } else if self.dry {
            ui.label(t("Bloquea el despegue. Un descenso activo continúa."));
        }
        if let Some(det) = &self.detection {
            ui.label(format!(
                "{} · {}",
                t("Descartados por antigüedad (>500 ms)"),
                det.late_frames()
            ));
        }
    }

    pub(super) fn draw_battery(&self, ui: &mut Ui, r: Rect) {
        let age = self
            .snapshot
            .link_health
            .as_ref()
            .and_then(|h| h.age_s)
            .or(self.snapshot.link_age_s);
        let lost =
            self.snapshot.stage == Stage::Live && age.is_some_and(|a| a.is_finite() && a > 4.);
        let stale = self.demo.is_none()
            && self.snapshot.batt.is_some()
            && self.snapshot.stale_neo_battery();
        let batt = self.snapshot.batt.filter(|_| !lost && !stale);
        let soc = batt.map(|b| b.soc);
        let fg = match battery_state(soc) {
            _ if stale => AMB,
            "ok" => GRN,
            "crit" => RED,
            "warn" => AMB,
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
            .on_hover_text(if stale {
                t("Batería sin datos recientes").to_owned()
            } else {
                format!("{} · {value}", t("Batería"))
            });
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

/// Home header geometry. Links are placed from the right edge and wrap to a
/// second line when the left status label and the links would collide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StartHeader {
    pub hud: Rect,
    pub autopilot: Rect,
    pub menu: Rect,
    pub divider_x: f32,
    pub second_line: bool,
}

pub(crate) fn start_header(r: Rect, top: f32, status_right: f32) -> StartHeader {
    const W_AUTOPILOT: f32 = 158.;
    const W_HUD: f32 = 118.;
    const W_MENU: f32 = 116.;
    const GAP: f32 = 8.;
    const H: f32 = 46.;
    let place = |y: f32| {
        let menu = Rect::from_center_size(
            Pos2::new(r.right() - 12. - W_MENU / 2., y),
            Vec2::new(W_MENU, H),
        );
        let divider_x = menu.left() - 10.;
        let mut right = divider_x - 12.;
        let mut rect = |w: f32| {
            let rect = Rect::from_min_max(
                Pos2::new(right - w, y - H / 2.),
                Pos2::new(right, y + H / 2.),
            );
            right = rect.left() - GAP;
            rect
        };
        let hud = rect(W_HUD);
        let autopilot = rect(W_AUTOPILOT);
        (autopilot, hud, menu, divider_x, autopilot.left())
    };
    let (autopilot, hud, menu, divider_x, left) = place(top);
    if left < status_right + 16. {
        let (autopilot, hud, menu, divider_x, _) = place(top + 50.);
        StartHeader {
            hud,
            autopilot,
            menu,
            divider_x,
            second_line: true,
        }
    } else {
        StartHeader {
            hud,
            autopilot,
            menu,
            divider_x,
            second_line: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.intersects(b)
    }

    #[test]
    fn start_header_calculates_links_from_the_right_edge_at_both_sizes() {
        for (w, h) in [(1280., 800.), (960., 600.)] {
            let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let top = r.top() + if h < 700. { 32. } else { 39. };
            let status_right = r.left() + 42. + 22. + 90.;
            let hd = start_header(r, top, status_right);
            assert!(!hd.second_line, "{w}x{h}");
            let all = [hd.autopilot, hd.hud, hd.menu];
            for (i, rect) in all.iter().enumerate() {
                assert!(rect.left() >= r.left(), "{w}x{h} link {i} left");
                assert!(rect.right() <= r.right(), "{w}x{h} link {i} right");
                for other in &all[i + 1..] {
                    assert!(
                        !overlaps(*rect, *other),
                        "{w}x{h} overlap {rect:?} {other:?}"
                    );
                }
            }
            assert!(hd.autopilot.left() > status_right, "{w}x{h} status overlap");
            assert!(hd.autopilot.right() <= hd.hud.left());
            assert!(hd.hud.right() <= hd.divider_x);
            assert!(hd.divider_x <= hd.menu.left());
        }
    }

    #[test]
    fn start_header_moves_links_to_a_second_line_when_narrow() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 600.));
        let hd = start_header(r, 32., 280.);
        assert!(hd.second_line);
        assert!(hd.autopilot.center().y > 70.);
        assert!(hd.autopilot.left() >= r.left());
        assert!(hd.menu.right() <= r.right());
    }
}
