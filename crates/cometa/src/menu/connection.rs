//! Entry points share a passive chooser. A click authorizes only the devices
//! named on that row. Discovery, navigation and repaint never open a port.
use super::*;
use crate::i18n::{t, text};
use cometa_core::drivers::{capture, crsf};
use egui::{Color32, RichText};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Neo,
    Fpv,
    Bench,
    Mav,
}

impl Family {
    const ALL: [Self; 4] = [Self::Neo, Self::Fpv, Self::Bench, Self::Mav];

    fn key(self) -> &'static str {
        match self {
            Self::Neo => "dji",
            Self::Fpv => "betafpv",
            Self::Bench => "betaflight",
            Self::Mav => "mavlink",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Neo => "DJI Neo",
            Self::Fpv => "BETAFPV",
            Self::Bench => "Betaflight",
            Self::Mav => "MAVLink",
        }
    }
}

fn current_link(app: &CometaApp) -> Option<Family> {
    if app.banco.bench.active() {
        return Some(Family::Bench);
    }
    if app.controller.busy() {
        return Some(match app.controller.last_connect_kind.as_ref() {
            Some(ConnectKind::Crsf { .. }) => Family::Fpv,
            Some(ConnectKind::Mavlink { .. }) => Family::Mav,
            _ => Family::Neo,
        });
    }
    if format::in_link(app.snapshot.stage) || app.maybe_flying() {
        return Some(match app.snapshot.method.as_str() {
            "crsf" => Family::Fpv,
            "mavlink" => Family::Mav,
            _ => Family::Neo,
        });
    }
    None
}

// The Micro TX used on the Legion enumerates as a generic CP210x. Never
// silently probe it, a remembered COM number, an FC, or an arbitrary UART.
pub(super) fn radio_choice(ports: &[(String, String)]) -> Option<&str> {
    let mut possible = ports
        .iter()
        .filter(|(_, l)| !crate::lab::flight_controller(l));
    let (port, label) = possible.next()?;
    (!port.trim().is_empty()
        && possible.next().is_none()
        && (crate::lab::radio(label) || label.to_ascii_lowercase().contains("10c4:ea60")))
    .then_some(port.as_str())
}

fn capture_choice(picker: &DevicePicker) -> Option<&str> {
    let items = picker.devices();
    let id = capture::suggested_device(items)?;
    (picker.selection() == Some(id) && DevicePicker::video_name(items, id).is_some()).then_some(id)
}

fn connect_radio(app: &mut CometaApp, port: &str) {
    if app.demo.is_some() || current_link(app).is_some() || app.controller.busy() {
        return;
    }
    // The CRSF engine opens the port through `ports::abrir`, which applies the
    // same explicit-choice gate off the UI thread.
    app.connect(ConnectKind::Crsf {
        port: port.into(),
        baud: app.crsf_baud,
        arm_channel: app.crsf_arm_channel,
    });
}

/// Oldest port scan a click may rely on (the picker rescans every second).
const PORT_SCAN_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(3);

fn choose(app: &mut CometaApp, family: Family, radio: Option<&str>, video: Option<&str>) {
    if app.demo.is_some() || app.confirm.is_some() {
        return;
    }
    if let Some(active) = current_link(app) {
        if active == family {
            app.connect_brand = active.key().into();
            app.lab.open = false;
        }
        return;
    }
    app.connect_brand = family.key().into();
    match family {
        Family::Neo => app.connect(ConnectKind::Ble),
        Family::Fpv => {
            app.lab.open = false;
            if let Some(port) = radio {
                // The picker rescans every second while this page is open, so a
                // recent scan is the inventory. Never enumerate on the UI thread.
                if app.crsf_ports.scanned_within(PORT_SCAN_MAX_AGE)
                    && radio_choice(app.crsf_ports.devices()) == Some(port)
                {
                    connect_radio(app, port);
                } else {
                    app.crsf_ports.start(crsf::candidates);
                    app.toast("Elige un puerto", Tone::Warn);
                }
            } else {
                app.crsf_ports.discover(DeviceKind::Serial, true, 1);
            }
            if app.capture.is_none() && capture::AVAILABLE {
                if let Some(device) = video {
                    app.toggle_capture(device.into(), true);
                } else {
                    // A slow first scan may still be running when the user taps.
                    // Never schedule a future hotplug or a retry.
                    app.capture_devices.open_after_scan =
                        matches!(app.capture_devices.scan, DeviceScan::Searching(_));
                }
            }
        }
        Family::Bench => app.banco.connect_single(),
        Family::Mav => {
            let endpoint = app.mavlink_endpoint.trim();
            if !endpoint.is_empty() {
                app.connect(ConnectKind::Mavlink {
                    endpoint: endpoint.into(),
                });
            }
        }
    }
}

pub(super) fn header(app: &mut CometaApp, ui: &mut Ui) -> bool {
    let mut reset = false;
    ui.horizontal_centered(|ui| {
        let (back, _) = ui.allocate_exact_size(Vec2::new(118., TOUCH_MIN), Sense::hover());
        if crate::deck::action(
            ui,
            back,
            "back",
            "Volver",
            "",
            crate::deck::Surface::Button,
            15.,
        )
        .clicked()
        {
            app.open_connection_picker();
            reset = true;
            return;
        }
        let Some(family) = Family::ALL
            .into_iter()
            .find(|f| f.key() == app.connect_brand)
        else {
            return;
        };
        ui.add_space(SPACE_2);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
        widgets::brand(ui.painter(), family.key(), r.center(), 25., ICE);
        ui.label(
            RichText::new(family.name())
                .font(head(FONT_LEAD))
                .color(TXT),
        );
        if family == Family::Fpv {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if app.lab.open {
                    "Equipo"
                } else {
                    "Laboratorio"
                };
                if widgets::touch(
                    ui,
                    Vec2::new(ui.available_width().min(160.), TOUCH_MIN),
                    label,
                    "",
                    Kind::Normal,
                    FONT_SUB,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.lab.open = !app.lab.open;
                    reset = true;
                }
            });
        }
    });
    reset
}

pub(super) fn chooser(app: &mut CometaApp, ui: &mut Ui) {
    let active = current_link(app);
    let radio = radio_choice(app.crsf_ports.devices()).map(str::to_owned);
    let video = if app.capture.is_none() {
        capture_choice(&app.capture_devices).map(str::to_owned)
    } else {
        None
    };
    let compact = ui.clip_rect().height() < 390.;
    let room = ui.clip_rect().height();
    ui.spacing_mut().item_spacing.y = if compact { 5. } else { 10. };
    heading(
        ui,
        "Conectar dron",
        if active.is_some() {
            "Abre la sesión activa para desconectar antes de cambiar."
        } else if compact {
            ""
        } else {
            "Elige un equipo para iniciar la conexión."
        },
    );
    let row_h = ((room - if compact { 60. } else { 126. }) / 4.).clamp(52., 104.);
    for family in Family::ALL {
        let detail = match family {
            Family::Neo => "Bluetooth  +  Wi-Fi".to_string(),
            Family::Fpv => {
                let mut hint = String::from("Micro TX · ELRS");
                if let Some(port) = radio.as_deref() {
                    hint.push_str(&format!(" · {port}"));
                }
                if video.is_some() || app.capture.is_some() {
                    hint.push_str(" + HDMI");
                }
                hint
            }
            Family::Bench => t("Banco USB · solo lectura").to_owned(),
            Family::Mav => "ArduPilot / PX4 · UDP".into(),
        };
        let open = active == Some(family);
        let action = if open {
            t("Sesión activa")
        } else if active.is_some() {
            ""
        } else if family == Family::Fpv && radio.is_none() {
            t("Buscar")
        } else {
            t("Conectar")
        };
        // Changing the USB inventory during a press invalidates that click.
        let key = (
            family.key(),
            if family == Family::Fpv {
                (radio.as_deref(), video.as_deref())
            } else {
                (None, None)
            },
        );
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());
        let enabled = active.is_none() || open;
        let resp = ui.interact(
            r,
            ui.make_persistent_id(key),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                enabled,
                format!("{} · {detail} · {action}", family.name()),
            )
        });
        let highlight = enabled && (resp.hovered() || resp.has_focus());
        let p = ui.painter_at(r);
        let accent = if open {
            GRN
        } else if enabled {
            ICE
        } else {
            MUT
        };
        p.rect(
            r,
            RADIUS_PANEL,
            if highlight { G4 } else { G1 },
            Stroke::new(
                if highlight { 2. } else { 1. },
                if highlight || open { accent } else { G2 },
            ),
            StrokeKind::Inside,
        );
        let tight = r.width() < 540. || row_h < 74.;
        let mid = r.center().y;
        let x = r.left() + if tight { 27. } else { 46. };
        widgets::brand(
            &p,
            family.key(),
            Pos2::new(x, mid),
            if tight { 27. } else { 40. },
            accent,
        );
        let left = x + if tight { 26. } else { 43. };
        let (name_size, offset) = if tight {
            (FONT_BAR, 10.)
        } else {
            (FONT_H1, 13.)
        };
        p.text(
            Pos2::new(left, mid - offset),
            Align2::LEFT_CENTER,
            family.name(),
            head(name_size),
            if enabled { TXT } else { MUT },
        );
        let arrow = r.right() - if tight { 20. } else { 32. };
        if enabled {
            for dy in [-5., 5.] {
                p.line_segment(
                    [Pos2::new(arrow - 4., mid + dy), Pos2::new(arrow + 1., mid)],
                    Stroke::new(2., accent),
                );
            }
        }
        let button = p.layout_no_wrap(action.into(), medium(FONT_SUB), accent);
        let show_label = r.width() > 560. && button.size().x < r.width() * 0.32;
        let end = if show_label {
            let pos = Pos2::new(arrow - 18. - button.size().x, mid - button.size().y / 2.);
            p.galley(pos, button, accent);
            pos.x - 12.
        } else {
            arrow - 16.
        };
        let mut job = egui::text::LayoutJob::simple_singleline(
            detail,
            proportional(if tight { FONT_SUB } else { FONT_BODY }),
            MUT,
        );
        job.wrap.max_width = (end - left).max(1.);
        job.wrap.max_rows = 1;
        let hint = p.layout_job(job);
        let fits = !hint.elided;
        p.galley(
            Pos2::new(left, mid + offset - hint.size().y / 2.),
            hint,
            MUT,
        );
        if enabled
            && resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            // If a narrow layout hid the port, require a visible selection.
            choose(
                app,
                family,
                radio.as_deref().filter(|_| fits),
                video.as_deref().filter(|_| fits),
            );
            break;
        }
    }
}

fn device_title(ui: &mut Ui, icon: &str, name: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
        widgets::icon(ui.painter(), icon, r.center(), 26., ICE);
        ui.label(RichText::new(t(name)).font(head(FONT_H1)).color(TXT));
    });
}

fn note(ui: &mut Ui, message: &str, color: Color32) {
    ui.label(
        RichText::new(text(message))
            .font(proportional(FONT_SUB))
            .color(color),
    );
}

fn signal(ui: &mut Ui, message: &str, color: Color32) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(14.), Sense::hover());
        ui.painter().circle_filled(r.center(), 5., color);
        ui.label(
            RichText::new(text(message))
                .font(medium(FONT_BODY))
                .color(color),
        );
    });
}

fn button(ui: &mut Ui, label: &str, kind: Kind, enabled: bool) -> bool {
    widgets::touch(
        ui,
        Vec2::new(ui.available_width(), TOUCH_MIN),
        label,
        "",
        kind,
        FONT_BODY,
        0.,
        enabled,
    )
    .clicked()
}

fn angle_preview(app: &CometaApp, ui: &mut Ui) {
    use cometa_core::sticks::{XINPUT_LEFT_SHOULDER, XINPUT_RIGHT_SHOULDER};
    let Some(sample) = app.controller.gamepad.read_sample() else {
        return;
    };
    let pad = sample.reading;
    let cfg = &app.settings;
    let pitch = if cfg.mode == 1 { pad.ly } else { pad.ry };
    let response =
        |v, curve| 100. * crsf::lateral_response(v, cfg.deadzone, cfg.gain, cfg.expo, curve);
    // Magnitudes only. No TX, no inference about the FC's actual bank angle.
    let line = |name, curve| {
        format!(
            "{}   {:>2.0}% / {:>2.0}%",
            t(name),
            response(pad.rx.abs(), curve),
            response(pitch.abs(), curve)
        )
    };
    ui.label(
        RichText::new(t("Prueba en seco · alabeo / cabeceo"))
            .font(medium(FONT_SMALL))
            .color(MUT),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(line("Normal", false))
                .font(mono(FONT_SMALL))
                .color(TXT),
        );
        ui.label(
            RichText::new(line("ANGLE", true))
                .font(mono(FONT_SMALL))
                .color(ICE),
        );
        for (label, bit) in [("LB", XINPUT_LEFT_SHOULDER), ("RB", XINPUT_RIGHT_SHOULDER)] {
            let pressed = sample.cut_buttons & bit != 0;
            ui.label(
                RichText::new(format!("[{}] {label}", if pressed { "X" } else { " " }))
                    .font(mono(FONT_SMALL))
                    .color(if pressed { GRN } else { MUT }),
            );
        }
    });
}

pub(super) fn radio(app: &mut CometaApp, ui: &mut Ui) {
    device_title(ui, "link", "Micro TX ELRS");
    if app.demo.is_some() {
        note(ui, "Sal de la demo para conectar", MUT);
        return;
    }
    let link = current_link(app);
    if link == Some(Family::Fpv) {
        let s = &app.snapshot;
        let ready = app.is_elrs() && s.stage == Stage::Live && s.link_health.is_some();
        let pending = app.controller.busy() || !app.is_elrs();
        if pending {
            signal(ui, "Conectando…", ICE);
        } else {
            let known = s.betaflight_mode();
            let blocked = s.dry && !s.fc_ready_to_arm();
            let failed_hold = known.is_some_and(|mode| mode.name == "PHFL");
            signal(
                ui,
                &s.status_text,
                if ready && !blocked && !failed_hold {
                    GRN
                } else {
                    AMB
                },
            );
            if ready {
                if known.is_none() {
                    note(
                        ui,
                        "Esperando el modo de Betaflight. Armado bloqueado.",
                        AMB,
                    );
                } else if known.is_some_and(|mode| matches!(mode.name, "STAB" | "ANGL")) {
                    note(ui, "ANGLE nivela el dron. Altura y posición manuales.", MUT);
                } else if known.is_some_and(|mode| matches!(mode.name, "POSH" | "ALTH" | "PHFL")) {
                    note(ui, "Retención de posición sin confirmar.", AMB);
                }
            }
        }
        if let Some(ConnectKind::Crsf {
            port,
            baud,
            arm_channel,
        }) = &app.controller.last_connect_kind
        {
            ui.label(
                RichText::new(format!("{port}   ·   {baud}   ·   ARM CH{arm_channel}"))
                    .font(mono(FONT_SUB))
                    .color(MUT),
            );
        }
        if !pending && (ready || !s.dry) {
            if ready && s.dry && !s.crsf_gas.awaiting_disarm && s.fc_armed() == Some(false) {
                if let Some(osd) = s.osd.as_ref().filter(|_| s.osd_age_s.is_some()) {
                    note(
                        ui,
                        "En una mesa nivelada, comprueba que ambos ángulos se acercan a 0°.",
                        MUT,
                    );
                    ui.label(
                        RichText::new(format!("Roll {:+.1}°   Pitch {:+.1}°", osd.roll, osd.pitch))
                            .font(mono(FONT_SUB))
                            .color(TXT),
                    );
                }
                angle_preview(app, ui);
                if let Some(on) = widgets::switch(ui, "ANGLE progresivo", "Más respuesta al final del recorrido. Solo esta conexión. Sin cambios en gas ni giro.", app.crsf_angle_curve) {
                    app.crsf_angle_curve = on;
                }
            }
            app.elrs_button(ui);
            note(
                ui,
                "Gas mínimo no desarma. LB + RB durante 0,3 s desarma incluso en vuelo.",
                AMB,
            );
        } else if !pending && s.status_text == crsf::WAITING_FOR_MODULE {
            let time = (crsf::FIRST_FRAME_GRACE.as_secs_f64()
                - s.session_age_s.unwrap_or_default())
            .ceil()
            .max(0.);
            note(ui, &format!("{} · {time:.0} s", t("Tiempo restante")), MUT);
        }
        if button(
            ui,
            if pending { "Cancelar" } else { "Desconectar" },
            Kind::Normal,
            true,
        ) {
            app.disconnect();
        }
        return;
    }
    if link.is_some() {
        note(
            ui,
            "Abre la sesión activa para desconectar antes de cambiar.",
            AMB,
        );
        return;
    }
    let failed = app.is_elrs() && app.snapshot.stage == Stage::Error;
    if failed {
        let error = &app.snapshot.status_text;
        signal(ui, error, RED);
        match error.as_str() {
            crsf::NO_RESPONSE => note(ui, "Si ves 10.0.0.1 en el Micro TX, reinícialo y vuelve a conectar en cuanto aparezca el puerto.", TXT),
            crsf::INVALID_DATA => note(ui, "Comprueba el puerto y la velocidad del Micro TX.", TXT),
            _=>{}
        }
    } else {
        note(ui, "USB · 2,4 GHz · Control desactivado", MUT);
    }
    app.crsf_ports.show(ui, DeviceKind::Serial);
    let picker = &app.crsf_ports;
    let selected = picker
        .selection()
        .or_else(|| radio_choice(picker.devices()));
    if !picker.devices().is_empty()
        && picker
            .devices()
            .iter()
            .all(|(_, label)| crate::lab::flight_controller(label))
    {
        note(
            ui,
            "Solo se detecta la controladora. Para el banco USB elige Betaflight.",
            AMB,
        );
    }
    let label = if failed { "Reconectar" } else { "Conectar" };
    // Never use an unseen remembered port. Bind the press to the displayed port.
    let action = selected.map_or_else(
        || t(label).to_string(),
        |port| format!("{} · {port}", t(label)),
    );
    let clicked = ui
        .push_id(selected, |ui| {
            button(ui, &action, Kind::Primary, selected.is_some())
        })
        .inner;
    if clicked {
        if let Some(port) = selected.map(str::to_owned) {
            connect_radio(app, &port);
        }
    }
    angle_preview(app, ui);
    ui.collapsing(
        format!(
            "{}   ·   {}   ·   CH{}",
            t("Ajustes"),
            app.crsf_baud,
            app.crsf_arm_channel
        ),
        |ui| {
            ui.set_width(ui.available_width());
            elrs_choices(
                ui,
                "Canal ARM",
                &mut app.crsf_arm_channel,
                &[("CH5", 5), ("CH6", 6), ("CH7", 7), ("CH8", 8)],
            );
            elrs_choices(
                ui,
                "Velocidad (baudios)",
                &mut app.crsf_baud,
                &[
                    ("921k", cometa_core::crsf::BAUD_DEFAULT),
                    ("115k", 115_200),
                    ("400k", cometa_core::crsf::BAUD_ALT),
                ],
            );
        },
    );
}

pub(super) fn video(app: &mut CometaApp, ui: &mut Ui) {
    if !capture::AVAILABLE {
        note(
            ui,
            "Esta compilación necesita FFmpeg para abrir una capturadora.",
            AMB,
        );
        return;
    }
    if let Some(src) = &app.capture {
        let (detail, live) = crate::capture::status_detail(src, app.video_live, app.fps);
        signal(ui, &detail, if live { GRN } else { AMB });
        if live {
            if let Some(texture) = app.video_tex.as_ref() {
                let max = Vec2::new(
                    ui.available_width(),
                    (ui.clip_rect().height() * 0.32).clamp(90., 180.),
                );
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(texture).max_size(max));
                });
            }
        }
        ui.horizontal(|ui| {
            let w = if live {
                (ui.available_width() - ui.spacing().item_spacing.x) / 2.
            } else {
                ui.available_width()
            };
            if live
                && widgets::touch(
                    ui,
                    Vec2::new(w, TOUCH_MIN),
                    "Pantalla completa",
                    "F8",
                    Kind::Normal,
                    FONT_SUB,
                    0.,
                    true,
                )
                .clicked()
            {
                app.set_immersive(ui.ctx(), true);
            }
            if widgets::touch(
                ui,
                Vec2::new(w, TOUCH_MIN),
                "Cerrar vídeo",
                "",
                Kind::Ghost,
                FONT_SUB,
                0.,
                true,
            )
            .clicked()
            {
                app.toggle_capture(String::new(), false);
            }
        });
        if crate::capture::low_space_warning() {
            note(ui, crate::capture::low_space_text(), RED);
        }
    } else {
        note(ui, "P1 HD VRX  ·  HDMI → USB", MUT);
        app.capture_devices.show(ui, DeviceKind::Video);
        let device = app.capture_devices.selection();
        if ui
            .push_id(device, |ui| {
                button(ui, "Abrir vídeo", Kind::Normal, device.is_some())
            })
            .inner
        {
            if let Some(id) = device {
                app.toggle_capture(id.into(), true);
            }
        }
    }
    note(
        ui,
        "La captura tiene retardo. Usa las gafas para pilotar.",
        AMB,
    );
}

pub(super) fn betafpv(app: &mut CometaApp, ui: &mut Ui) {
    if app.lab.open {
        crate::lab::show(app, ui);
        return;
    }
    if app.capture_devices.open_after_scan && !app.capture_devices.scanning() {
        app.capture_devices.cancel_auto_open();
        if app.capture.is_none() {
            if let Some(id) = capture_choice(&app.capture_devices) {
                app.toggle_capture(id.into(), true);
            }
        }
    }
    pair(app, ui, radio, |app, ui| {
        device_title(ui, "camera", "Capturadora HDMI");
        video(app, ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_named_radio_or_legion_bridge_can_start_from_the_picker() {
        let tx = ("COM4".into(), "Silicon Labs CP210x (10c4:ea60)".into());
        let fc = ("COM5".into(), "USB 0483:5740".into());
        let other = ("COM6".into(), "USB 1234:5678".into());
        let named = ("COM7".into(), "ExpressLRS".into());
        assert_eq!(radio_choice(&[fc.clone(), tx.clone()]), Some("COM4"));
        assert_eq!(radio_choice(std::slice::from_ref(&named)), Some("COM7"));
        assert_eq!(radio_choice(&[fc]), None);
        assert_eq!(radio_choice(&[tx.clone(), other.clone()]), None);
        assert_eq!(radio_choice(&[tx, named]), None);
        assert_eq!(radio_choice(&[other]), None);
        assert_eq!(radio_choice(&[]), None);
    }

    #[test]
    fn opening_details_never_replaces_an_active_link_or_starts_a_second_session() {
        let (mut app, _) = crate::app::interaction::isolated_app();
        app.snapshot.stage = Stage::Live;
        app.snapshot.method = "crsf".into();
        app.snapshot.dry = true;
        app.open_connection_picker();
        choose(&mut app, Family::Neo, None, None);
        assert!(app.connect_brand.is_empty());
        choose(&mut app, Family::Fpv, None, None);
        assert_eq!(app.connect_brand, "betafpv");
        assert!(app.controller.last_connect_kind.is_none() && app.capture.is_none());
        assert_eq!(app.snapshot.stage, Stage::Live);
        assert!(app.snapshot.dry);
    }

    #[test]
    fn a_recent_scan_is_trusted_and_an_old_one_is_not_without_enumerating() {
        let radio = || {
            DeviceScan::Ready(vec![(
                "COM4".to_string(),
                "Silicon Labs CP210x (10c4:ea60)".to_string(),
            )])
        };
        let (mut app, _) = crate::app::interaction::isolated_app();
        app.crsf_ports.scan = radio();
        app.crsf_ports.last_scan = Some(std::time::Instant::now());
        app.open_connection_picker();
        choose(&mut app, Family::Fpv, Some("COM4"), None);
        assert!(matches!(
            app.controller.last_connect_kind,
            Some(ConnectKind::Crsf { .. })
        ));

        let (mut app, _) = crate::app::interaction::isolated_app();
        app.crsf_ports.scan = radio();
        app.crsf_ports.last_scan = Some(std::time::Instant::now() - PORT_SCAN_MAX_AGE * 2);
        app.open_connection_picker();
        choose(&mut app, Family::Fpv, Some("COM4"), None);
        assert!(app.controller.last_connect_kind.is_none());
    }

    #[test]
    fn multiple_ports_require_a_second_choice_and_never_default_to_bluetooth() {
        let (mut app, _) = crate::app::interaction::isolated_app();
        app.crsf_ports.scan = DeviceScan::Ready(vec![
            ("COM4".into(), "Silicon Labs (10c4:ea60)".into()),
            ("COM5".into(), "ELRS".into()),
        ]);
        app.crsf_ports.last_scan = Some(std::time::Instant::now());
        app.open_connection_picker();
        choose(&mut app, Family::Fpv, None, None);
        assert_eq!(app.connect_brand, "betafpv");
        assert!(app.controller.last_connect_kind.is_none() && app.capture.is_none());
        assert!(app.crsf_ports.selection().is_none());
    }

    #[test]
    fn an_integrated_camera_or_ambiguous_capture_never_opens_with_elrs() {
        let usb = ("id1".to_string(), "USB Video".to_string());
        let webcam = ("id2".into(), "Integrated Camera".into());
        let hdmi = ("id3".into(), "HDMI".into());
        let choice = |list: DeviceList| {
            let mut picker = DevicePicker::default();
            picker.accept(DeviceKind::Video, &list);
            picker.scan = DeviceScan::Ready(list);
            capture_choice(&picker).map(str::to_owned)
        };
        assert_eq!(choice(vec![webcam.clone()]), None);
        assert_eq!(choice(vec![webcam, usb.clone()]).as_deref(), Some("id1"));
        assert_eq!(choice(vec![hdmi, usb.clone()]), None);
        assert_eq!(choice(vec![("id1".into(), "Virtual".into()), usb]), None);
    }
}
