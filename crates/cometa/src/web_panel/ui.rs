//! Settings screen for the local web panel (Ajustes → Sistema).

use crate::app::CometaApp;
use crate::theme::Tone;
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::settings::WebPanelScope;
use egui::{Color32, Pos2, Sense, Ui, Vec2};

pub(super) fn settings(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Panel web local", |ui| {
        let mut enabled = app.settings.web_panel_enabled;
        if let Some(on) = widgets::switch(
            ui,
            "Activar panel web local",
            "Consulta tus vuelos y estadísticas desde el navegador de este equipo o de otro dispositivo de tu red. Cometa lee tu diario; no sale nada a Internet.",
            enabled,
        ) {
            enabled = on;
            app.edit_settings(|s| s.web_panel_enabled = on);
            app.web_panel.sync(&app.settings);
        }
        if !enabled {
            ui.label(
                egui::RichText::new(crate::i18n::text(
                    "Desactivado. Al activarlo, Cometa empieza a escuchar solo en este equipo (en el puerto configurado) hasta que elijas otro alcance.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );
            ui.label(
                egui::RichText::new(crate::i18n::text(
                    "Solo lectura: la web permite ver vuelos, rutas y estadísticas, pero no volar, grabar ni cambiar ajustes del dron. Se puede apagar en cualquier momento y los dispositivos revocados dejan de entrar.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );
            return;
        }
        ui.label(
            egui::RichText::new(crate::i18n::text(
                "Solo lectura: la web permite ver vuelos, rutas y estadísticas, pero no volar, grabar ni cambiar ajustes del dron. Se puede apagar en cualquier momento y los dispositivos revocados dejan de entrar.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        let mut port = app.settings.web_panel_port as u32;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::t("Puerto"))
                    .font(medium(FONT_LABEL))
                    .color(TXT),
            );
            let changed = ui
                .add(
                    egui::DragValue::new(&mut port)
                        .range(1024..=65535)
                        .speed(1.0),
                )
                .changed();
            if changed && app.settings.web_panel_port != port as u16 {
                app.edit_settings(|s| s.web_panel_port = port as u16);
                // `sync` waits for the value to settle; come back right after.
                ui.ctx().request_repaint_after(
                    super::PORT_SETTLE + std::time::Duration::from_millis(50),
                );
            }
        });
        ui.label(
            egui::RichText::new(crate::i18n::t("Alcance"))
                .font(medium(FONT_LABEL))
                .color(TXT),
        );
        let scopes = [
            (WebPanelScope::Local, crate::i18n::t("Solo este equipo")),
            (WebPanelScope::Lan, crate::i18n::t("Red local")),
            (WebPanelScope::Tailscale, crate::i18n::t("Tailscale")),
        ];
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for (scope, label) in scopes {
                let selected = app.settings.web_panel_scope == scope;
                if widgets::pill_button(
                    ui,
                    label,
                    if selected {
                        Kind::Selected
                    } else {
                        Kind::Normal
                    },
                    true,
                )
                .clicked()
                    && !selected
                {
                    picked = Some(scope);
                }
            }
        });
        if let Some(scope) = picked {
            app.edit_settings(|s| s.web_panel_scope = scope);
            app.web_panel.sync(&app.settings);
        }
        let description = match app.settings.web_panel_scope {
            WebPanelScope::Local => {
                "Solo responde a peticiones de este ordenador (127.0.0.1). No necesita código ni emparejamiento."
            }
            WebPanelScope::Lan => {
                "Responde en los adaptadores de esta red. Cualquier dispositivo de la red con el código puede entrar. Windows pedirá permitir la conexión la primera vez. El router no abre ningún puerto."
            }
            WebPanelScope::Tailscale => {
                "Responde solo en la interfaz de Tailscale. Cifrado y reservado a los dispositivos de tu tailnet."
            }
        };
        ui.label(
            egui::RichText::new(crate::i18n::text(description))
                .font(proportional(FONT_SMALL))
                .color(MUT),
        );
        if let Some(error) = app.web_panel.last_error().map(str::to_string) {
            ui.label(
                egui::RichText::new(crate::i18n::text(format!(
                    "Error al iniciar el panel: {error}"
                )))
                .font(proportional(FONT_LABEL))
                .color(RED),
            );
        }
        if let Some(url) = app.web_panel.display_url() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("{}  {url}", crate::i18n::t("Activo")))
                        .font(mono(FONT_LABEL))
                        .color(GRN),
                );
                if widgets::pill_button(ui, crate::i18n::t("Copiar enlace"), Kind::Ghost, true)
                    .clicked()
                {
                    let ok = crate::clipboard::copy_text(&url);
                    app.toast(
                        if ok {
                            crate::i18n::t("Enlace copiado")
                        } else {
                            crate::i18n::t("No se pudo copiar el enlace")
                        },
                        if ok { Tone::Ok } else { Tone::Warn },
                    );
                }
                if widgets::pill_button(ui, crate::i18n::t("Abrir aquí"), Kind::Primary, true)
                    .clicked()
                {
                    open_local_url(&url);
                }
            });
            if app.settings.web_panel_scope != WebPanelScope::Local {
                if let Some(code) = app.web_panel.pairing_code() {
                    ui.add_space(SPACE_2);
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Emparejar otro dispositivo"))
                            .font(medium(FONT_LABEL))
                            .color(TXT),
                    );
                    let spaced = format!("{} {}", &code[..3], &code[3..]);
                    ui.label(
                        egui::RichText::new(spaced)
                            .font(mono_bold(FONT_KPI))
                            .color(TXT),
                    );
                    if let Some(pair_url) = app.web_panel.pairing_url() {
                        draw_qr(ui, &pair_url);
                    }
                    ui.label(
                        egui::RichText::new(crate::i18n::text(
                            "Escanea el código QR o escríbelo en el navegador del móvil o de la tableta. Solo hace falta la primera vez; caduca al apagar el panel.",
                        ))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                    );
                }
                ui.add_space(SPACE_2);
                ui.label(
                    egui::RichText::new(crate::i18n::t("Dispositivos emparejados"))
                        .font(medium(FONT_LABEL))
                        .color(TXT),
                );
                let devices = app.web_panel.devices();
                if devices.is_empty() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Sin dispositivos emparejados"))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                for device in devices {
                    ui.horizontal_wrapped(|ui| {
                        let online = now.saturating_sub(device.last_seen) < 120;
                        let text = if online {
                            format!("{} · {}", device.name, crate::i18n::t("Conectado"))
                        } else {
                            device.name.clone()
                        };
                        ui.label(
                            egui::RichText::new(text)
                                .font(medium(FONT_LABEL))
                                .color(TXT),
                        );
                        if widgets::pill_button(ui, crate::i18n::t("Revocar"), Kind::Danger, true)
                            .clicked()
                        {
                            app.web_panel.revoke(&device.id);
                        }
                    });
                }
            }
        } else if app.web_panel.last_error().is_none() {
            ui.label(
                egui::RichText::new(crate::i18n::text("Iniciando el panel…"))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
            );
        }
    });
    super::cloud::settings(app, ui);
}

pub(super) fn open_external(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    open_url(url)
}

fn draw_qr(ui: &mut Ui, data: &str) {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(data.as_bytes(), qrcode::EcLevel::M)
    else {
        return;
    };
    let width = code.width();
    let colors = code.to_colors();
    let side = 172.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, RADIUS, Color32::WHITE);
    let quiet = 2usize;
    let modules = (width + quiet * 2) as f32;
    let module = (side / modules).floor().max(1.0);
    let offset = Pos2::new(
        rect.center().x - module * width as f32 / 2.0,
        rect.center().y - module * width as f32 / 2.0,
    );
    let dark = G0;
    for y in 0..width {
        for x in 0..width {
            if colors[y * width + x] == qrcode::Color::Dark {
                let min = Pos2::new(offset.x + x as f32 * module, offset.y + y as f32 * module);
                painter.rect_filled(
                    egui::Rect::from_min_size(min, Vec2::splat(module.max(2.0))),
                    0.0,
                    dark,
                );
            }
        }
    }
}

fn open_local_url(url: &str) -> bool {
    if !url.starts_with("http://") || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    open_url(url)
}

fn open_url(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().is_ok()
}
