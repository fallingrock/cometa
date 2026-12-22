//! Offline map viewport, storage and cancellable two-step extracts.
use cometa_core::{
    atlas::{
        cartography::{Chart, View},
        packs::{self, Area, Pack, Plan},
        Point,
    },
    sync::RevisionBus,
    transfer::Transfer,
};
use egui::TextureHandle;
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
    use cometa_core::atlas::packs::Selection;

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
}
