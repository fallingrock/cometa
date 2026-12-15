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

/// A virtual list keeps even a 5,000 point survey navigable. A click on a map
/// marker reveals the same row. Only the dedicated delete control edits it.
pub(super) fn point_list(studio: &mut MapStudio, ui: &mut Ui) -> Option<Point> {
    let waypoints = &studio.active_plan.waypoints;
    if waypoints.is_empty() {
        return None;
    }
    let count = waypoints.len();
    let mut center = None;
    let mut remove = None;
    let distances = &studio.point_distances;
    let local = !studio.example_profile.is_empty();
    let width = (ui.available_width() - TOUCH_MIN - SPACE_3).max(64.);
    let columns = |ui: &Ui, rect: Rect, values: [&str; 3], header: bool, color| {
        let font = if header {
            medium(FONT_SMALL)
        } else {
            mono(FONT_BODY)
        };
        let x = rect.left() + SPACE_2;
        let y = rect.center().y;
        for (i, value) in values.into_iter().enumerate() {
            let (left, right) = [(0., 0.26), (0.27, 0.64), (0.65, 1.)][i];
            let room = (width - 2. * SPACE_2) * (right - left);
            let edge = x + (width - 2. * SPACE_2) * right;
            let (x, anchor) = if i == 0 {
                (x, Align2::LEFT_CENTER)
            } else {
                (edge, Align2::RIGHT_CENTER)
            };
            ui.painter_at(rect).text(
                Pos2::new(x, y),
                anchor,
                elide(ui, value, &font, room),
                font.clone(),
                color,
            );
        }
    };
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, 22.), Sense::hover());
    columns(
        ui,
        header,
        [t("Punto"), t("Distancia"), t("Cota")],
        true,
        MUT,
    );
    let mut scroll = ScrollArea::vertical()
        .id_salt(("points", &studio.active_plan.id))
        .max_height(3. * TOUCH_MIN)
        .content_margin(0);
    if std::mem::take(&mut studio.reveal_point) {
        if let Some(i) = studio.selected_point {
            scroll = scroll.vertical_scroll_offset(i.saturating_sub(1) as f32 * TOUCH_MIN);
        }
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        scroll.show_rows(ui, TOUCH_MIN, count, |ui, rows| {
            for i in rows {
                let w = &waypoints[i];
                let coords = [w.lat, w.lon];
                let distance = distances.get(i).copied();
                let terrain = if local {
                    bundled::elevation(coords)
                } else {
                    distance.and_then(|m| {
                        let line = &studio.profile.points;
                        let idx = line.partition_point(|p| p.dist_m < m - 0.01);
                        line.get(idx)
                            .filter(|p| (p.dist_m - m).abs() < 0.01)?
                            .ground_m
                    })
                };
                let n = format!("{:02}", i + 1);
                let d = crate::missions_ui::charts::quantity(distance, 0, "m");
                let ground = crate::missions_ui::charts::quantity(terrain, 0, "m");
                let full = format!(
                    "{} {n} · {d} · {} {ground} · {:.6}, {:.6} · {:.0} m",
                    t("Punto"),
                    t("Cota"),
                    w.lat,
                    w.lon,
                    w.alt_m
                );
                let selected = studio.selected_point == Some(i);
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = TOUCH_MIN;
                    ui.spacing_mut().item_spacing.x = SPACE_1;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, TOUCH_MIN), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, selected, &full)
                    });
                    let fill = if selected {
                        GRN_BG
                    } else if response.hovered() {
                        G3
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if response.has_focus() {
                        Stroke::new(2., ICE)
                    } else if selected {
                        Stroke::new(1., GRN_LINE)
                    } else {
                        Stroke::NONE
                    };
                    ui.painter()
                        .rect(rect, RADIUS, fill, stroke, egui::StrokeKind::Inside);
                    columns(
                        ui,
                        rect,
                        [&n, &d, &ground],
                        false,
                        if selected { GRN } else { TXT },
                    );
                    if response
                        .on_hover_text(&full)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        studio.selected_point = Some(i);
                        center = Some(atlas::project(coords));
                    }
                    let (rect, delete) =
                        ui.allocate_exact_size(Vec2::splat(TOUCH_MIN), Sense::click());
                    let name = format!("{} · {full}", t("Eliminar"));
                    delete
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if delete.has_focus() {
                        ui.painter().rect_stroke(
                            rect,
                            RADIUS,
                            Stroke::new(2., ICE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    widgets::icon(
                        ui.painter(),
                        "close",
                        rect.center(),
                        15.,
                        if delete.hovered() { RED } else { MUT },
                    );
                    if delete
                        .on_hover_text(name)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
        });
    });
    if let Some(i) = remove {
        studio.active_plan.waypoints.remove(i);
        studio.selected_point = None;
        studio.invalidate_profile();
    } else if let Some((i, w)) = studio
        .selected_point
        .and_then(|i| waypoints.get(i).map(|w| (i, w)))
    {
        ui.label(
            RichText::new(format!(
                "{:02}   {:.6}, {:.6}   ·   {:.0} m",
                i + 1,
                w.lat,
                w.lon,
                w.alt_m
            ))
            .color(ICE)
            .font(mono(FONT_LABEL)),
        );
    }
    center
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
