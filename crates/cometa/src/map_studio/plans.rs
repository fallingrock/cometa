//! Edits stay in memory until the pilot saves. Nothing unsaved is dropped
//! without asking, and a file that changed outside is never written over.
use super::*;
use crate::i18n::fill;
use cometa_core::mission_plan::{self, Waypoint, MAX_WAYPOINTS};

/// A change that waits for the pilot's yes.
pub(crate) enum Change {
    Select(MissionPlan),
    Clear,
    Grid(Vec<Waypoint>),
}

impl MapStudio {
    fn original(&self) -> Option<&MissionPlan> {
        self.saved_plans
            .iter()
            .find(|p| p.id == self.active_plan.id)
    }

    pub(crate) fn saved(&self) -> bool {
        self.original().is_some()
    }

    /// Something here is not on disk.
    pub(crate) fn edited(&self) -> bool {
        self.original().map_or_else(
            || !self.active_plan.waypoints.is_empty(),
            |saved| saved != &self.active_plan,
        )
    }

    pub(crate) fn new_plan(&self) -> MissionPlan {
        let mut n = self.saved_plans.len() + 1;
        loop {
            let name = fill("Misión ~", &[&n.to_string()]);
            let p = MissionPlan::new(&name, Vec::new(), 5., 40.);
            if p.id != self.active_plan.id
                && !self
                    .saved_plans
                    .iter()
                    .any(|old| old.id == p.id || old.name == name)
            {
                return p;
            }
            n += 1;
        }
    }

    pub(crate) fn request_plan(&mut self, change: Change) {
        self.survey.review = None;
        let ask = match change {
            Change::Select(_) => self.edited(),
            _ => !self.active_plan.waypoints.is_empty(),
        };
        self.pending_plan = Some(change);
        if !ask {
            self.apply_plan();
        }
    }

    pub(crate) fn apply_plan(&mut self) {
        match self.pending_plan.take() {
            Some(Change::Select(p)) => self.active_plan = p,
            Some(Change::Clear) => self.active_plan.waypoints.clear(),
            Some(Change::Grid(points)) => self.active_plan.waypoints = points,
            None => return,
        }
        self.selected_point = None;
        self.touched();
    }

    /// A new point at the end of the route.
    pub(crate) fn add_point(&mut self, lat: f64, lon: f64) -> Result<(), &'static str> {
        check_place(lat, lon)?;
        if self.active_plan.waypoints.len() >= MAX_WAYPOINTS {
            return Err("Se ha alcanzado el límite de puntos");
        }
        self.active_plan.waypoints.push(Waypoint {
            lat,
            lon,
            alt_m: self.default_wp_alt,
            hold_s: 0.,
            photo: false,
        });
        // Laying a route keeps the list in view; an open point follows the new one.
        if self.selected_point.is_some() {
            self.selected_point = Some(self.active_plan.waypoints.len() - 1);
        }
        self.touched();
        Ok(())
    }

    pub(crate) fn move_point(
        &mut self,
        index: usize,
        lat: f64,
        lon: f64,
    ) -> Result<(), &'static str> {
        check_place(lat, lon)?;
        let Some(point) = self.active_plan.waypoints.get_mut(index) else {
            return Ok(());
        };
        (point.lat, point.lon) = (lat, lon);
        self.touched();
        Ok(())
    }

    /// The one that takes its place stays selected, so several can go in a row.
    pub(crate) fn remove_point(&mut self, index: usize) {
        if index >= self.active_plan.waypoints.len() {
            return;
        }
        self.active_plan.waypoints.remove(index);
        let last = self.active_plan.waypoints.len().checked_sub(1);
        self.selected_point = last.map(|last| index.min(last));
        self.touched();
    }

    pub(crate) fn save_plan(&mut self, root: &Path) -> Result<(), String> {
        let path = plan_path(root, &self.active_plan.id);
        let unchanged = match self.original() {
            Some(p) => MissionPlan::load(&path).is_ok_and(|on_disk| &on_disk == p),
            None => path.try_exists().is_ok_and(|exists| !exists),
        };
        if !unchanged {
            return Err("El archivo ha cambiado. Guarda una copia.".into());
        }
        self.active_plan.save(root)?;
        self.saved_plans = MissionPlan::load_all(root);
        if let Some(saved) = self.original().cloned() {
            self.active_plan = saved;
        }
        Ok(())
    }

    pub(crate) fn save_copy(&mut self, root: &Path) -> Result<(), String> {
        let mut copy = self.new_plan();
        copy.name = format!("{} · {}", self.active_plan.name, t("Copia"));
        copy.waypoints.clone_from(&self.active_plan.waypoints);
        copy.cruise_speed_ms = self.active_plan.cruise_speed_ms;
        copy.rth_alt_m = self.active_plan.rth_alt_m;
        let old = std::mem::replace(&mut self.active_plan, copy);
        if let Err(e) = self.save_plan(root) {
            self.active_plan = old;
            return Err(e);
        }
        self.survey.review = None;
        Ok(())
    }

    /// Deletes the file of a saved plan. Only ids this list holds.
    pub(crate) fn delete_plan(&mut self, root: &Path, id: &str) -> Result<(), String> {
        if !self.saved_plans.iter().any(|p| p.id == id) {
            return Ok(());
        }
        std::fs::remove_file(plan_path(root, id)).map_err(|e| e.to_string())?;
        self.saved_plans = MissionPlan::load_all(root);
        if self.active_plan.id == id {
            self.active_plan = self.new_plan();
            self.selected_point = None;
            self.touched();
        }
        Ok(())
    }
}

fn plan_path(root: &Path, id: &str) -> PathBuf {
    mission_plan::plans_dir(root).join(format!("{id}.json"))
}

fn check_place(lat: f64, lon: f64) -> Result<(), &'static str> {
    // Where a web map has ground.
    if (-85.05112878..=85.05112878).contains(&lat) && (-180.0..=180.0).contains(&lon) {
        Ok(())
    } else {
        Err("Fuera de cobertura")
    }
}

/// Metres flown from the first point to each one.
pub(crate) fn distances(points: &[Waypoint]) -> Vec<f64> {
    let mut total = 0.;
    let mut cumulative = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            let prev = &points[i - 1];
            total += atlas::distance([prev.lat, prev.lon], [p.lat, p.lon]);
        }
        cumulative.push(total);
    }
    cumulative
}

/// Display only. Never use an example height to set the plan origin, derive
/// clearances or populate an exported altitude. Reject partially covered legs.
pub(super) fn example_profile(wps: &[Waypoint]) -> Vec<[f64; 2]> {
    if wps.len() < 2 || wps.len() > 512 {
        return Vec::new();
    }
    let mut points = Vec::new();
    let mut distance = 0.;
    for leg in wps.windows(2) {
        let start = [leg[0].lat, leg[0].lon];
        let end = [leg[1].lat, leg[1].lon];
        if bundled::elevation(start).is_none() || bundled::elevation(end).is_none() {
            return Vec::new();
        }
        let length = atlas::distance(start, end);
        let steps = ((length / 5.).ceil() as usize).clamp(1, 360);
        if points.len() + steps > 4096 {
            return Vec::new();
        }
        for step in usize::from(!points.is_empty())..=steps {
            let frac = step as f64 / steps as f64;
            let pos = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * frac);
            let Some(height) = bundled::elevation(pos) else {
                return Vec::new();
            };
            points.push([distance + frac * length, height]);
        }
        distance += length;
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> MapStudio {
        let mut studio = MapStudio::default();
        studio.saved_plans.clear();
        studio.active_plan = MissionPlan::new(
            "One",
            vec![
                Waypoint {
                    lat: 40.0,
                    lon: -3.0,
                    alt_m: 25.,
                    hold_s: 0.,
                    photo: false,
                },
                Waypoint {
                    lat: 40.005,
                    lon: -3.0,
                    alt_m: 35.,
                    hold_s: 0.,
                    photo: true,
                },
            ],
            6.,
            40.,
        );
        studio
    }

    fn survey(studio: &mut MapStudio, home: Point) {
        let start = std::time::Instant::now();
        while !studio.poll_survey(Some(home), None) {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn illustrative_terrain_does_not_authorize_exports_or_bridge_unknown_regions() {
        let mut studio = fixture();
        studio.dem_store = None;
        let home = cometa_core::demo::HOME;
        for (i, p) in studio.active_plan.waypoints.iter_mut().enumerate() {
            p.lat = home[0];
            p.lon = home[1] + (i as f64) * 0.0007;
        }
        studio.touched();
        survey(&mut studio, home);
        let done = studio.survey.done.as_ref().unwrap();
        assert!(done.example && done.columns.len() > 2);
        assert!(done.columns.iter().all(|c| c.route.is_none() && !c.low));
        assert!(studio.profile.origin_m.is_none() && studio.profile.points.is_empty());
        assert!(studio.review(Some(home), &None));
        studio.active_plan.waypoints[1].lat += 1.;
        studio.touched();
        assert!(studio.survey.review.is_none());
        survey(&mut studio, home);
        let done = studio.survey.done.as_ref().unwrap();
        assert!(!done.example && done.columns.is_empty() && studio.profile.incomplete());
    }

    #[test]
    fn only_the_reviewed_plan_passes_the_last_check_and_only_once() {
        let mut studio = fixture();
        studio.dem_store = None;
        let home = [40., -3.];
        assert!(!studio.review(Some(home), &None), "nothing computed yet");
        survey(&mut studio, home);
        assert!(studio.review(Some(home), &None));
        let id = studio.survey.review.as_ref().unwrap().id;
        assert!(studio.still_reviewed(id, Some(home), &None));
        assert!(!studio.still_reviewed(id, Some(home), &None));
        // A point edited behind the back of the review.
        assert!(studio.review(Some(home), &None));
        let id = studio.survey.review.as_ref().unwrap().id;
        studio.active_plan.waypoints[0].alt_m += 1.;
        assert!(!studio.still_reviewed(id, Some(home), &None));
        // Another home point is another evaluation.
        assert!(studio.review(Some(home), &None));
        let id = studio.survey.review.as_ref().unwrap().id;
        assert!(!studio.still_reviewed(id, Some([40.001, -3.]), &None));
    }

    #[test]
    fn changes_need_consent_and_copies_do_not_replace_the_original() {
        let root = tempfile::tempdir().unwrap();
        let mut s = fixture();
        s.save_plan(root.path()).unwrap();
        assert!(!s.edited());
        let original = s.active_plan.clone();
        let file = plan_path(root.path(), &original.id);
        let before = std::fs::read(&file).unwrap();
        s.active_plan.waypoints[0].alt_m = 30.;
        s.request_plan(Change::Select(s.new_plan()));
        assert!(s.pending_plan.is_some());
        assert_eq!(s.active_plan.waypoints[0].alt_m, 30.);
        s.pending_plan = None; // Cancel
        s.save_copy(root.path()).unwrap();
        assert_ne!(s.active_plan.id, original.id);
        assert_eq!(s.saved_plans.len(), 2);
        assert_eq!(std::fs::read(file).unwrap(), before);
        s.request_plan(Change::Clear);
        assert!(s.pending_plan.is_some());
        assert_eq!(s.active_plan.waypoints.len(), 2);
        s.apply_plan();
        assert!(s.active_plan.waypoints.is_empty());
        s.request_plan(Change::Select(original.clone()));
        assert!(s.pending_plan.is_some());
        s.apply_plan();
        assert_eq!(s.active_plan, original);
        s.request_plan(Change::Select(s.new_plan()));
        assert!(s.active_plan.waypoints.is_empty());
        assert!(s.saved_plans.iter().all(|p| p.id != s.active_plan.id));
    }

    #[test]
    fn concurrent_external_changes_survive() {
        let root = tempfile::tempdir().unwrap();
        let mut s = fixture();
        s.save_plan(root.path()).unwrap();
        let mut external = s.active_plan.clone();
        external.name = "Changed elsewhere".into();
        let path = external.save(root.path()).unwrap();
        assert!(s.save_plan(root.path()).is_err());
        assert_eq!(MissionPlan::load(&path).unwrap(), external);
    }

    #[test]
    fn deleting_only_reaches_saved_plans() {
        let root = tempfile::tempdir().unwrap();
        let mut s = fixture();
        s.save_plan(root.path()).unwrap();
        let id = s.active_plan.id.clone();
        s.delete_plan(root.path(), "../../etc/passwd").unwrap();
        assert!(plan_path(root.path(), &id).exists());
        s.delete_plan(root.path(), &id).unwrap();
        assert!(!plan_path(root.path(), &id).exists());
        assert!(s.saved_plans.is_empty() && s.active_plan.waypoints.is_empty());
    }
}
