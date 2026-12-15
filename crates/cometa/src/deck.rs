//! Geometría de la cabina y accesos de Grafito, en puntos lógicos.
use crate::{grafito::layout as g, i18n, theme::*, widgets};
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub compact: bool,
    pub top: Rect,
    pub left: Rect,
    pub video: Rect,
    pub right: Rect,
    pub bottom: Rect,
}

impl Frame {
    pub fn new(r: Rect) -> Self {
        let compact = r.width() < 1152. || r.height() < 720.;
        let rail = if compact {
            g::COMPACT_RAIL
        } else {
            g::STANDARD_RAIL
        };
        let footer = if compact {
            g::COMPACT_FOOTER
        } else {
            g::STANDARD_FOOTER
        };
        let top = r.with_max_y(r.top() + g::STANDARD_HEADER);
        let bottom = r.with_min_y(r.bottom() - footer);
        let middle = r.with_min_y(top.bottom()).with_max_y(bottom.top());
        let left = middle.with_max_x(middle.left() + rail);
        let right = middle.with_min_x(middle.right() - rail);
        let video = middle.with_min_x(left.right()).with_max_x(right.left());
        Self {
            compact,
            top,
            left,
            video,
            right,
            bottom,
        }
    }

    /// Marca, fuente, registro, Autopilot, enlace, batería y menú.
    pub fn slots(&self) -> [Rect; 7] {
        let r = self.top;
        let half = if self.compact {
            g::COMPACT_AUTOPILOT_WIDTH
        } else {
            g::STANDARD_AUTOPILOT_WIDTH
        } * 0.5;
        let center = r.center().x;
        let start = self.left.right();
        let end = self.right.left();
        let split = (start + center - half) * 0.5;
        let cuts = [
            r.left(),
            start,
            split,
            center - half,
            center + half,
            2. * center - split,
            end,
            r.right(),
        ];
        std::array::from_fn(|i| r.with_min_x(cuts[i]).with_max_x(cuts[i + 1]))
    }
    /// Mando y GPS coinciden con los laterales. El ascenso queda en el eje óptico.
    pub fn cells(&self) -> [Rect; 7] {
        let r = self.bottom;
        std::array::from_fn(|i| {
            let at = |j| match j {
                0 => r.left(),
                7 => r.right(),
                _ => self.video.left() + (j - 1) as f32 * self.video.width() / 5.,
            };
            r.with_min_x(at(i)).with_max_x(at(i + 1))
        })
    }
}

pub fn rail_header(ui: &mut Ui, title: &str) {
    let (r, _) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width(),
            if ui.available_height() < 540. {
                42.
            } else {
                48.
            },
        ),
        Sense::hover(),
    );
    let p = ui.painter_at(r);
    let bounds = p.text(
        r.center(),
        Align2::CENTER_CENTER,
        elide(ui, i18n::t(title), &medium(FONT_LABEL), r.width() - 6.),
        medium(FONT_LABEL),
        MUT,
    );
    if bounds.width() + 30. <= r.width() {
        for range in [
            r.left()..=bounds.left() - 10.,
            bounds.right() + 10. ..=r.right(),
        ] {
            p.hline(range, r.center().y, Stroke::new(1., G2));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Surface {
    Bare,
    Light,
    Button,
    Ice,
    Glass,
    Live,
    Cut,
}

pub fn action(
    ui: &mut Ui,
    r: Rect,
    icon: &str,
    label: &str,
    key: &str,
    surface: Surface,
    size: f32,
) -> Response {
    let t = i18n::render(label);
    let id = match icon {
        "log" | "pause" | "record" => icon,
        _ => label,
    };
    let resp = ui
        .interact(r, ui.scope_id().with((icon, id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), t.as_ref()));
    let p = ui.painter_at(r);
    let (fill, edge, fg) = match surface {
        Surface::Light => (
            if resp.is_pointer_button_down_on() {
                MUT
            } else if resp.hovered() {
                TXT
            } else {
                ACCENT
            },
            Color32::TRANSPARENT,
            INK,
        ),
        Surface::Button => (G3, EDGE, TXT),
        Surface::Ice => (ICE_BG, rgba(crate::grafito::extra::AUTOPILOT_EDGE), ICE),
        Surface::Live => (GRN_BG, GRN_LINE, GRN),
        Surface::Cut => (RED_BG, RED_LINE, RED),
        Surface::Glass => (HUD_PANEL, HUD_LINE, HUD_TXT),
        Surface::Bare => (
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            if icon == "orbit" || icon == "pad" {
                ICE
            } else {
                TXT
            },
        ),
    };
    let hot = resp.hovered() && surface != Surface::Light;
    p.rect(
        r,
        8.,
        if hot { G4 } else { fill },
        Stroke::new(1., if hot { LINE } else { edge }),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        p.rect_stroke(
            r.shrink(2.),
            7.,
            Stroke::new(
                3.,
                if surface == Surface::Light {
                    INK
                } else {
                    ACCENT
                },
            ),
            StrokeKind::Inside,
        );
    }
    let mut font = if icon == "log" && label.contains(':') {
        mono_bold(size)
    } else {
        head(size)
    };
    let width = |f: &egui::FontId| p.layout_no_wrap(t.to_string(), f.clone(), fg).size().x;
    let key_g = p.layout_no_wrap(key.to_owned(), mono(FONT_LABEL), MUT);
    let key_w = if !key.is_empty() && width(&font) + key_g.size().x + 66. <= r.width() {
        key_g.size().x.max(16.) + 24.
    } else {
        0.
    };
    let icon_w =
        if !icon.is_empty() && (label.is_empty() || width(&font) + key_w + 36. <= r.width()) {
            if label.is_empty() {
                20.
            } else {
                29.
            }
        } else {
            0.
        };
    let limit = (r.width() - icon_w - key_w - 10.).max(5.);
    while font.size > 12. && width(&font) > limit {
        font.size -= 1.;
    }
    let txt = elide(ui, &t, &font, limit);
    let g = p.layout_no_wrap(txt.clone(), font, fg);
    let mut x = r.center().x - (icon_w + key_w + g.size().x) * 0.5;
    if icon_w > 0. {
        widgets::icon(&p, icon, Pos2::new(x + 10., r.center().y), 20., fg);
        x += icon_w;
    }
    let end = x + g.size().x;
    p.galley(Pos2::new(x, r.center().y - g.size().y * 0.5), g, fg);
    if key_w > 0. {
        let kr = Rect::from_center_size(
            Pos2::new(end + key_w * 0.5 + 5., r.center().y),
            Vec2::new(key_w - 10., 23.),
        );
        p.rect(kr, 4., G3, Stroke::new(1., EDGE), StrokeKind::Inside);
        p.galley(kr.center() - key_g.size() * 0.5, key_g, MUT);
    }
    if txt != t || key_w == 0. && !key.is_empty() {
        resp.on_hover_text(format!("{t}  {key}"))
    } else {
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_matches_grafito_and_centres_all_instruments() {
        for (w, h, rail, vw, vh) in [
            (1280., 800., 148., 984., 640.),
            (960., 600., 132., 696., 456.),
        ] {
            let frame = Frame::new(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)));
            assert_eq!(frame.left.width(), rail);
            assert_eq!(frame.right.width(), rail);
            assert_eq!(frame.video.size(), Vec2::new(vw, vh));
            assert_eq!(frame.top.height(), 66.);
        }
        for width in (960..=2600).step_by(7) {
            let bounds = Rect::from_min_size(Pos2::new(17., 8.), Vec2::new(width as f32, 810.));
            let f = Frame::new(bounds);
            for grid in [f.slots(), f.cells()] {
                assert!(grid.iter().all(|r| bounds.contains_rect(*r)
                    && r.width() >= TOUCH_MIN
                    && r.height() >= TOUCH_MIN));
                assert!(grid.windows(2).all(|p| p[0].right() <= p[1].left()));
                assert!((grid[3].center().x - f.video.center().x).abs() < 0.001);
                assert_eq!(grid[0].width(), grid[6].width());
            }
        }
    }
}
