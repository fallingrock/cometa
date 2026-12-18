use super::{
    dt_text, dt_text_ms,
    review::{Cause, Event, Review},
    share::Share,
    Mission,
};
use crate::{
    i18n::t,
    theme::*,
    widgets::{self, Kind},
};
use egui::{RichText, Ui};
use std::sync::Arc;

#[derive(Default, Copy, Clone, PartialEq)]
enum Panel {
    #[default]
    None,
    Events,
    Share,
}

#[derive(Default)]
pub(super) struct Inspector {
    panel: Panel,
    share: Share,
}

impl Inspector {
    pub(super) fn expanded(&self) -> bool {
        self.panel != Panel::None
    }

    pub(super) fn poll_export(
        &mut self,
        ctx: &egui::Context,
        same_session: bool,
    ) -> Option<&'static str> {
        self.share.poll(ctx, same_session)
    }

    pub(super) fn finish_export(&mut self, same_session: bool) {
        // Selection may have changed since the last UI poll. Drop only
        // the old choice, then join any write that was already started.
        if !same_session {
            self.share.reset();
        }
        self.share.finish();
    }

    pub fn reset(&mut self) {
        self.panel = if crate::preview_panel("timeline") {
            Panel::Events
        } else if crate::preview_panel("share") {
            Panel::Share
        } else {
            Panel::None
        };
        self.share.reset();
    }

    /// Warning shown by the inspector at `time`, without drawing it.
    pub fn warning_at(&self, r: &Review, time: f64) -> Option<Cause> {
        if self.panel != Panel::None {
            return None;
        }
        r.current_event(time).map(|e| e.kind)
    }

    /// The catalog holds immutable snapshots. A live journal must never be
    /// substituted here or exported while it is still changing.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        mission: &Arc<Mission>,
        r: &Arc<Review>,
        time: f64,
        hud: bool,
    ) -> (Option<f64>, Option<Cause>) {
        let mut seek = None;
        let mut displayed_warning = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            let next = r.events.partition_point(|e| e.start_s <= time);
            let at = r.current_event(time);
            let suffix = if r.events_truncated { "+" } else { "" };
            let name = format!("{} · {}{suffix}", t("Cronología"), r.events.len());
            for (panel, label) in [
                (Panel::Events, name.as_str()),
                (Panel::Share, t("Exportar")),
            ] {
                let active = self.panel == panel;
                let kind = if active { Kind::Selected } else { Kind::Ghost };
                if widgets::pill_button(ui, label, kind, true).clicked() {
                    self.panel = if active { Panel::None } else { panel };
                    if !active {
                        // Pause on the exact instant whose track is being inspected.
                        seek = Some(time);
                    }
                    self.share.close_panel();
                }
            }
            if self.panel == Panel::None {
                if let Some(e) = at {
                    displayed_warning = Some(e.kind);
                    ui.colored_label(AMB, t(e.kind.label()));
                } else if let Some(e) = r.events.get(next) {
                    let label = format!("{}  {}  ›", dt_text(e.start_s), t(e.kind.label()));
                    if widgets::pill_button(ui, &label, Kind::Ghost, true).clicked() {
                        seek = Some(e.inspect());
                    }
                }
            }
        });
        match self.panel {
            Panel::Events => {
                if let Some(target) = events(ui, r, time) {
                    seek = Some(target);
                }
            }
            Panel::Share => {
                let track = subtitle_track(mission, time, hud);
                self.share.show(ui, mission, r, track);
            }
            Panel::None => (),
        }
        (seek, displayed_warning)
    }
}

pub(super) fn subtitle_track(mission: &Mission, time: f64, hud: bool) -> Option<(usize, bool)> {
    let (clip, track) = mission.playback_clip_at(time, hud)?;
    let index = mission.videos.iter().position(|v| std::ptr::eq(v, clip))?;
    let hud = clip.hud.as_ref().is_some_and(|h| h.path == track.path);
    Some((index, hud))
}

fn events(ui: &mut Ui, r: &Review, time: f64) -> Option<f64> {
    let mut seek = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 20.;
        ui.label(RichText::new(t("Diagnóstico")).font(head(FONT_BODY)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(MUT, format!("MP4 · {}", r.readable_clips));
        });
    });
    let age = r
        .peak_age_ms
        .map_or_else(|| t("Sin datos").to_owned(), |v| format!("{v:.0} ms"));
    super::readings(ui, &[("Edad máxima de telemetría", age, TXT)]);
    if let Some(n) = r.dropped_pairs {
        if n > 0 {
            super::readings(
                ui,
                &[("Pares descartados al grabar", format!("≥ {n}"), AMB)],
            );
        } else {
            ui.colored_label(MUT, t("Sin descartes MP4 notificados"));
        }
    }
    for (label, n) in [
        ("Grabación parcial", r.partial_clips),
        ("Hora aproximada", r.estimated_clocks),
        ("No se puede leer esta grabación", r.unreadable_clips),
    ] {
        if n > 0 {
            super::readings(ui, &[(label, n.to_string(), AMB)]);
        }
    }
    if r.dropped_pairs.is_some() {
        ui.label(
            RichText::new(t(
                "El contador MP4 no incluye los fotogramas perdidos antes de llegar al visor.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
    }
    if r.events.is_empty() {
        let msg = if r.age_samples == 0 {
            "Sin datos suficientes para evaluar el enlace."
        } else {
            "Sin incidencias registradas"
        };
        ui.colored_label(MUT, t(msg));
    } else {
        if r.events_truncated {
            ui.colored_label(
                AMB,
                t("La cronología y el informe incluyen solo las primeras 10 000 incidencias."),
            );
        }
        if r.has_video_gap() {
            ui.colored_label(
                MUT,
                t("Un tramo sin grabación no confirma un fallo de enlace."),
            );
        }
        let compact = ui.available_width() < 470.;
        let row_height = if compact {
            CONTROL_H_SM * 2. + SPACE_1
        } else {
            CONTROL_H_SM
        };
        egui::ScrollArea::vertical()
            .id_salt("review-events")
            .max_height(if compact {
                2.5 * row_height
            } else {
                3.5 * row_height
            })
            .auto_shrink([false, true])
            .show_rows(ui, row_height, r.events.len(), |ui, rows| {
                for i in rows {
                    let e = r.events[i];
                    ui.push_id(i, |ui| {
                        if let Some(target) = event_row(ui, e, time) {
                            seek = Some(target);
                        }
                    });
                }
            });
    }
    seek
}

fn event_row(ui: &mut Ui, e: Event, time: f64) -> Option<f64> {
    let mut seek = None;
    let compact = ui.available_width() < 470.;
    let point = e.start_s == e.end_s;
    let active = e.active(time);
    let kind = if active { Kind::Selected } else { Kind::Ghost };
    let mut label = t(e.kind.label()).to_owned();
    if !point {
        label.push_str(&format!(" · {:.2} s", e.end_s - e.start_s));
    }
    if compact {
        ui.spacing_mut().item_spacing.y = SPACE_1;
        if widgets::pill_button(ui, &label, kind, true)
            .on_hover_text(&label)
            .clicked()
        {
            seek = Some(e.inspect());
        }
    }
    ui.horizontal(|ui| {
        if widgets::pill_button(ui, &dt_text_ms(e.start_s), kind, true).clicked() {
            seek = Some(e.start_s);
        }
        if !point && widgets::pill_button(ui, &dt_text_ms(e.end_s), Kind::Ghost, true).clicked() {
            seek = Some(e.end_s);
        }
        if compact {
            return;
        }
        let name = elide(ui, &label, &head(FONT_BODY), ui.available_width() - SPACE_3);
        if widgets::pill_button(ui, &name, kind, true)
            .on_hover_text(label)
            .clicked()
        {
            seek = Some(e.inspect());
        }
    });
    seek
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::Sample;
    use egui::{Event as Input, PointerButton, Pos2};

    #[test]
    fn closing_after_selection_change_drops_only_the_uncollected_choice() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        for (case, start_write, final_revision, saved) in [
            ("changed", false, 2, false),
            ("unchanged", false, 1, true),
            ("writing", true, 2, true),
        ] {
            let mut player = crate::player::MissionPlayer::default();
            player.select(&Mission::default(), 1);
            let path = dir.path().join(format!("{case}.json"));
            let (tx, rx) = futures::channel::oneshot::channel();
            player.inspector.share.choose_test_summary(rx);
            tx.send(Some(path.clone())).unwrap();
            if start_write {
                assert_eq!(player.poll_export(&ctx, 1), None);
            }
            // Close immediately, without a UI poll for the new selection.
            player.finish_export(final_revision);
            if saved {
                let bytes = std::fs::read(path).unwrap();
                let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(report["format"], "cometa.review.v1");
            } else {
                assert!(!path.exists());
            }
        }
    }

    #[test]
    fn only_a_visible_inline_warning_replaces_the_reading_warning() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let m = Arc::new(Mission {
            samples: vec![Sample {
                time: 100.,
                link_age_ms: Some(5000.),
                ..Default::default()
            }],
            ..Default::default()
        });
        let review = Arc::new(Review::new(&m));
        assert!(!review.has_video_gap());
        let mut panel = Inspector::default();
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            panel.panel = Panel::None;
            let (_, shown) = panel.show(ui, &m, &review, 0., false);
            assert_eq!(shown, Some(Cause::StaleTelemetry));
            panel.panel = Panel::Events;
            let (_, shown) = panel.show(ui, &m, &review, 0., false);
            assert_eq!(shown, None);
        });
        frame.textures_delta.clear();
    }

    #[test]
    fn opening_the_timeline_pauses_and_tapping_a_gap_inspects_its_interior() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut panel = Inspector::default();
        let m = Arc::new(Mission {
            samples: (0..=4)
                .map(|s| Sample {
                    time: 100. + s as f64,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        let review = Arc::new(Review::new(&m));
        let mut frame = |events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut action = None;
            let mut bounds = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_width(660.);
                let origin = ui.next_widget_position();
                (action, _) = panel.show(ui, &m, &review, 1., false);
                bounds = egui::Rect::from_min_max(origin, ui.min_rect().max);
            });
            output.textures_delta.clear();
            (action, bounds, panel.expanded())
        };
        let click = |pos: Pos2, pressed| Input::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let (_, rect, expanded) = frame(vec![]);
        assert!(!expanded);
        let first = rect.left_top() + egui::vec2(20., CONTROL_H_SM / 2.);
        frame(vec![Input::PointerMoved(first), click(first, true)]);
        let (pause, _, expanded) = frame(vec![click(first, false)]);
        assert!(expanded);
        assert_eq!(pause, Some(1.));
        let (_, rect, _) = frame(vec![]);
        let middle = rect.left_bottom() + egui::vec2(262., -CONTROL_H_SM / 2.);
        frame(vec![Input::PointerMoved(middle), click(middle, true)]);
        let (seek, _, _) = frame(vec![click(middle, false)]);
        assert_eq!(seek, Some(2.));
    }
}
