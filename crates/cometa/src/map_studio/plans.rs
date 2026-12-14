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
        self.plan_page = 0;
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

pub(super) fn controls(studio: &mut MapStudio, ui: &mut Ui) -> bool {
    if let Some(change) = &studio.pending_plan {
        let label = match change {
            Change::Replace(w) if w.is_empty() => "¿Quitar todos los puntos del plan?",
            Change::Replace(_) => "¿Sustituir los puntos por la rejilla?",
            Change::Select(_) => "¿Descartar los cambios sin guardar?",
        };
        ui.label(RichText::new(t(label)).color(AMB));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::pill_button(ui, "Cancelar", Kind::Normal, true).clicked() {
                studio.pending_plan = None;
            }
            if widgets::pill_button(ui, "Continuar", Kind::Ghost, true).clicked() {
                studio.apply_plan();
            }
        });
        return false;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        if !studio.saved_plans.is_empty() {
            let mut selected = None;
            egui::ComboBox::from_id_salt("studio-plans")
                .selected_text(t("Planes"))
                .width(94.)
                .show_ui(ui, |ui| {
                    for (n, plan) in studio.saved_plans.iter().enumerate().rev() {
                        let this = plan.id == studio.active_plan.id;
                        let name: String = plan.name.chars().take(35).collect();
                        let label = format!("{} · {} ({})", n + 1, name, plan.waypoints.len());
                        if ui.selectable_label(this, label).clicked() {
                            selected = Some(plan.clone());
                        }
                    }
                });
            if let Some(p) = selected {
                studio.request_plan(Change::Select(p));
            }
        }
        if widgets::pill_button(ui, "Nuevo", Kind::Normal, true).clicked() {
            studio.request_plan(Change::Select(studio.new_plan()));
        }
        if widgets::pill_button(
            ui,
            "Centrar",
            Kind::Ghost,
            !studio.active_plan.waypoints.is_empty(),
        )
        .clicked()
        {
            studio.focus_plan = true;
        }
    });
    studio.pending_plan.is_none()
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
