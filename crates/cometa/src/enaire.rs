//! Capa de zonas UAS de ENAIRE: estado, textura del mapa y página de Ajustes.
use crate::{
    app::{open_url, CometaApp},
    i18n::t,
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::{
    atlas::{self, cartography::View},
    cred,
    enaire::{self, Dataset, Layer, Zone},
    Settings,
};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use std::{path::PathBuf, sync::Arc, thread::JoinHandle, time::Duration};

type UpdateJob = JoinHandle<Result<Dataset, String>>;
type PositionRow = (&'static str, Option<[f64; 2]>, Option<String>);
type RenderJob = ((View, [bool; 3]), JoinHandle<Option<enaire::Rendered>>);

struct Frame {
    view: View,
    mask: [bool; 3],
    texture: TextureHandle,
}

pub struct Enaire {
    root: PathBuf,
    pub data: Option<Arc<Dataset>>,
    loading: Option<JoinHandle<Option<Dataset>>>,
    updating: Option<UpdateJob>,
    pub error: String,
    mask: [bool; 3],
    frame: Option<Frame>,
    rendering: Option<RenderJob>,
}

impl Default for Enaire {
    fn default() -> Self {
        Self::new()
    }
}

impl Enaire {
    pub fn new() -> Self {
        let root = cred::config_dir().join("enaire");
        let dir = root.clone();
        let loading = std::thread::Builder::new()
            .name("cometa-enaire-load".into())
            .spawn(move || enaire::load(&dir))
            .ok();
        Self {
            root,
            data: None,
            loading,
            updating: None,
            error: String::new(),
            mask: [true, true, true],
            frame: None,
            rendering: None,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.loading.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Ok(data) = self.loading.take().unwrap().join() {
                self.data = data.map(Arc::new);
                self.frame = None;
            }
        }
        if self.updating.as_ref().is_some_and(JoinHandle::is_finished) {
            match self.updating.take().unwrap().join() {
                Ok(Ok(data)) => {
                    self.data = Some(Arc::new(data));
                    self.frame = None;
                    self.error.clear();
                }
                Ok(Err(e)) => self.error = e,
                Err(_) => self.error = t("No se pudieron descargar las zonas").into(),
            }
        }
        if self.loading.is_some()
            || self.updating.is_some()
            || self
                .rendering
                .as_ref()
                .is_some_and(|(_, j)| !j.is_finished())
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub fn start_update(&mut self) {
        if self.updating.is_some() {
            return;
        }
        self.error.clear();
        let dir = self.root.clone();
        self.updating = std::thread::Builder::new()
            .name("cometa-enaire-update".into())
            .spawn(move || enaire::download(&dir))
            .ok();
    }

    /// Copia la visibilidad desde Ajustes. Ocultar una capa invalida la textura.
    pub fn sync(&mut self, s: &Settings) {
        let show = s.enaire_show;
        let mask = [
            show && s.enaire_aero,
            show && s.enaire_urbano,
            show && s.enaire_infra,
        ];
        if mask != self.mask {
            self.mask = mask;
            self.frame = None;
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn active_mask(&self) -> [bool; 3] {
        self.mask
    }

    /// Textura de zonas + etiquetas, bajo la trayectoria y los marcadores.
    pub fn paint(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        center: atlas::Point,
        span: f64,
    ) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        if !self.mask.iter().any(|b| *b) || rect.width() < 1. || rect.height() < 1. {
            return;
        }
        let Some(data) = self.data.clone() else {
            return;
        };
        let ppp = ctx.pixels_per_point().max(0.5);
        let fit = (4096. / (rect.width() * ppp).max(1.))
            .min(2560. / (rect.height() * ppp).max(1.))
            .min(1.);
        let target = View {
            center,
            span,
            width: ((rect.width() * ppp * fit).round() as u32).max(1),
            height: ((rect.height() * ppp * fit).round() as u32).max(1),
        };
        let current = self
            .frame
            .as_ref()
            .is_some_and(|f| f.view == target && f.mask == self.mask);
        if self
            .rendering
            .as_ref()
            .is_some_and(|(_, j)| j.is_finished())
        {
            let ((_, mask), job) = self.rendering.take().unwrap();
            if let Ok(Some(r)) = job.join() {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [r.view.width as usize, r.view.height as usize],
                    &r.rgba,
                );
                let texture = ctx.load_texture("enaire-zones", image, egui::TextureOptions::LINEAR);
                self.frame = Some(Frame {
                    view: r.view,
                    mask,
                    texture,
                });
            }
        }
        if !current
            && self.rendering.is_none()
            && self
                .frame
                .as_ref()
                .is_none_or(|f| f.view != target || f.mask != self.mask)
        {
            let mask = self.mask;
            let key = (target, mask);
            self.rendering = std::thread::Builder::new()
                .name("cometa-enaire-paint".into())
                .spawn(move || enaire::render_overlay(&data, mask, target, ppp))
                .ok()
                .map(|job| (key, job));
        }
        if let Some(f) = &self.frame {
            let width = (f.view.span / span) as f32 * rect.width();
            let height = width * f.view.height as f32 / f.view.width as f32;
            let center_px = rect.center()
                + Vec2::new(
                    ((f.view.center[0] - center[0]) / span * rect.width() as f64) as f32,
                    ((center[1] - f.view.center[1]) / span * rect.width() as f64) as f32,
                );
            painter.image(
                f.texture.id(),
                Rect::from_center_size(center_px, Vec2::new(width, height)),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
        }
        if let Some(data) = self.data.as_deref() {
            self.paint_labels(painter, rect, center, span, data);
        }
    }

    fn paint_labels(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        center: atlas::Point,
        span: f64,
        data: &Dataset,
    ) {
        if span > 320_000. {
            return;
        }
        let scale = rect.width() as f64 / span;
        let mut busy: Vec<Rect> = Vec::new();
        for zone in data.show(self.mask) {
            if zone.name.trim().is_empty() || busy.len() >= 28 {
                continue;
            }
            let mid_lat = (zone.bbox[1] + zone.bbox[3]) * 0.5;
            let mid_lon = (zone.bbox[0] + zone.bbox[2]) * 0.5;
            let [x, y] = atlas::project([mid_lat, mid_lon]);
            let pos = rect.center()
                + Vec2::new(
                    ((x - center[0]) * scale) as f32,
                    ((center[1] - y) * scale) as f32,
                );
            if !rect.shrink2(Vec2::new(8., 42.)).contains(pos) {
                continue;
            }
            let (w, h) = (
                (zone.bbox[2] - zone.bbox[0]) * scale,
                (zone.bbox[3] - zone.bbox[1]) * scale,
            );
            if w < 26. || h < 14. {
                continue;
            }
            let title: String = zone.title().chars().take(30).collect();
            let color = layer_color(zone.layer);
            let galley = painter.layout_no_wrap(title, medium(FONT_SMALL), color);
            let box_ = Rect::from_center_size(pos, galley.size() + Vec2::new(10., 4.));
            if busy.iter().any(|b| b.intersects(box_.expand(2.))) {
                continue;
            }
            busy.push(box_);
            painter.rect_filled(box_, 3., Color32::from_black_alpha(205));
            painter.rect_stroke(
                box_,
                3.,
                Stroke::new(1., color.gamma_multiply(0.7)),
                egui::StrokeKind::Inside,
            );
            painter.galley(box_.min + Vec2::new(5., 2.), galley, color);
        }
    }

    /// Tarjeta flotante con las zonas que contienen el punto bajo el cursor.
    pub fn paint_info(&self, painter: &egui::Painter, rect: Rect, lat: f64, lon: f64) {
        if !self.mask.iter().any(|b| *b) {
            return;
        }
        let Some(data) = self.data.as_deref() else {
            return;
        };
        let zones: Vec<&Zone> = data
            .zones_at(lat, lon)
            .into_iter()
            .filter(|z| self.mask[z.layer as usize])
            .collect();
        let Some(first) = zones.first() else {
            return;
        };
        let width = (rect.width() - 24.).clamp(180., 360.);
        let color = layer_color(first.layer);
        let mut lines: Vec<(String, egui::FontId, Color32)> = vec![
            (
                format!("{} · {}", t(first.layer.label()), t(first.kind.label())),
                head(FONT_SMALL),
                color,
            ),
            (first.title(), medium(FONT_BODY), TXT),
            (
                format!("{} · {}", first.limits(), t(reason_label(&first.reason))),
                proportional(FONT_SMALL),
                MUT,
            ),
        ];
        if !first.message.is_empty() {
            let short: String = first.message.chars().take(180).collect();
            lines.push((
                if first.message.chars().count() > 180 {
                    format!("{short}…")
                } else {
                    short
                },
                proportional(FONT_SMALL),
                MUT,
            ));
        }
        if !first.contact.is_empty() {
            lines.push((
                format!("{}: {}", t("Contacto"), first.contact),
                proportional(FONT_SMALL),
                MUT,
            ));
        }
        if zones.len() > 1 {
            lines.push((
                format!("+{} {}", zones.len() - 1, t("zonas más en este punto")),
                proportional(FONT_SMALL),
                TXT,
            ));
        }
        lines.push(("ENAIRE · AIP UAS".into(), mono(FONT_SMALL), DIM));
        let pad = Vec2::new(10., 8.);
        let galleys: Vec<_> = lines
            .iter()
            .map(|(text, font, color)| {
                painter.layout(text.clone(), font.clone(), *color, width - pad.x * 2.)
            })
            .collect();
        let text_h: f32 = galleys.iter().map(|g| g.size().y + 3.).sum();
        let size = Vec2::new(width, text_h + pad.y * 2. - 3.);
        let pos = Pos2::new(rect.left() + 12., rect.bottom() - 44. - size.y);
        let card = Rect::from_min_size(pos, size);
        painter.rect_filled(card, RADIUS, Color32::from_black_alpha(228));
        painter.rect_stroke(
            card,
            RADIUS,
            Stroke::new(1., color.gamma_multiply(0.75)),
            egui::StrokeKind::Inside,
        );
        let mut y = card.top() + pad.y;
        for g in galleys {
            let h = g.size().y;
            painter.galley(Pos2::new(card.left() + pad.x, y), g, TXT);
            y += h + 3.;
        }
    }
}

fn layer_color(layer: Layer) -> Color32 {
    match layer {
        Layer::Aero => ENAIRE_AERO,
        Layer::Urbano => ENAIRE_URBANO,
        Layer::Infra => ENAIRE_INFRA,
    }
}

fn reason_label(reason: &str) -> &'static str {
    match reason {
        "AIR_TRAFFIC" => "Tránsito aéreo",
        "PRIVACY" => "Privacidad",
        "POPULATION" => "Núcleo de población",
        "SENSITIVE" => "Instalaciones sensibles",
        "OTHER" => "Otras razones",
        _ => "Zona UAS",
    }
}

fn thousands(n: usize) -> String {
    let raw = n.to_string();
    let mut out = String::new();
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

fn date_only(stamp: &str) -> &str {
    stamp.get(..10).unwrap_or(stamp)
}

fn home_point(app: &CometaApp) -> Option<[f64; 2]> {
    app.snapshot
        .home
        .filter(|h| {
            h.homepoint_set
                && h.lat.abs() <= 90.
                && h.lon.abs() <= 180.
                && (h.lat != 0. || h.lon != 0.)
        })
        .map(|h| [h.lat, h.lon])
}

/// Ajustes → Zonas UAS: estado, descarga, capas del mapa y comprobación de posición.
pub fn settings(app: &mut CometaApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    {
        let e = &mut app.missions.map.enaire;
        e.poll(&ctx);
    }
    let settings = app.settings.clone();
    let pilot_fix = app
        .demo
        .is_none()
        .then(|| app.tracker.pilot_fix())
        .flatten();
    let (pilot, pilot_detail) = if app.demo.is_some() {
        (
            home_point(app).map(|[lat, lon]| [lat - 4e-5, lon - 4e-5]),
            home_point(app).map(|_| "Piloto virtual".to_string()),
        )
    } else {
        (
            pilot_fix.map(|f| f.point()),
            pilot_fix.as_ref().map(|f| f.label()),
        )
    };
    let drone = crate::record::fix(&app.snapshot)
        .or_else(|| app.demo.as_ref().and_then(|_| home_point(app)));

    let mut start_update = false;
    let mut open_source = false;
    {
        let enaire = &app.missions.map.enaire;
        let updating = enaire.updating.is_some();
        let data = enaire.data.clone();
        let error = enaire.error.clone();

        widgets::section(ui, "Zonas UAS de ENAIRE", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.y = SPACE_2;
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if updating {
                    ui.spinner();
                    ui.label(
                        RichText::new(t("Descargando zonas de ENAIRE…"))
                            .font(medium(FONT_BODY))
                            .color(TXT),
                    );
                } else if let Some(d) = &data {
                    for layer in Layer::ALL {
                        ui.horizontal(|ui| {
                            let (dot, _) =
                                ui.allocate_exact_size(Vec2::new(10., 10.), Sense::hover());
                            ui.painter().rect_filled(
                                dot,
                                2.,
                                layer_color(layer).gamma_multiply(1.2),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    t(layer.label()),
                                    thousands(d.count(layer))
                                ))
                                .font(mono(FONT_SMALL))
                                .color(TXT),
                            );
                        });
                    }
                } else {
                    ui.label(
                        RichText::new(t("Aún no hay zonas descargadas."))
                            .font(medium(FONT_BODY))
                            .color(MUT),
                    );
                }
            });
            if let Some(d) = &data {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    ui.label(
                        RichText::new(format!(
                            "{} {}  ·  {} {}",
                            t("Actualizado"),
                            date_only(&d.updated),
                            t("Descargado"),
                            date_only(&d.downloaded)
                        ))
                        .font(mono(FONT_SMALL))
                        .color(MUT),
                    );
                });
            }
            if !error.is_empty() {
                ui.colored_label(RED, crate::i18n::text(&error));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                if widgets::pill_button(
                    ui,
                    if data.is_some() {
                        "Actualizar zonas"
                    } else {
                        "Descargar zonas"
                    },
                    Kind::Primary,
                    !updating,
                )
                .clicked()
                {
                    start_update = true;
                }
                if widgets::pill_button(ui, "Abrir ENAIRE Drones", Kind::Normal, true).clicked() {
                    open_source = true;
                }
            });
            ui.label(
                RichText::new(t(
                    "Datos oficiales de ENAIRE (AIP UAS). La capa es orientativa: antes de volar comprueba el visor oficial y la normativa vigente.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );

            if let Some(v) = widgets::switch(
                ui,
                "Mostrar zonas en el mapa",
                "Capa superpuesta en Misiones y Estudio de mapas. Se guarda en este equipo.",
                settings.enaire_show,
            ) {
                if v != settings.enaire_show {
                    edit(app, |s| s.enaire_show = v);
                }
            }
        });
    }
    if start_update {
        app.missions.map.enaire.start_update();
    }
    if open_source {
        open_url(enaire::SOURCE_PAGE);
    }

    let current = app.settings.clone();
    widgets::section(ui, "Capas en el mapa", |ui| {
        for (layer, value) in [
            (Layer::Aero, settings.enaire_aero),
            (Layer::Urbano, settings.enaire_urbano),
            (Layer::Infra, settings.enaire_infra),
        ] {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::new(14., 14.), Sense::hover());
                ui.painter().rect_filled(dot, 3., layer_color(layer));
                if let Some(v) =
                    widgets::switch(ui, layer.label(), "", current.enaire_show && value)
                {
                    if v != (current.enaire_show && value) {
                        match layer {
                            Layer::Aero => edit(app, |s| s.enaire_aero = v),
                            Layer::Urbano => edit(app, |s| s.enaire_urbano = v),
                            Layer::Infra => edit(app, |s| s.enaire_infra = v),
                        }
                    }
                }
            });
        }
    });

    if let Some(data) = app.missions.map.enaire.data.clone() {
        widgets::section(ui, "Tu posición y las zonas", |ui| {
            let rows: Vec<PositionRow> =
                vec![("Dron", drone, None), ("Piloto", pilot, pilot_detail)];
            let mut any = false;
            for (label, fix, detail) in rows {
                let Some([lat, lon]) = fix else {
                    continue;
                };
                any = true;
                if let Some(detail) = detail {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            t("Posición del piloto"),
                            crate::i18n::text(detail)
                        ))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                    );
                }
                let found = data.zones_at(lat, lon);
                if found.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                        ui.label(RichText::new(t(label)).font(medium(FONT_BODY)).color(TXT));
                        ui.colored_label(GRN, t("Fuera de las zonas UAS cargadas"));
                    });
                    continue;
                }
                let first = found[0];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    ui.label(RichText::new(t(label)).font(medium(FONT_BODY)).color(TXT));
                    ui.colored_label(
                        RED,
                        format!("{} · {}", t("Dentro de zona UAS"), found.len()),
                    );
                });
                widgets::card(ui, G3, G2, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            t(first.layer.label()),
                            t(first.kind.label())
                        ))
                        .font(mono(FONT_SMALL))
                        .color(layer_color(first.layer)),
                    );
                    ui.label(
                        RichText::new(first.title())
                            .font(medium(FONT_BODY))
                            .color(TXT),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            first.limits(),
                            t(reason_label(&first.reason))
                        ))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                    );
                    if !first.message.is_empty() {
                        let short: String = first.message.chars().take(320).collect();
                        ui.label(
                            RichText::new(short)
                                .font(proportional(FONT_SMALL))
                                .color(MUT),
                        );
                    }
                    if !first.contact.is_empty() {
                        ui.label(
                            RichText::new(format!("{}: {}", t("Contacto"), first.contact))
                                .font(proportional(FONT_SMALL))
                                .color(MUT),
                        );
                    }
                    if found.len() > 1 {
                        ui.label(
                            RichText::new(format!(
                                "+{} {}",
                                found.len() - 1,
                                t("zonas más en este punto")
                            ))
                            .font(proportional(FONT_SMALL))
                            .color(TXT),
                        );
                    }
                });
            }
            if !any {
                ui.label(
                    RichText::new(t(
                        "Sin posición del dron ni del piloto. Conecta el dron o activa la posición del piloto en Seguridad.",
                    ))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
                );
            }
        });
    }
}

fn edit(app: &mut CometaApp, change: impl FnOnce(&mut Settings)) {
    app.edit_settings(change);
}

/// Rectángulo de indicaciones para las pruebas de la capa (sin red).
#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::atlas::packs::WORLD;

    fn view() -> View {
        View {
            center: atlas::project([41., -3.]),
            span: 500_000.,
            width: 640,
            height: 400,
        }
    }

    #[test]
    fn mask_follows_settings_and_invalidates_cache() {
        let mut e = Enaire::new();
        e.frame = None;
        let mut s = Settings::default();
        e.sync(&s);
        assert_eq!(e.active_mask(), [true, true, true]);
        s.enaire_show = false;
        e.sync(&s);
        assert_eq!(e.active_mask(), [false, false, false]);
        s.enaire_show = true;
        s.enaire_infra = false;
        e.sync(&s);
        assert_eq!(e.active_mask(), [true, true, false]);
    }

    #[test]
    fn view_constants_stay_in_world() {
        let v = view();
        assert!(v.span > 0. && v.span <= WORLD && v.width > 0 && v.height > 0);
    }
}
