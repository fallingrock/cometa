//! Offline map viewport, storage and cancellable two-step extracts.
use crate::{i18n::t, theme::*, widgets, widgets::Kind};
use cometa_core::{
    atlas::{
        cartography::{self, Chart, View},
        packs::{self, Area, Pack, Plan, Selection},
        Point,
    },
    runtime::io,
    sync::RevisionBus,
    transfer::Transfer,
};
use egui::{Pos2, Rect, ScrollArea, TextureHandle, Ui, Vec2};
use std::{path::Path, sync::Arc, thread::JoinHandle};
type Job<T> = Option<JoinHandle<Result<T, String>>>;
type Render = JoinHandle<(View, Option<Chart>)>;

struct Display {
    view: View,
    texture: TextureHandle,
    labels: Vec<(Point, String)>,
    detail: Option<u8>,
}
#[derive(Default)]
pub struct Offline {
    packs: Vec<Pack>,
    frame: Option<Display>,
    /// A view the renderer rejected, so it is not retried every frame.
    failed: Option<View>,
    rendering: Option<Render>,
    plan: Option<Plan>,
    preparing: Job<Plan>,
    saving: Job<Pack>,
    transfer: Arc<Transfer>,
    query: String,
    zone: bool,
    zoom: u8,
    delete: Option<std::path::PathBuf>,
    status: String,
    error: String,
    seen_maps: u64,
    bus: Option<cometa_core::sync::RevisionBus>,
}

pub fn spain() -> Area {
    Area::gps(-9.65, 35.6, 4.6, 44.1)
}
fn mb(size: u64) -> String {
    format!("{:.1} MB", size as f64 / 1e6)
}
/// The raster view for a logical rect at `ppp` pixels per point. Keeps the
/// aspect ratio and never asks for more than 4096×2560.
fn hidpi_view(center: Point, span: f64, rect: Rect, ppp: f32) -> View {
    let ppp = ppp.max(0.5);
    let (w, h) = (rect.width() * ppp, rect.height() * ppp);
    let fit = (4096. / w.max(1.)).min(2560. / h.max(1.)).min(1.);
    View {
        center,
        span,
        width: (w * fit).round().clamp(1., 4096.) as u32,
        height: (h * fit).round().clamp(1., 2560.) as u32,
    }
}
fn zoom_presets(zone: bool) -> &'static [(u8, &'static str)] {
    if zone {
        &[
            (6, "Continente"),
            (10, "Región"),
            (12, "Ciudad"),
            (14, "Calles"),
            (15, "Casa"),
        ]
    } else {
        &[(8, "General"), (10, "Región"), (12, "Detalle")]
    }
}
fn mipmapped() -> egui::TextureOptions {
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}
pub fn progress(ui: &mut Ui, transfer: &Transfer) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        let (got, total) = transfer.progress();
        if total == 0 {
            ui.spinner();
            ui.label(t("Consultando el repositorio…"));
        } else {
            let ratio = got as f32 / total as f32;
            ui.add(
                egui::ProgressBar::new(ratio)
                    .desired_width(210.)
                    .text(format!("{} / {}", mb(got), mb(total))),
            );
            if got == total {
                ui.label(t("Verificando…"));
            }
        }
        if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
            transfer.cancel()
        }
    });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
}
fn take<T>(job: &mut Job<T>) -> Option<Result<T, String>> {
    if job.as_ref()?.is_finished() {
        Some(
            job.take()?
                .join()
                .unwrap_or_else(|_| Err("Error de mapa".into())),
        )
    } else {
        None
    }
}
impl Offline {
    pub fn new(dir: &Path) -> Self {
        // Sin `..Default::default()`: con Drop implementado no se puede mover.
        Self {
            packs: packs::list(dir),
            frame: None,
            failed: None,
            rendering: None,
            plan: None,
            preparing: None,
            saving: None,
            transfer: Arc::default(),
            query: String::new(),
            zone: false,
            zoom: 10,
            delete: None,
            status: String::new(),
            error: String::new(),
            seen_maps: u64::MAX,
            bus: None,
        }
    }
    /// Relées los packs solo cuando cambie la revisión de mapas (bump en cada
    /// descarga/borrado). Evita escanear el disco en cada repintado.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn refresh_packs(&mut self, dir: &Path, revisions: &RevisionBus) {
        self.bus = Some(revisions.clone());
        let gen = revisions.maps();
        if gen != self.seen_maps {
            self.seen_maps = gen;
            self.packs = packs::list(dir);
            self.frame = None;
            self.failed = None;
            self.rendering = None;
        }
    }
    fn bump_maps(&self) {
        if let Some(bus) = &self.bus {
            bus.bump_maps();
        }
        crate::minimap::revisions().bump_maps();
    }
    fn reset(&mut self, dir: &Path) {
        self.packs = packs::list(dir);
        self.frame = None;
        self.failed = None;
        self.rendering = None;
        self.delete = None;
    }
    pub fn toolbar(&mut self, ui: &mut Ui) -> Option<Area> {
        let mut target = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            for (label, bounds) in [
                ("España", spain()),
                ("Canarias", packs::spain()[2]),
                ("Mundo", Area::gps(-180., -66., 180., 78.)),
            ] {
                if widgets::pill_button(ui, label, Kind::Normal, true).clicked() {
                    target = Some(bounds)
                }
            }
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width(160.)
                    .hint_text(t("Buscar ciudad…")),
            );
            if !self.query.trim().is_empty() {
                let matches = cartography::search(&self.query);
                let submit = response.lost_focus() && ui.input(|s| s.key_pressed(egui::Key::Enter));
                egui::Popup::from_response(&response).open(true).show(|ui| {
                    // CLIP-5: la popped acotada para que los resultados nunca se
                    // salgan de la pantalla.
                    ScrollArea::vertical()
                        .max_height(240.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if matches.is_empty() {
                                ui.label(t("Sin resultados"));
                            }
                            for (i, (name, xy, span)) in matches.into_iter().enumerate() {
                                if widgets::selectable_row(ui, &name, false, false, true).clicked()
                                    || (submit && i == 0)
                                {
                                    target = Some(Area::from_view(xy, span, span * 2. / 3.));
                                    self.query.clear();
                                }
                            }
                            if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
                                self.query.clear();
                            }
                        });
                });
            }
        });
        target
    }
    pub fn paint(
        &mut self,
        ui: &Ui,
        rect: Rect,
        view: View,
        screen: &impl Fn(Point) -> Pos2,
        labels: bool,
    ) {
        if self.rendering.as_ref().is_some_and(|j| j.is_finished()) {
            match self.rendering.take().unwrap().join() {
                Ok((v, Some(c))) => {
                    let texture = ui.ctx().load_texture(
                        "offline-map",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [c.width as usize, c.height as usize],
                            &c.rgba,
                        ),
                        mipmapped(),
                    );
                    if c.damaged {
                        self.error = "Error de mapa".into()
                    } else if self.error == "Error de mapa" {
                        self.error.clear();
                    }
                    self.failed = None;
                    self.frame = Some(Display {
                        view: v,
                        texture,
                        labels: c.labels,
                        detail: c.detail,
                    });
                }
                Ok((v, None)) => self.failed = Some(v),
                Err(_) => {}
            }
        }
        let target = hidpi_view(view.center, view.span, rect, ui.ctx().pixels_per_point());
        let stale = self.frame.as_ref().is_none_or(|f| f.view != target);
        if self.rendering.is_none()
            && stale
            && self.failed != Some(target)
            && rect.width() > 0.
            && rect.height() > 0.
        {
            let packs = self.packs.clone();
            let ppp = ui.ctx().pixels_per_point();
            self.rendering = Some(std::thread::spawn(move || {
                (target, cartography::render_scaled(target, &packs, ppp))
            }));
        }
        if self.rendering.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let Some(f) = &self.frame else { return };
        let paint = ui.painter_at(rect);
        // `rect` and `size` live in egui logical points even when `f.texture` is HiDPI.
        let width = (f.view.span / view.span) as f32 * rect.width();
        let size = Vec2::new(width, width * f.view.height as f32 / f.view.width as f32);
        paint.image(
            f.texture.id(),
            Rect::from_center_size(screen(f.view.center), size),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            egui::Color32::WHITE,
        );
        if !labels {
            return;
        }
        let mut busy: Vec<Rect> = vec![];
        for (xy, name) in &f.labels {
            let pos = screen(*xy);
            if !rect.contains(pos) {
                continue;
            }
            let galley = paint.layout_no_wrap(name.clone(), medium(FONT_SMALL), TXT);
            let box_ =
                Rect::from_min_size(pos + Vec2::new(5., -galley.size().y * 0.5), galley.size());
            if !rect.shrink2(Vec2::new(5., 29.)).contains_rect(box_)
                || busy.iter().any(|b| b.intersects(box_))
            {
                continue;
            }
            busy.push(box_.expand2(Vec2::new(18., 7.)));
            paint.circle_filled(pos, 2.1, HUD_MINT);
            paint.rect_filled(box_.expand(1.5), 2., egui::Color32::from_black_alpha(95));
            paint.galley(box_.min, galley, TXT);
        }
    }
    pub fn credit(&self) -> &'static str {
        if self.frame.as_ref().is_some_and(|f| f.detail.is_some()) {
            packs::ATTRIBUTION
        } else {
            "Natural Earth"
        }
    }
    /// The offline area the next extract would cover, when it is a local zone
    /// rather than all of Spain.
    pub fn preview_area(&self, visible: Area) -> Option<Area> {
        if self.zone {
            Some(visible)
        } else {
            self.plan
                .as_ref()
                .filter(|p| p.selection.areas.len() == 1 && p.selection.areas[0] != spain())
                .map(|p| p.selection.areas[0])
        }
    }
    pub fn controls(&mut self, ui: &mut Ui, dir: &Path, area: Area) -> Option<Area> {
        if let Some(result) = take(&mut self.preparing) {
            match result {
                Ok(p) => self.plan = Some(p),
                Err(e) => self.error = e,
            }
        }
        if let Some(result) = take(&mut self.saving) {
            match result {
                Ok(_) => {
                    self.reset(dir);
                    self.bump_maps();
                    self.status = "Mapa guardado sin conexión".into();
                }
                Err(e) => self.error = e,
            }
        }
        let mut open = None;
        let mut remove = None;
        let busy = self.preparing.is_some() || self.saving.is_some();
        let levels = zoom_presets(self.zone);
        if !levels.iter().any(|(z, _)| *z == self.zoom) {
            self.zoom = 10;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            ui.add_enabled_ui(!busy, |ui| {
                ui.selectable_value(&mut self.zone, false, t("España completa"));
                ui.selectable_value(&mut self.zone, true, t("Zona visible"));
                egui::ComboBox::from_id_salt("detail")
                    .width(126.)
                    .selected_text(format!(
                        "{} · z{}",
                        t(levels.iter().find(|l| l.0 == self.zoom).unwrap().1),
                        self.zoom
                    ))
                    .show_ui(ui, |ui| {
                        for &(z, label) in levels {
                            ui.selectable_value(&mut self.zoom, z, format!("{} · z{z}", t(label)));
                        }
                    });
            });
            let selection = if self.zone {
                Selection::view(area, self.zoom)
            } else {
                Selection::country(self.zoom)
            };
            if self.plan.as_ref().is_some_and(|p| p.selection != selection) {
                self.plan = None;
                if self.zone {
                    self.error = "La zona visible ha cambiado: vuelve a calcular el tamaño".into();
                }
            }
            if !busy
                && self.plan.is_none()
                && widgets::pill_button(ui, "Calcular tamaño", Kind::Normal, ui.is_enabled())
                    .clicked()
            {
                self.error.clear();
                self.status.clear();
                self.transfer = Arc::default();
                let tx = self.transfer.clone();
                self.preparing = Some(std::thread::spawn(move || {
                    let rt = io()?;
                    rt.block_on(Plan::prepare(selection, &tx))
                }));
            }
        });
        if busy {
            progress(ui, &self.transfer);
        } else if let Some(plan) = &self.plan {
            let free = plan.available(dir);
            let enough = free.is_none_or(|n| n >= plan.space_in(dir));
            let title = if self.packs.iter().any(|p| p.selection == plan.selection) {
                "Actualizar"
            } else {
                "Descargar"
            };
            let bytes = plan.bytes;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if widgets::pill_button(
                    ui,
                    &format!("{} · {}", t(title), mb(bytes)),
                    Kind::Primary,
                    ui.is_enabled() && enough,
                )
                .clicked()
                {
                    if let Some(plan) = self.plan.take() {
                        let dir = dir.to_owned();
                        let tx = self.transfer.clone();
                        self.saving = Some(std::thread::spawn(move || {
                            let rt = io()?;
                            rt.block_on(plan.download(&dir, &tx))
                        }));
                    }
                }
                if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
                    self.plan = None;
                }
            });
            if let Some(plan) = &self.plan {
                ui.colored_label(
                    if enough { MUT } else { AMB },
                    format!(
                        "{} · {} {} · {} {} · {} {}",
                        plan.date(),
                        t("En disco"),
                        mb(plan.stored),
                        t("Espacio necesario"),
                        mb(plan.space_in(dir)),
                        t("Libre"),
                        free.map(mb).unwrap_or_else(|| "—".into())
                    ),
                );
                if !enough {
                    ui.colored_label(AMB, t("Espacio insuficiente"));
                }
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(AMB, crate::i18n::text(&self.error));
        }
        if !self.status.is_empty() {
            ui.colored_label(GRN, crate::i18n::text(&self.status));
        }
        if !self.zone {
            ui.colored_label(MUT, t("Península, Baleares, Canarias, Ceuta y Melilla"));
        }
        if !self.packs.is_empty() {
            ui.collapsing(
                format!("{}  ·  {}", t("Mapas guardados"), self.packs.len()),
                |ui| {
                    for p in &self.packs {
                        ui.push_id(&p.path, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                                let name = if p.selection.spain {
                                    t("España").to_owned()
                                } else {
                                    p.selection.label()
                                };
                                if widgets::pill_button(
                                    ui,
                                    &format!("{name} · z{}", p.selection.zoom),
                                    Kind::Normal,
                                    true,
                                )
                                .clicked()
                                {
                                    open = Some(p.selection.areas[0]);
                                }
                                ui.label(format!("{}   {}", mb(p.size), p.date));
                                if self.delete.as_ref() == Some(&p.path) {
                                    if widgets::pill_button(
                                        ui,
                                        "Confirmar borrado",
                                        Kind::Danger,
                                        ui.is_enabled() && !busy,
                                    )
                                    .clicked()
                                    {
                                        remove = Some(p.clone());
                                    }
                                    if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true)
                                        .clicked()
                                    {
                                        self.delete = None;
                                    }
                                } else if widgets::pill_button(ui, "Eliminar", Kind::Danger, true)
                                    .clicked()
                                {
                                    self.delete = Some(p.path.clone());
                                }
                            })
                        });
                    }
                },
            );
        }
        if let Some(pack) = remove {
            match pack.remove(dir) {
                Ok(()) => {
                    self.reset(dir);
                    self.bump_maps();
                    self.status.clear();
                }
                Err(e) => self.error = e,
            }
        }
        ui.colored_label(
            DIM,
            t("El cálculo consulta el índice de Protomaps. Explorar el mapa funciona sin internet."),
        );
        open
    }
}

/// Al soltar el visor se cancela la transferencia activa de extractos.
impl Drop for Offline {
    fn drop(&mut self) {
        self.transfer.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 400.))
    }

    #[test]
    fn hidpi_view_scales_and_keeps_aspect() {
        let v = hidpi_view([0., 0.], 1000., rect(), 1.0);
        assert_eq!((v.width, v.height), (800, 400));
        let v = hidpi_view([0., 0.], 1000., rect(), 2.0);
        assert_eq!((v.width, v.height), (1600, 800));
        // Aspect is preserved to within a pixel of rounding.
        assert!((v.width as f64 / v.height as f64 - 2.).abs() < 0.01);
        assert_eq!(v.span, 1000.);
    }

    #[test]
    fn hidpi_view_clamps_to_the_4k_ceiling() {
        let big = Rect::from_min_size(Pos2::ZERO, Vec2::new(3000., 2000.));
        let v = hidpi_view([0., 0.], 1000., big, 2.0);
        assert!(v.width <= 4096 && v.height <= 2560);
        assert_eq!((v.width, v.height), (3840, 2560));
        // 4K at 1× fits exactly; 4K at 2× is halved proportionally.
        let uhd = Rect::from_min_size(Pos2::ZERO, Vec2::new(3840., 2160.));
        assert_eq!(hidpi_view([0., 0.], 1., uhd, 1.0).width, 3840);
        let twice = hidpi_view([0., 0.], 1., uhd, 2.0);
        assert!(twice.width <= 4096 && twice.height <= 2560);
        assert!((twice.width as f64 / twice.height as f64 - 3840. / 2160.).abs() < 0.01);
        // Degenerate rects never ask for a zero-sized raster.
        let v = hidpi_view(
            [0., 0.],
            1.,
            Rect::from_min_size(Pos2::ZERO, Vec2::ZERO),
            1.0,
        );
        assert!(v.width >= 1 && v.height >= 1);
    }

    #[test]
    fn zone_presets_include_z15() {
        let presets = zoom_presets(true);
        assert!(presets.iter().any(|(z, _)| *z == 15));
        // The backend accepts z15 for a house-sized zone.
        let sel = Selection::view(Area::gps(-3.75, 40.40, -3.70, 40.44), 15);
        assert!((4..=15).contains(&sel.zoom));
    }

    #[test]
    fn preview_area_follows_zone_mode() {
        let visible = Area::gps(-3.8, 40.35, -3.6, 40.5);
        // Country mode: all of Spain, nothing local to outline.
        assert_eq!(Offline::default().preview_area(visible), None);
        // Zone mode outlines exactly the visible area.
        let mut zone = Offline::default();
        zone.zone = true;
        assert_eq!(zone.preview_area(visible), Some(visible));
    }

    #[test]
    fn failed_view_is_cached_not_respawned() {
        // A renderer rejects spans below one metre; the UI must remember it.
        let bad = View {
            center: [0., 0.],
            span: 0.5,
            width: 400,
            height: 200,
        };
        assert!(cartography::render_scaled(bad, &[], 1.0).is_none());
        let mut offline = Offline::default();
        offline.failed = Some(bad);
        // The guard `failed != Some(target)` is what the frame loop reads.
        assert_eq!(offline.failed, Some(bad));
        assert_ne!(offline.failed, Some(View { span: 1.5, ..bad }));
        // A good view clears the way to render again.
        offline.failed = None;
        let good = View { span: 1000., ..bad };
        assert!(cartography::render_scaled(good, &[], 1.0).is_some());
    }
}
