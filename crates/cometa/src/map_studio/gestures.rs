//! Pointer navigation shared by the mission map and every Map Studio mode.
use super::{screen_to_merc, Point, Pos2, Rect, Ui, Vec2, WORLD};
use egui::{Event, MouseWheelSource, Response, TouchDeviceId, TouchId, TouchPhase};

#[derive(Default, Clone)]
struct State {
    pass: u64,
    // These are registered after the canvas, like egui's own hit regions.
    covers: Vec<Rect>,
    fingers: Vec<(TouchDeviceId, TouchId, Pos2)>,
    blocked: bool,
    pinching: bool,
    ignore_release: bool,
}

impl State {
    fn pair(&self) -> Option<(Pos2, f32)> {
        let [(device, _, a), (other, _, b)] = self.fingers.as_slice() else {
            return None;
        };
        let distance = a.distance(*b);
        (!self.blocked && device == other && distance >= 1.).then(|| (a.lerp(*b, 0.5), distance))
    }

    fn touch(&mut self, ui: &Ui, available: impl Fn(Pos2) -> bool, view: &mut View<'_>) {
        // winit emits a synthetic mouse drag for finger one as well as Touch for
        // every finger. Process raw contacts so even a pinch that starts and ends
        // inside one frame is observed, without requiring a previous mouse hover.
        let contacts = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match *e {
                    Event::Touch {
                        device_id,
                        id,
                        phase,
                        pos,
                        ..
                    } => Some((device_id, id, phase, pos)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        let mut start = self.pair();
        let mut end = start;
        for (device, id, phase, pos) in contacts {
            let index = self
                .fingers
                .iter()
                .position(|&(d, f, _)| d == device && f == id);
            match phase {
                TouchPhase::Start if index.is_none() => {
                    self.blocked |= !available(pos);
                    self.fingers.push((device, id, pos));
                    self.pinching |= self.fingers.len() >= 2;
                    start = self.pair();
                    end = start;
                }
                TouchPhase::Move => {
                    if let Some(i) = index {
                        self.fingers[i].2 = pos;
                        if self.fingers.len() == 2 {
                            end = self.pair();
                        }
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    if let Some(i) = index {
                        self.fingers.swap_remove(i);
                    }
                }
                _ => {}
            }
        }
        if let (Some((from, a)), Some((to, b))) = (start, end) {
            if from != to || a != b {
                view.apply(from, to, f64::from(b) / f64::from(a));
            }
        }
    }
}

/// Register the entire floating panel, including gaps between its buttons.
/// egui only hit-tests the primary pointer. A second finger can land here too.
pub(super) fn cover(ui: &Ui, rect: Rect) {
    ui.data_mut(|d| {
        d.get_temp_mut_or_default::<State>(ui.scope_id())
            .covers
            .push(rect)
    });
}

/// A stationary first finger may still synthesize a click on its button when
/// the second finger was moving. Do not steal normal taps on that same button.
pub(super) fn allow_control_click(ui: &Ui) -> bool {
    ui.data_mut(|d| {
        !d.get_temp_mut_or_default::<State>(ui.scope_id())
            .ignore_release
    })
}

pub(crate) struct Navigation {
    pub changed: bool,
    pub suppress_click: bool,
}

struct View<'a> {
    rect: Rect,
    center: &'a mut Point,
    span: &'a mut f64,
    minimum: f64,
}

impl View<'_> {
    /// The point under the old midpoint must end up under the new midpoint,
    /// even if the zoom hits a limit while the fingers are translating.
    fn apply(&mut self, from: Pos2, to: Pos2, zoom: f64) {
        if !from.is_finite() || !to.is_finite() || !zoom.is_finite() || zoom <= 0. {
            return;
        }
        let before = screen_to_merc(from, self.rect, *self.center, *self.span);
        *self.span = (*self.span / zoom).clamp(self.minimum, WORLD);
        let after = screen_to_merc(to, self.rect, *self.center, *self.span);
        for axis in 0..2 {
            self.center[axis] =
                (self.center[axis] + (before[axis] - after[axis])).clamp(-WORLD / 2., WORLD / 2.);
        }
    }
}

pub(crate) fn navigate(
    ui: &Ui,
    response: &Response,
    center: &mut Point,
    span: &mut f64,
    minimum: f64,
) -> Navigation {
    let pass = ui.ctx().cumulative_pass_nr();
    let mut state = ui
        .data_mut(|d| d.remove_temp::<State>(ui.scope_id()))
        .unwrap_or_default();
    let focused = ui.input(|i| i.focused);
    if state.pass + 1 != pass || !focused {
        state = State::default();
    }
    state.pass = pass;
    let enabled =
        response.enabled() && ui.memory(|m| m.allows_interaction(response.layer_id)) && focused;
    let covers = std::mem::take(&mut state.covers);
    let available = |pos: Pos2| {
        enabled
            && response.interact_rect.contains(pos)
            && !covers.iter().any(|r| r.contains(pos))
            && ui.ctx().layer_id_at(pos) == Some(response.layer_id)
    };
    let old = (*center, *span);
    if enabled {
        super::controls::keyboard(response, center, span, minimum);
    }
    let mut view = View {
        rect: response.rect,
        center,
        span,
        minimum,
    };

    if enabled {
        state.touch(ui, available, &mut view);
    }
    let mut suppress_click = !enabled || state.pinching || state.blocked;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let origin = ui.input(|i| {
        i.pointer.press_origin().or_else(|| {
            i.pointer
                .interact_pos()
                .filter(|_| i.pointer.any_released())
        })
    });
    suppress_click |= origin.is_some_and(|p| !available(p));
    if !suppress_click {
        let drag = response.drag_delta();
        if drag != Vec2::ZERO {
            view.apply(view.rect.center(), view.rect.center() + drag, 1.);
        }
        if let Some(anchor) = pointer.filter(|&p| available(p)) {
            // macOS PinchGesture arrives as Zoom. Ctrl/Command-wheel also
            // contributes to zoom_delta, with its normal scroll already removed.
            let (zoom, scroll, source) = ui.input_mut(|i| {
                (
                    i.zoom_delta(),
                    std::mem::take(&mut i.smooth_scroll_delta),
                    i.scroll_source(),
                )
            });
            let trackpad = matches!(
                source,
                Some(MouseWheelSource::Trackpad | MouseWheelSource::Momentum)
            );
            let (pan, wheel_zoom) = if trackpad {
                (scroll, 1.)
            } else {
                (Vec2::new(scroll.x, 0.), (f64::from(scroll.y) / 200.).exp())
            };
            if zoom != 1. || scroll != Vec2::ZERO {
                view.apply(anchor, anchor + pan, f64::from(zoom) * wheel_zoom);
                suppress_click = true;
            }
        }
    }
    state.ignore_release = state.pinching && ui.input(|i| i.pointer.any_click());
    if !ui.input(|i| i.any_touches()) {
        state.fingers.clear();
        state.pinching = false;
        state.blocked = false;
    }
    state.covers = covers;
    state.covers.clear();
    ui.data_mut(|d| d.insert_temp(ui.scope_id(), state));
    Navigation {
        changed: old != (*center, *span),
        suppress_click,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::CometaApp,
        map_studio::{self, StudioMode},
    };
    use egui::{pos2, vec2, Context, MouseWheelUnit, PointerButton, RawInput, TouchPhase::*};

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
        Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        }
    }

    fn scroll(source: MouseWheelSource, delta: Vec2) -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta,
            phase: Move,
            source,
            modifiers: Default::default(),
        }
    }

    struct Studio {
        app: CometaApp,
        ctx: Context,
        rect: Rect,
    }

    impl Studio {
        fn new(mode: StudioMode) -> Self {
            let (mut app, ctx) = crate::app::interaction::isolated_app();
            app.map_studio.open_with(mode);
            app.map_studio.dock_open = false;
            app.map_studio.active_plan.waypoints.clear();
            app.missions.map.center = [0., 0.];
            app.missions.map.span = 960.;
            let mut studio = Self {
                app,
                ctx,
                rect: Rect::from_min_size(Pos2::ZERO, vec2(960., 600.)),
            };
            studio.frame(vec![]);
            studio.frame(vec![]);
            studio
        }

        fn frame(&mut self, events: Vec<Event>) {
            let mut out = self.ctx.run_ui(
                RawInput {
                    screen_rect: Some(self.rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    map_studio::show(&mut self.app, ui.ctx(), self.rect);
                },
            );
            out.textures_delta.clear();
        }

        fn view(&self) -> (Point, f64) {
            let map = &self.app.missions.map;
            (map.center, map.span)
        }
    }

    #[test]
    fn mission_map_consumes_wheel_scroll_and_respects_the_clip() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let mut map = crate::atlas_ui::Map::default();
        map.span = 1_280.;
        map.frame_track = true;
        let frame = |map: &mut crate::atlas_ui::Map, events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                events,
                ..Default::default()
            };
            let mut canvas = Rect::NOTHING;
            let mut out = ctx.run_ui(input, |ui| {
                let area = egui::ScrollArea::vertical()
                    .max_height(380.)
                    .show(ui, |ui| {
                        canvas = map.draw(ui, None, 520., true).rect;
                        ui.add_space(400.);
                    });
                assert_eq!(area.state.unclamped_offset(), vec2(0., 0.));
            });
            out.textures_delta.clear();
            canvas
        };
        frame(&mut map, vec![]);
        let rect = frame(&mut map, vec![]);
        let pos = pos2(300., 200.);
        let at = screen_to_merc(pos, rect, map.center, map.span);
        frame(&mut map, vec![Event::PointerMoved(pos), Event::Zoom(2.)]);
        assert!(!map.frame_track);
        assert_eq!(map.span, 640.);
        assert_eq!(screen_to_merc(pos, rect, map.center, map.span), at);
        frame(
            &mut map,
            vec![scroll(MouseWheelSource::Wheel, vec2(0., -4.))],
        );
        assert!(map.span > 640.);
        assert_eq!(screen_to_merc(pos, rect, map.center, map.span), at);
        let zoomed = (map.center, map.span);
        frame(
            &mut map,
            vec![Event::PointerMoved(pos2(300., 470.)), Event::Zoom(0.5)],
        );
        assert_eq!((map.center, map.span), zoomed);
        frame(
            &mut map,
            vec![
                touch(1, Start, pos),
                touch(2, Start, pos2(400., 200.)),
                touch(2, Move, pos2(500., 200.)),
                touch(1, End, pos),
                touch(2, End, pos2(500., 200.)),
            ],
        );
        assert_eq!(map.span, zoomed.1 / 2.);
    }

    #[test]
    fn pinch_started_on_a_control_does_not_click_the_control() {
        let mut s = Studio::new(StudioMode::Explore);
        let a = pos2(920., 480.);
        let b = pos2(620., 300.);
        s.frame(vec![
            touch(1, Start, a),
            Event::PointerMoved(a),
            button(a, true),
        ]);
        s.frame(vec![touch(2, Start, b), touch(2, Move, pos2(400., 200.))]);
        s.frame(vec![
            touch(2, End, b),
            touch(1, End, a),
            button(a, false),
            Event::PointerGone,
        ]);
        assert_eq!(s.view(), ([0., 0.], 960.));
        s.frame(vec![Event::PointerMoved(a), button(a, true)]);
        s.frame(vec![button(a, false)]);
        assert_eq!(s.view(), ([0., 0.], 640.));
    }

    #[test]
    fn trackpad_pinch_anchors_to_pointer_and_scroll_pans_both_axes() {
        let mut s = Studio::new(StudioMode::Explore);
        let cursor = pos2(240., 200.);
        s.frame(vec![Event::PointerMoved(cursor), Event::Zoom(2.)]);
        assert_eq!(s.view(), ([-120., 50.], 480.));
        s.frame(vec![scroll(MouseWheelSource::Trackpad, vec2(4., -6.))]);
        assert_eq!(s.view(), ([-122., 47.], 480.));
        s.frame(vec![scroll(MouseWheelSource::Momentum, vec2(2., 2.))]);
        assert_eq!(s.view(), ([-123., 48.], 480.));
        assert_eq!(s.ctx.zoom_factor(), 1.);
        s.frame(vec![Event::PointerMoved(pos2(40., 32.)), Event::Zoom(2.)]);
        assert_eq!(s.view(), ([-123., 48.], 480.));
    }

    #[test]
    fn touchscreen_translates_and_zooms_without_moving_comparison_split() {
        let mut s = Studio::new(StudioMode::Compare);
        let a = pos2(480., 200.);
        let b = pos2(580., 200.);
        s.frame(vec![
            touch(1, Start, a),
            Event::PointerMoved(a),
            button(a, true),
            touch(2, Start, b),
        ]);
        let c = pos2(450., 230.);
        s.frame(vec![
            touch(1, Move, c),
            Event::PointerMoved(c),
            touch(2, Move, pos2(650., 230.)),
        ]);
        assert_eq!(s.view(), ([15., 65.], 480.));
        assert_eq!(s.app.map_studio.split_x, 0.5);
        s.frame(vec![
            touch(2, End, pos2(650., 230.)),
            touch(1, Move, a),
            Event::PointerMoved(a),
        ]);
        assert_eq!(s.view(), ([15., 65.], 480.));
        assert_eq!(s.app.map_studio.split_x, 0.5);
        s.frame(vec![touch(1, End, a), button(a, false), Event::PointerGone]);
        s.frame(vec![Event::PointerMoved(a), button(a, true)]);
        s.frame(vec![Event::PointerMoved(pos2(720., 200.))]);
        assert_eq!(s.app.map_studio.split_x, 0.75);
        assert_eq!(s.view(), ([15., 65.], 480.));
    }

    #[test]
    fn releasing_a_stationary_first_finger_never_adds_a_waypoint() {
        for first_up in [true, false] {
            let mut s = Studio::new(StudioMode::Plan);
            let a = pos2(240., 300.);
            let b = pos2(360., 300.);
            let c = pos2(480., 300.);
            s.frame(vec![
                touch(1, Start, a),
                Event::PointerMoved(a),
                button(a, true),
            ]);
            s.frame(vec![touch(2, Start, b), touch(2, Move, c)]);
            assert_eq!(s.view(), ([-120., 0.], 480.));
            let one = vec![touch(1, End, a), button(a, false), Event::PointerGone];
            let two = vec![touch(2, End, c)];
            let (first, last) = if first_up { (one, two) } else { (two, one) };
            s.frame(first);
            s.frame(last);
            assert!(s.app.map_studio.active_plan.waypoints.is_empty());
            s.frame(vec![
                touch(1, Start, a),
                Event::PointerMoved(a),
                button(a, true),
            ]);
            s.frame(vec![touch(1, End, a), button(a, false), Event::PointerGone]);
            assert_eq!(s.app.map_studio.active_plan.waypoints.len(), 1);
        }
    }

    #[test]
    fn contact_over_a_control_blocks_the_whole_pinch_and_pinch_limits_are_finite() {
        let mut s = Studio::new(StudioMode::Explore);
        let a = pos2(240., 300.);
        let b = pos2(40., 32.);
        s.frame(vec![
            touch(1, Start, a),
            touch(2, Start, b),
            touch(2, Move, a),
            touch(2, Move, pos2(800., 300.)),
        ]);
        assert_eq!(s.view(), ([0., 0.], 960.));
        s.frame(vec![touch(1, Cancel, a), touch(2, Cancel, b)]);
        let center = s.rect.center();
        for zoom in [0., -1., f32::NAN, f32::INFINITY] {
            s.frame(vec![Event::PointerMoved(center), Event::Zoom(zoom)]);
            assert_eq!(s.view(), ([0., 0.], 960.));
        }
        s.frame(vec![Event::Zoom(1e8)]);
        assert_eq!(s.view(), ([0., 0.], 60.));
        s.frame(vec![Event::Zoom(1e-8)]);
        assert_eq!(s.view(), ([0., 0.], WORLD));
    }
}
