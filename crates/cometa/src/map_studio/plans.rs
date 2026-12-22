//! Selection and edits stay local until the user explicitly saves a plan.
use super::*;

pub(super) enum Change {
    Select(MissionPlan),
    Replace(Vec<Waypoint>),
}

impl MapStudio {
    fn original(&self) -> Option<&MissionPlan> {
        self.saved_plans
            .iter()
            .find(|p| p.id == self.active_plan.id)
    }

    fn edited(&self) -> bool {
        self.original().map_or_else(
            || !self.active_plan.waypoints.is_empty(),
            |saved| saved != &self.active_plan,
        )
    }

    fn new_plan(&self) -> MissionPlan {
        let mut n = self.saved_plans.len() + 1;
        loop {
            let name = crate::i18n::text(format!("Misión {n}"));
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

    pub(super) fn request_plan(&mut self, change: Change) {
        self.confirm_mavlink_upload = false;
        self.pending_plan = Some(change);
        let confirm = match &self.pending_plan {
            Some(Change::Select(_)) => self.edited(),
            _ => !self.active_plan.waypoints.is_empty(),
        };
        if !confirm {
            self.apply_plan();
        }
    }

    fn apply_plan(&mut self) {
        match self.pending_plan.take() {
            Some(Change::Select(p)) => {
                self.focus_plan = !p.waypoints.is_empty();
                self.active_plan = p;
            }
            Some(Change::Replace(wps)) => self.active_plan.waypoints = wps,
            None => return,
        }
        self.selected_point = None;
        self.reveal_point = false;
        self.invalidate_profile();
        self.note.clear();
        self.error.clear();
    }

    pub(super) fn save_plan(&mut self, root: &Path) -> Result<(), String> {
        let path = mission_plan::plans_dir(root).join(format!("{}.json", self.active_plan.id));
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
        self.error.clear();
        self.note = "Plan guardado".into();
        Ok(())
    }

    pub(super) fn save_copy(&mut self, root: &Path) -> Result<(), String> {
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
        self.confirm_mavlink_upload = false;
        Ok(())
    }
}

pub(super) fn bounds(plan: &MissionPlan, aspect: f64) -> Option<(Point, f64)> {
    let mut pts = plan
        .waypoints
        .iter()
        .map(|wp| atlas::project([wp.lat, wp.lon]));
    let mut lo = pts.next()?;
    let mut hi = lo;
    for p in pts {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let center = [(hi[0] + lo[0]) * 0.5, (hi[1] + lo[1]) * 0.5];
    let span = ((hi[0] - lo[0]).max((hi[1] - lo[1]) * aspect) * 1.6).clamp(180., WORLD);
    Some((center, span))
}

pub(super) fn distances(points: &[Waypoint]) -> Vec<f64> {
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

    #[test]
    fn illustrative_terrain_does_not_authorize_exports_or_bridge_unknown_regions() {
        let mut studio = fixture();
        studio.dem_store = None;
        let home = cometa_core::demo::HOME;
        for (i, p) in studio.active_plan.waypoints.iter_mut().enumerate() {
            p.lat = home[0];
            p.lon = home[1] + (i as f64) * 0.0007;
        }
        studio.poll_profile(Some(home));
        let points = &studio.example_profile;
        assert!(points.len() > 2 && points.windows(2).all(|p| p[1][0] > p[0][0]));
        assert!(studio.profile.origin_m.is_none() && studio.profile.points.is_empty());
        studio.active_plan.waypoints[1].lat += 1.;
        studio.confirm_mavlink_upload = true;
        studio.invalidate_profile();
        assert!(!studio.confirm_mavlink_upload);
        studio.poll_profile(Some(home));
        assert!(studio.example_profile.is_empty() && studio.profile.incomplete());
    }

    #[test]
    fn changes_need_consent_and_copies_do_not_replace_the_original() {
        let root = tempfile::tempdir().unwrap();
        let mut s = fixture();
        s.save_plan(root.path()).unwrap();
        assert!(!s.edited());
        let original = s.active_plan.clone();
        let file = mission_plan::plans_dir(root.path()).join(format!("{}.json", original.id));
        let before = std::fs::read(&file).unwrap();
        s.active_plan.waypoints[0].alt_m = 30.;
        s.confirm_mavlink_upload = true;
        s.request_plan(Change::Select(s.new_plan()));
        assert!(s.pending_plan.is_some() && !s.confirm_mavlink_upload);
        assert_eq!(s.active_plan.waypoints[0].alt_m, 30.);
        s.pending_plan = None; // Cancel
        s.save_copy(root.path()).unwrap();
        assert_ne!(s.active_plan.id, original.id);
        assert_eq!(s.saved_plans.len(), 2);
        assert_eq!(std::fs::read(file).unwrap(), before);
        s.request_plan(Change::Replace(Vec::new()));
        assert!(s.pending_plan.is_some());
        assert_eq!(s.active_plan.waypoints.len(), 2);
        s.apply_plan();
        assert!(s.active_plan.waypoints.is_empty());
        s.request_plan(Change::Select(original.clone()));
        assert!(s.pending_plan.is_some());
        s.apply_plan();
        assert!(s.profile_dirty && s.focus_plan);
        assert_eq!(s.active_plan, original);
        s.request_plan(Change::Select(s.new_plan()));
        assert!(s.active_plan.waypoints.is_empty());
        assert!(s.saved_plans.iter().all(|p| p.id != s.active_plan.id));
    }

    #[test]
    fn concurrent_external_changes_survive_and_center_respects_canvas_aspect() {
        let root = tempfile::tempdir().unwrap();
        let mut s = fixture();
        s.save_plan(root.path()).unwrap();
        let mut external = s.active_plan.clone();
        external.name = "Changed elsewhere".into();
        let path = external.save(root.path()).unwrap();
        assert!(s.save_plan(root.path()).is_err());
        assert_eq!(MissionPlan::load(&path).unwrap(), external);
        let (center, span) = bounds(&s.active_plan, 2.).unwrap();
        for p in &s.active_plan.waypoints {
            let [x, y] = atlas::project([p.lat, p.lon]);
            assert!((x - center[0]).abs() < span / 2.);
            assert!((y - center[1]).abs() < span / 4.);
        }
    }
}
