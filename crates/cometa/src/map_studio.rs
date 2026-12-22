//! The state of the maps page that is not the view: the flight plan and what was
//! computed about it, the two sides of the comparison and the vegetation analysis.
pub(crate) mod bundled;
pub(crate) mod controls;
pub(crate) mod plans;
pub(crate) mod survey;
use crate::i18n::t;
use cometa_core::atlas::vegetation::GreenCover;
use cometa_core::atlas::{
    self,
    dem::DemStore,
    packs::{Area, WORLD},
    Point, Sheet,
};
use cometa_core::cred;
use cometa_core::mission_plan::{MissionPlan, TerrainProfile};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;

type Library = (u64, Vec<(String, Sheet)>, Vec<DemPack>);
type ForestJob = JoinHandle<Result<Forest, String>>;
struct DemPack {
    path: PathBuf,
    area: Area,
    zoom: u8,
}
/// What the vegetation analysis of one sheet found. The picture is `png`.
pub(crate) struct Forest {
    pub sheet: Sheet,
    pub cover: GreenCover,
    pub png: PathBuf,
}

pub struct MapStudio {
    pub open: bool,
    pub show_mosaic: bool,
    pub split_x: f32,
    pub compare_a: Option<String>,
    pub compare_b: Option<String>,
    pub selected_point: Option<usize>,
    /// The plan being edited, also drawn by the minimap.
    pub active_plan: MissionPlan,
    pub saved_plans: Vec<MissionPlan>,
    pub pending_plan: Option<plans::Change>,
    /// Goes up with every change to the points, so the page fetches them again.
    pub plan_rev: u64,
    pub default_wp_alt: f64,
    pub grid_spacing_m: f64,
    pub grid_heading_deg: f64,
    pub clearance_margin_m: f64,
    /// Terrain under the plan, only while it matches the current points.
    pub profile: TerrainProfile,
    pub survey: survey::Desk,
    pub upload_rx: Option<mpsc::Receiver<Result<usize, String>>>,
    pub dem_store: Option<DemStore>,
    dem_packs: Vec<DemPack>,
    dem_active_idx: usize,
    pub dem_generation: u64,
    pub forest_job: Option<ForestJob>,
    pub forest_result: Option<Forest>,
    /// Sheets on disk, read again after each change of the maps folder.
    pub sheets: Vec<(String, Sheet)>,
    library_seen: Option<u64>,
    library_job: Option<JoinHandle<Library>>,
    /// Notificaciones locales del estudio
    pub note: String,
    pub error: String,
}

impl Default for MapStudio {
    fn default() -> Self {
        // Tests read nothing of this computer, and an id made from the clock would
        // rewrite the page's contract on every run.
        let saved_plans = if cfg!(test) {
            Vec::new()
        } else {
            MissionPlan::load_all(&cred::flights_dir())
        };
        let mut active_plan = saved_plans
            .last()
            .cloned()
            .unwrap_or_else(|| MissionPlan::new(t("Misión 1"), Vec::new(), 5.0, 40.0));
        if cfg!(test) {
            active_plan.id = "plan".into();
        }
        Self {
            open: false,
            show_mosaic: true,
            split_x: 0.5,
            compare_a: None,
            compare_b: None,
            selected_point: None,
            active_plan,
            saved_plans,
            pending_plan: None,
            plan_rev: 0,
            default_wp_alt: 35.0,
            grid_spacing_m: 40.0,
            grid_heading_deg: 0.0,
            clearance_margin_m: 15.0,
            profile: TerrainProfile::default(),
            survey: survey::Desk::default(),
            upload_rx: None,
            dem_store: None,
            dem_packs: Vec::new(),
            dem_active_idx: 0,
            dem_generation: 0,
            forest_job: None,
            forest_result: None,
            sheets: Vec::new(),
            library_seen: None,
            library_job: None,
            note: String::new(),
            error: String::new(),
        }
    }
}

impl MapStudio {
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub(crate) fn library_read(&self) -> bool {
        self.library_seen.is_some()
    }

    /// Reads the sheets and the heights again when the maps folder changes.
    /// True on the turn the new reading arrives.
    pub(crate) fn read_library(&mut self, dir: &Path, revision: u64) -> bool {
        if self.library_job.is_none() && self.library_seen != Some(revision) {
            let dir = dir.to_path_buf();
            self.library_job = Some(std::thread::spawn(move || {
                let sheets = atlas::list(&dir)
                    .into_iter()
                    .map(|sheet| (sheet.export_stem(), sheet))
                    .collect();
                (revision, sheets, list_dem_packs(&dir))
            }));
        }
        if !self
            .library_job
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            return false;
        }
        let Some(Ok((revision, sheets, packs))) = self.library_job.take().map(JoinHandle::join)
        else {
            return false;
        };
        self.library_seen = Some(revision);
        self.sheets = sheets;
        self.dem_packs = packs;
        // A repaired package can replace the active file at the very same path.
        self.dem_store = None;
        self.dem_generation = self.dem_generation.wrapping_add(1);
        true
    }

    /// The heights that cover most of the plan, the finest among equals.
    fn choose_dem(&mut self) {
        let points: Vec<Point> = self
            .active_plan
            .waypoints
            .iter()
            .map(|w| atlas::project([w.lat, w.lon]))
            .collect();
        let best = self
            .dem_packs
            .iter()
            .enumerate()
            .map(|(i, pack)| {
                let Area([w, s, e, n]) = pack.area;
                let inside = points
                    .iter()
                    .filter(|[x, y]| (w..=e).contains(x) && (s..=n).contains(y))
                    .count();
                (inside, pack.zoom, i)
            })
            .max()
            .filter(|(inside, ..)| *inside > 0);
        match best {
            Some((.., i)) if self.dem_store.is_none() || self.dem_active_idx != i => {
                self.select_dem(i)
            }
            Some(_) => {}
            None if self.dem_store.is_some() => {
                self.dem_store = None;
                self.dem_generation = self.dem_generation.wrapping_add(1);
            }
            None => {}
        }
    }

    fn select_dem(&mut self, index: usize) {
        let Some(pack) = self.dem_packs.get(index) else {
            return;
        };
        self.dem_active_idx = index;
        // A repaired package can replace the active file at the very same path.
        self.dem_generation = self.dem_generation.wrapping_add(1);
        self.dem_store = match DemStore::open(&pack.path) {
            Ok(store) => Some(store),
            Err(e) => {
                self.error = e;
                None
            }
        };
    }
}

fn list_dem_packs(maps_dir: &Path) -> Vec<DemPack> {
    let Ok(rd) = std::fs::read_dir(maps_dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("dem-") && n.ends_with(".pmtiles"))
        })
        .collect();
    out.sort();
    out.into_iter()
        .filter_map(|path| {
            let store = DemStore::open(&path).ok()?;
            Some(DemPack {
                area: store.area(),
                zoom: store.zoom(),
                path,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::atlas::dem;
    use cometa_core::mission_plan::Waypoint;
    use std::time::Duration;

    fn terrain_file(dir: &Path, id: &str, elevation: u8) -> PathBuf {
        let img = image::RgbImage::from_pixel(256, 256, image::Rgb([128, elevation, 0]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let path = dem::pack_path(dir, id);
        dem::write_pack(&path, &[(12, 2048, 2048, buf.into_inner())]).unwrap();
        path
    }

    #[test]
    fn switching_terrain_never_uses_the_previous_profile() {
        let dir = tempfile::tempdir().unwrap();
        terrain_file(dir.path(), "first", 100);
        let mut studio = MapStudio::default();
        studio.active_plan.waypoints = vec![Waypoint {
            lat: -0.01,
            lon: 0.01,
            alt_m: 30.,
            hold_s: 0.,
            photo: false,
        }];
        let settle = |studio: &mut MapStudio, revision| {
            let start = std::time::Instant::now();
            while !studio.read_library(dir.path(), revision) {
                assert!(start.elapsed().as_secs() < 10);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        settle(&mut studio, 1);
        studio.poll_survey(None, None);
        assert!(studio.survey.computing());
        // The same file arrives again with other heights while it is computed.
        terrain_file(dir.path(), "first", 200);
        settle(&mut studio, 2);
        assert!(studio.profile.points.is_empty());
        let start = std::time::Instant::now();
        while !studio.poll_survey(None, None) {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(studio.profile.origin_m, Some(200.));
        assert_eq!(studio.profile.points[0].planned_m, Some(230.));
    }
}
