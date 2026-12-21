//! HUD sobre el vídeo: cinta de rumbo, horizonte artificial,
//! avisos y mensajes de interbloqueo. Port de `_draw_hud`,
//! `_draw_heading` y `_draw_horizon` de `display.py`.

use cometa_core::session::Snapshot;
use cometa_core::telemetry::mode_label;
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::theme::*;

pub struct HudInfo<'a> {
    pub snap: Option<&'a Snapshot>,
    pub video_live: bool,
    pub fps: f32,
    pub video_res: (u32, u32),
    /// Segundos desde que empezó la grabación (None = no grabando).
    pub rec_secs: Option<f64>,
    /// FAUNA: etiqueta del modelo activo (None = detección apagada).
    pub fauna_model: Option<&'a str>,
    pub hud_on: bool,
    /// Sobre un clip sin telemetría sincronizada no hay datos de vuelo que enseñar.
    pub flight_data: bool,
    /// Escala del HUD, derivada del panel completo (no del vídeo con barras).
    pub k: f32,
}

/// Furthest a speed or altitude tape tick reaches from its centre, as a share of the video height.
pub const TAPE_REACH: f32 = 0.22;

pub fn hud_k(rect: Rect) -> f32 {
    (rect.height() / 600.0).clamp(0.9, 2.5)
}

fn shadow_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    for d in [
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(-1.0, 1.0),
        Vec2::new(1.0, 1.0),
    ] {
        painter.text(pos + d, align, text, font.clone(), Color32::BLACK);
    }
    painter.text(pos, align, text, font, color);
}

/// Licence credit of the picture, bottom-left of the video and above `floor`.
pub fn credit(painter: &Painter, video: Rect, floor: f32, text: &str) {
    let g = painter.layout_no_wrap(text.to_owned(), medium(FONT_SMALL), HUD_MUT);
    let at = Pos2::new(
        video.left() + 16.,
        video.bottom().min(floor) - 12. - g.size().y,
    );
    painter.rect_filled(
        Rect::from_min_size(at, g.size()).expand2(Vec2::new(6., 3.)),
        4.,
        HUD_PANEL,
    );
    painter.galley(at, g, HUD_MUT);
}

fn line(painter: &Painter, pts: &[Pos2], color: Color32, width: f32) {
    painter.add(egui::Shape::line(
        pts.to_vec(),
        Stroke::new(width + 2.0, Color32::BLACK),
    ));
    painter.add(egui::Shape::line(pts.to_vec(), Stroke::new(width, color)));
}

fn boxed(painter: &Painter, rect: Rect, fill: Color32, outline: Color32) {
    painter.rect(
        rect,
        CornerRadius::same(RADIUS),
        fill,
        Stroke::new(1.0, outline),
        StrokeKind::Inside,
    );
}

fn rec_chip_rect(video: Rect, margin: f32, k: f32, galley: Vec2) -> Rect {
    let size = Vec2::new((galley.x + 40. * k).max(136.), 48.);
    Rect::from_min_size(
        Pos2::new(video.right() - margin - size.x, video.top() + margin),
        size,
    )
}

fn recording_plate(painter: &Painter, rect: Rect, secs: f64) -> Rect {
    let label = format!("REC {}", fmt_secs(secs));
    let font = mono_bold(FONT_BODY);
    let galley = painter.layout_no_wrap(label, font, HUD_TXT);
    let r = rec_chip_rect(rect, 16., 1., galley.size());

    painter.rect_filled(r, 8., HUD_PANEL);
    let alpha = rec_dot_alpha(secs);
    painter.circle_filled(
        r.left_center() + Vec2::new(20., 0.),
        5.,
        Color32::from_rgba_unmultiplied(RED_HI.r(), RED_HI.g(), RED_HI.b(), alpha),
    );
    painter.galley(
        r.center() - galley.size() * 0.5 + Vec2::new(8., 0.),
        galley,
        HUD_TXT,
    );
    r
}

fn chip_below(previous: Rect, gap: f32, size: Vec2) -> Rect {
    Rect::from_min_size(Pos2::new(previous.left(), previous.bottom() + gap), size)
}

/// Las tres placas se reparten el hueco anterior a la brújula. En compacta
/// la salida pasa a la segunda línea para no invadir los grados del rumbo.
fn top_plates(r: Rect) -> [Rect; 3] {
    let compact = r.width() < 1232.;
    let plate = |x, y, w, h| Rect::from_min_size(r.min + Vec2::new(x, y), Vec2::new(w, h));
    if compact {
        [
            plate(16., 16., 136., 48.),
            plate(160., 16., 112., 48.),
            plate(16., 72., 136., 44.),
        ]
    } else {
        [
            plate(164., 16., 128., 48.),
            plate(16., 16., 136., 48.),
            plate(304., 16., 108., 48.),
        ]
    }
}

pub fn stream_plate(r: Rect) -> Rect {
    top_plates(r)[2]
}

pub(crate) fn elrs_control_label(s: &Snapshot) -> &'static str {
    if s.crsf_gas.holding_cut {
        "Cortando…"
    } else if s.stage != cometa_core::session::Stage::Live {
        "Sin confirmar"
    } else if s.crsf_gas.awaiting_disarm || (s.dry && s.fc_armed() == Some(true)) {
        "Desarmando…"
    } else if s.dry && s.fc_armed() == Some(false) {
        "Desarmado"
    } else if !s.dry && s.crsf_gas.confirmed && s.fc_armed() == Some(true) {
        "ARMADO"
    } else {
        "Sin confirmar"
    }
}

fn readout(p: &Painter, plate: Rect, text: String, font: FontId, color: Color32) {
    let g = p.layout(text, font, color, plate.width() - 10.);
    p.rect_filled(plate, RADIUS, HUD_PANEL);
    p.galley(plate.center() - g.size() * 0.5, g, color);
}

/// Dibuja todo el HUD dentro de `rect` (el rectángulo del vídeo, sin barras).
/// Instrumentos sobre imagen completa. Los canales ausentes no se sustituyen
/// por ceros. En CRSF la altura y la actitud del OSD pueden ser de relleno.
pub fn essential(
    p: &Painter,
    r: Rect,
    info: &HudInfo,
    layout: &crate::layout::Layout,
    demo: bool,
    external: bool,
) -> f32 {
    use crate::layout::*;
    let visible = |i| info.hud_on && layout.enabled(i);
    let at_point = |i, w: f32, h: f32| {
        r.shrink2(Vec2::new(w.min(r.width() * 0.49), h.min(r.height() * 0.49)))
            .clamp(layout.at(i, r))
    };
    let Some(s) = info.snap else { return r.top() };
    let fly = info.flight_data;
    let k = (r.height() / 740.0).clamp(0.9, 1.65);
    let crsf = s.method == "crsf";
    let stale = s.link_age_s.is_some_and(|age| age > 4.0)
        || (crsf && s.stage != cometa_core::session::Stage::Live);
    let attitude = !stale
        && if crsf {
            s.osd_age_s.is_some()
        } else {
            !external
        };
    let mint = HUD_MINT;
    let pad = 16.0;
    let source = if demo {
        "DEMO"
    } else if crsf {
        "ELRS"
    } else if external {
        "HDMI"
    } else {
        "LIVE"
    };
    let state = if demo {
        "SIMULADO"
    } else if stale {
        "SIN DATOS"
    } else if external && !crsf {
        "UVC"
    } else if crsf {
        elrs_control_label(s)
    } else if s.dry {
        "SEGURO"
    } else {
        "ARMADO"
    };
    let state = crate::i18n::t(state);
    let source_label = if demo {
        crate::i18n::t("Simulador").to_owned()
    } else {
        format!("{source}  {state}")
    };
    let tone = if stale || (crsf && (s.crsf_gas.holding_cut || s.crsf_gas.awaiting_disarm)) {
        RED
    } else if demo {
        ICE
    } else {
        HUD_TXT
    };
    let [source_plate, video_plate, _] = top_plates(r);
    readout(p, source_plate, source_label, head(FONT_BODY), tone);
    if visible(VIDEO) && info.video_res.1 > 0 {
        let plate = if layout.at_default(VIDEO) {
            video_plate
        } else {
            Rect::from_center_size(at_point(VIDEO, 68., 24.), Vec2::new(136., 48.))
        };
        let res = if info.fps > 0. {
            format!("{}p  {:.0} fps", info.video_res.1, info.fps)
        } else {
            format!("{}p", info.video_res.1)
        };
        readout(p, plate, res, mono_bold(FONT_LABEL), HUD_TXT);
    }
    let rec = info.rec_secs.map(|sec| recording_plate(p, r, sec));
    let right = r.right() - pad;
    let mut bottom = rec.map_or(r.top() + pad, |plate| plate.bottom() + SPACE_2);
    if let Some(b) = s
        .batt
        .filter(|b| fly && !stale && (visible(BATT) || b.soc <= 30))
    {
        let color = match cometa_core::telemetry::battery_state(Some(b.soc)) {
            "crit" => RED_HI,
            "warn" => AMB,
            _ => mint,
        };
        let edge = rec.map_or(right, |v| v.left() - 8.);
        let width = if edge - r.center().x < 345. {
            102.
        } else {
            136.
        };
        let center = if layout.at_default(BATT) && layout.style != Style::Cinema {
            Pos2::new(edge - width * 0.5, r.top() + 40.)
        } else {
            at_point(BATT, width * 0.5, 24.)
        };
        let mut plate = Rect::from_center_size(center, Vec2::new(width, 48.));
        if let Some(v) = rec.filter(|v| v.intersects(plate)) {
            plate = chip_below(v, 8., plate.size());
        }
        let label = if crsf && b.voltage_mv > 0 {
            format!("{:.1}V {}%", b.voltage_mv as f64 / 1000., b.soc)
        } else if width < 120. {
            format!("{}%", b.soc)
        } else {
            format!("{:.2} V  {}%", b.voltage_mv as f64 / 1000., b.soc)
        };
        readout(p, plate, label, mono_bold(FONT_BODY), color);
        if plate.right() > right - 130. && plate.top() < r.top() + 100. {
            bottom = plate.bottom() + 8.;
        }
    }
    if let Some(model) = info.fauna_model.filter(|_| visible(VIDEO)) {
        if let Some(v) = rec {
            bottom = bottom.max(v.bottom() + 8.);
        }
        readout(
            p,
            Rect::from_min_size(Pos2::new(right - 142., bottom), Vec2::new(142., 36.)),
            format!("{} · {model}", crate::i18n::t("VISIÓN")),
            mono(FONT_CAPTION),
            ICE,
        );
        bottom += 36. + SPACE_2;
    }
    if let Some(h) = s
        .heading_deg
        .filter(|h| visible(HEADING) && !stale && h.is_finite())
    {
        let c = at_point(HEADING, 76. * k, 40. * k);
        if layout.style == Style::Instrument {
            draw_heading(
                p,
                r.translate(c - Pos2::new(r.center().x, r.top() + 40.)),
                h.rem_euclid(360.),
                k,
            );
        } else {
            shadow_text(
                p,
                c,
                Align2::CENTER_CENTER,
                &format!("{:03.0}°   {}", h.rem_euclid(360.), crate::i18n::compass(h)),
                mono_bold(FONT_TITLE * k),
                mint,
            );
        }
    }
    let gauge = |value: f64, unit: &str, i: usize| {
        if !visible(i) || !value.is_finite() {
            return;
        }
        let c = at_point(i, 57. * k, 24. * k);
        if layout.style == Style::Instrument {
            let original = Pos2::new(
                if i == ALT {
                    r.right() - 67. * k
                } else {
                    r.left() + 67. * k
                },
                r.center().y,
            );
            tape(p, r.translate(c - original), value, unit, i == ALT, k);
        } else {
            shadow_text(
                p,
                c,
                Align2::CENTER_CENTER,
                &format!("{value:.1} {unit}"),
                mono_bold(FONT_SUB * k),
                HUD_TXT,
            );
        }
    };
    if let Some(o) = s.osd.as_ref().filter(|_| attitude) {
        if visible(HORIZON) {
            draw_horizon(
                p,
                r.translate(layout.at(HORIZON, r) - r.center()),
                o.pitch,
                o.roll,
                k,
            );
        }
        if !crsf && fly {
            gauge(o.height_m, "m", ALT);
        }
    }
    if let Some(speed) = s.speed_ms.filter(|_| fly && !stale) {
        gauge(speed * 3.6, "km/h", SPEED);
    }
    // Ni HOME ni GPS sobre un clip sin telemetría: no son datos de esta imagen.
    let footer = if !fly {
        Vec::new()
    } else {
        let mut footer = Vec::new();
        if let Some(t) = s.flight_time_s {
            footer.push(cometa_core::telemetry::fmt_clock(Some(t)));
        }
        if let Some(m) = s.dist_home_m {
            footer.push(format!("HOME  {m:.0} m"));
        }
        if let Some(v) = s.vspeed_ms {
            footer.push(format!("V/S  {v:+.1} m/s"));
        }
        if let Some(o) = &s.osd {
            footer.push(format!("GPS  {}", o.sats));
            if o.height_ref != cometa_core::flight::AltitudeReference::Unknown {
                footer.push(format!("ALT  {}", crate::i18n::t(o.height_ref.label_es())));
            }
        }
        footer
    };
    if visible(INFO) && !stale && !crsf && !external && !footer.is_empty() {
        // Measure the real glyphs, including translated altitude references.
        let available = (r.width() - 168.).max(200.);
        let mut font_size = (FONT_SUB * k + 1.).clamp(14., 18.);
        let mut gap = 30.;
        let (items, width) = loop {
            let items: Vec<_> = footer
                .iter()
                .map(|t| p.layout_no_wrap(t.clone(), mono_bold(font_size), HUD_TXT))
                .collect();
            let width = items.iter().map(|g| g.size().x).sum::<f32>() + gap * items.len() as f32;
            if width <= available || font_size <= 12. {
                break (items, width);
            }
            gap -= 4.;
            font_size -= 1.;
        };
        let size = Vec2::new(width, 46.);
        let mut c = at_point(INFO, size.x * 0.5, size.y * 0.5 + 10.);
        c.y = c.y.min(r.bottom() - 100.);
        if layout.at_default(INFO) {
            c.x =
                c.x.min(r.right() - 144. - width * 0.5)
                    .max(r.left() + 12. + width * 0.5);
        }
        let strip = Rect::from_center_size(c, size);
        boxed(p, strip, HUD_PANEL, HUD_LINE);
        let mut x = strip.left();
        for (index, item) in items.into_iter().enumerate() {
            if index > 0 {
                p.vline(x, c.y - 10. ..=c.y + 10., Stroke::new(1., HUD_LINE));
            }
            let size = item.size();
            p.galley(Pos2::new(x + gap * 0.5, c.y - size.y * 0.5), item, HUD_TXT);
            x += size.x + gap;
        }
    }
    bottom
}

/// Las marcas grandes avanzan con el valor, la lectura permanece fija.
fn tape(p: &Painter, r: Rect, value: f64, unit: &str, right: bool, k: f32) {
    if !value.is_finite() {
        return;
    }
    let side = if right { -1.0 } else { 1.0 };
    let x = if right { r.right() } else { r.left() } + side * 115.0 * k;
    let cy = r.center().y;
    let step = if value.abs() > 65.0 { 5.0 } else { 1.0 };
    let scaled = value / step;
    for offset in -10..=10 {
        let tick = scaled.floor() + f64::from(offset);
        if tick < 0.0 && !right {
            continue;
        }
        let dy = (scaled - tick) as f32 * 12.0 * k;
        if dy.abs() > r.height() * TAPE_REACH || dy.abs() < 22.0 * k {
            continue;
        }
        let major = tick.rem_euclid(5.0) == 0.0;
        let pos = Pos2::new(x, cy + dy);
        line(
            p,
            &[
                pos,
                pos - Vec2::new(side * k * if major { 19.0 } else { 8.0 }, 0.0),
            ],
            HUD_TXT,
            1.3,
        );
        if major {
            shadow_text(
                p,
                pos - Vec2::new(side * 25.0 * k, 0.0),
                if right {
                    Align2::LEFT_CENTER
                } else {
                    Align2::RIGHT_CENTER
                },
                &format!("{:.0}", tick * step),
                mono(FONT_CAPTION * k),
                HUD_TXT,
            );
        }
    }
    let c = Pos2::new(x - side * 48.0 * k, cy);
    let rect = Rect::from_center_size(c, Vec2::new(96.0, 42.0) * k);
    boxed(p, rect, HUD_PANEL, HUD_MINT);
    shadow_text(
        p,
        c - Vec2::new(0.0, 6.0 * k),
        Align2::CENTER_CENTER,
        &format!("{value:.1}"),
        mono_bold(FONT_TITLE * k),
        HUD_MINT,
    );
    shadow_text(
        p,
        c + Vec2::new(0.0, 10.0 * k),
        Align2::CENTER_CENTER,
        unit,
        mono(FONT_LABEL * k),
        HUD_TXT,
    );
}

pub fn draw(painter: &Painter, rect: Rect, info: &HudInfo) {
    let k = info.k;
    let m = 8.0 * k;

    if info.video_live {
        let h = info.video_res.1;
        let health = info.snap.and_then(|s| s.link_health.as_ref());
        let (health_txt, tone) = crate::format::link_health_line(health, info.fps);
        let has_txt = !health_txt.is_empty() && health_txt != "—";
        let health_label = match (h > 0, has_txt) {
            (true, true) => format!("{h}p · {health_txt}"),
            (true, false) => format!("{h}p"),
            (false, true) => health_txt,
            (false, false) => String::new(),
        };
        let (h_fill, h_line, h_fg) = if crate::format::video_unstable(health) {
            if tone == Tone::Danger {
                Tone::Danger.colors()
            } else {
                Tone::Warn.colors()
            }
        } else {
            (HUD_PANEL, HUD_LINE, HUD_TXT)
        };
        let origin = rect.min + Vec2::splat(16.);
        let health_rect = (!health_label.is_empty()).then(|| {
            let width = if has_txt {
                ((rect.width() - 340.) / 2. - 26.).clamp(136., 228.)
            } else {
                136.
            };
            let r = Rect::from_min_size(origin, Vec2::new(width, 48.));
            painter.rect_filled(r, 8., h_fill);
            if has_txt {
                boxed(painter, r, h_fill, h_line);
                let label = crate::i18n::text(health_label);
                let g = painter.layout(label, mono(FONT_LABEL), h_fg, width - 12.);
                painter.galley(r.center() - g.size() * 0.5, g, h_fg);
            } else {
                crate::widgets::icon(painter, "video", r.center() - Vec2::new(29., 0.), 19., h_fg);
                painter.text(
                    r.center() + Vec2::new(11., 0.),
                    Align2::CENTER_CENTER,
                    health_label,
                    mono_bold(FONT_FIELD),
                    h_fg,
                );
            }
            r
        });

        if let Some(osd) = info.snap.and_then(|s| s.osd.as_ref()) {
            let label = mode_label(&osd.flyc_state_name(), 14);
            // Solo avisa lo que no es vuelo normal: el modo habitual ya está en la barra superior.
            if matches!(
                label.as_str(),
                "ATERRIZANDO" | "ATERR. FORZADO" | "VOLVIENDO" | "DESPEGANDO"
            ) {
                let (fill, outline, fg) = Tone::Warn.colors();
                let galley = painter.layout_no_wrap(
                    crate::i18n::t(&label).to_owned(),
                    head(FONT_LABEL * k),
                    fg,
                );
                let size = galley.size() + Vec2::new(16.0 * k, 10.0 * k);
                let r = match health_rect {
                    Some(h) => chip_below(h, 4.0 * k, size),
                    None => Rect::from_min_size(origin, size),
                };
                painter.rect(
                    r,
                    CornerRadius::same(RADIUS),
                    fill,
                    Stroke::new(1.0, outline),
                    StrokeKind::Inside,
                );
                painter.galley(r.min + Vec2::new(8.0 * k, 5.0 * k), galley, fg);
            }
        }
        // F1.4: el sangrado crónico se confunde con «vídeo OK». El aviso va en
        // una BANDA (no un velo a pantalla completa: teñía todo de rojo y el
        // propio texto quedaba cruzado por el horizonte y los sticks).
        // `queue_drops` es acumulado de sesión: solo cuenta si el vídeo sigue
        // parado, o 9 cuadros tirados una vez dejarían el aviso para siempre.
        let stalled = info
            .snap
            .and_then(|s| s.link_health.as_ref())
            .map(|h| h.video_stall_s.map(|s| s > 1.5).unwrap_or(false))
            .unwrap_or(false);
        if stalled {
            let band = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.top() + 150.0 * k),
                Vec2::new((rect.width() - 32.0 * k).max(120.0), 48.0 * k),
            );
            let (fill, outline, fg) = Tone::Danger.colors();
            boxed(painter, band, fill, outline);
            painter.text(
                band.center(),
                Align2::CENTER_CENTER,
                crate::i18n::t("Vídeo detenido · pulsa K para recuperarlo"),
                FontId::proportional(FONT_SUB * k),
                fg,
            );
        }
    }
    let rec_rect = info
        .rec_secs
        .map(|secs| recording_plate(painter, rect, secs));

    // Badge VISIÓN: bajo REC si existe, nunca solapado con él.
    if let Some(model) = info.fauna_model {
        let label = format!("{} · {model}", crate::i18n::t("VISIÓN"));
        let font = mono(FONT_LABEL * k);
        let galley = painter.layout_no_wrap(label.clone(), font.clone(), ICE);
        let size = galley.size() + Vec2::new(16.0 * k, 12.0 * k);
        let r = if let Some(rec) = rec_rect {
            let below = chip_below(rec, 4.0 * k, size);
            Rect::from_min_size(Pos2::new(rec.right() - size.x, below.top()), size)
        } else {
            Rect::from_min_size(
                Pos2::new(
                    rect.right() - m - 10.0 * k - size.x,
                    rect.top() + m + 8.0 * k,
                ),
                size,
            )
        };
        boxed(painter, r, HUD_PANEL, HUD_LINE);
        painter.galley(r.min + Vec2::new(8.0 * k, 6.0 * k), galley, ICE);
    }

    let Some(snap) = info.snap else {
        return;
    };
    let attitude_ok = if snap.method == "crsf" {
        snap.osd_age_s.is_some() && snap.stage == cometa_core::session::Stage::Live
    } else {
        snap.link_age_s.is_none_or(|age| age <= 4.0)
    };
    if info.hud_on && info.video_live && attitude_ok && info.flight_data {
        if let Some(heading) = snap.heading_deg {
            draw_heading(painter, rect, heading, k);
        }
        if let Some(osd) = &snap.osd {
            draw_horizon(painter, rect, osd.pitch, osd.roll, k);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticePosition {
    Panel,
    Flight,
    Secondary,
}

// Keep the compass, broadcast button and weather stack out of the notice lane.
// A second notice must also clear the credit, telemetry strip and fixed controls.
fn notice_lane(rect: Rect, position: NoticePosition) -> Rect {
    if position == NoticePosition::Panel {
        return rect;
    }
    let mut lane = rect;
    if position == NoticePosition::Secondary {
        lane.max.y -= (rect.height() * 0.33).clamp(128., 185.);
        lane = lane.shrink2(Vec2::new(110_f32.min(rect.width() * 0.2), 0.));
    } else {
        lane.min.y += 72.;
        if rect.width() >= 610. {
            lane.min.x += 160.;
            lane.max.x -= 240.;
        } else {
            lane.min.y += 88.;
        }
    }
    lane
}

fn notice_plate(p: &Painter, r: Rect, text: std::sync::Arc<egui::Galley>, tone: Tone) {
    let (fill, edge, fg) = tone.colors();
    boxed(p, r, fill, edge);
    let is_alert = matches!(tone, Tone::Danger | Tone::Warn);
    let extra = if is_alert { 28. } else { 0. };
    let origin = r.center() - (text.size() + Vec2::new(extra, 0.)) * 0.5;
    if is_alert {
        p.vline(
            r.left() + 2.,
            r.top() + 6. ..=r.bottom() - 6.,
            Stroke::new(3., fg),
        );
        crate::widgets::icon(p, "alert", Pos2::new(origin.x + 10., r.center().y), 19., fg);
    }
    p.galley(origin + Vec2::new(extra, 0.), text, fg);
}

pub fn draw_warning(
    painter: &Painter,
    rect: Rect,
    msg: &str,
    tone: Tone,
    lost: bool,
    pinned: bool,
) -> Rect {
    let lane = if pinned {
        rect
    } else if lost {
        // Preserve the last known coordinates even on a compact display.
        // On link loss this takes priority over weather, below the stream button.
        Rect::from_min_max(rect.min + Vec2::new(0., 120.), rect.max)
    } else {
        notice_lane(rect, NoticePosition::Flight)
    };
    let k = hud_k(rect).clamp(1., 1.4);
    let font = head(if lost { FONT_TITLE } else { FONT_BODY } * k);
    let mut job = egui::text::LayoutJob::simple(
        crate::i18n::text(msg),
        font,
        tone.fg(),
        (lane.width() - 72.).max(60.),
    );
    job.wrap.max_rows = if lost && !pinned { 6 } else { 3 };
    let galley = painter.layout_job(job);
    let width = if lost {
        lane.width() - 12.
    } else {
        galley.size().x + 60.
    };
    let size = Vec2::new(width, (galley.size().y + 18.).max(44. * k));
    let band = Rect::from_center_size(
        lane.center_top() + Vec2::new(0., SPACE_2 + size.y * 0.5),
        size,
    );
    notice_plate(painter, band, galley, tone);
    band
}

pub fn draw_toast(
    painter: &Painter,
    rect: Rect,
    text: &str,
    tone: Tone,
    position: NoticePosition,
) -> Rect {
    let lane = notice_lane(rect, position);
    let k = hud_k(rect).clamp(1., 1.35);
    let layout = |text: &str| {
        let mut job = egui::text::LayoutJob::simple(
            crate::i18n::text(text),
            head(FONT_BODY * k),
            tone.fg(),
            (lane.width() - 72.).max(60.),
        );
        job.wrap.max_rows = 3;
        painter.layout_job(job)
    };
    let mut galley = layout(text);
    let mut shown = text;
    while galley.elided {
        let Some((head, _)) = shown.rsplit_once(" · ") else {
            break;
        };
        shown = head;
        galley = layout(&format!("{shown} · Detalle en Registro"));
    }
    let padding = if matches!(tone, Tone::Warn | Tone::Danger) {
        60.
    } else {
        32.
    };
    let size = Vec2::new(
        galley.size().x + padding,
        (galley.size().y + 18.).max(42. * k),
    );
    let margin = size.y * 0.5 + SPACE_2;
    let y = if position == NoticePosition::Flight {
        lane.top() + margin
    } else {
        lane.bottom() - margin
    };
    let band = Rect::from_center_size(Pos2::new(lane.center().x, y), size);
    notice_plate(painter, band, galley, tone);
    band
}

fn draw_heading(painter: &Painter, rect: Rect, heading: f64, _k: f32) {
    if !heading.is_finite() {
        return;
    }
    let width = if rect.width() < 870. {
        crate::grafito::layout::HUD_COMPASS_COMPACT_WIDTH
    } else {
        crate::grafito::layout::HUD_COMPASS_WIDTH
    };
    let width = width.min((rect.width() - 330.).max(146.));
    let c = Pos2::new(rect.center().x, rect.top() + 40.);
    let plate = Rect::from_center_size(c, Vec2::new(width, 48.));
    let p = painter.with_clip_rect(plate.intersect(painter.clip_rect()));
    p.rect_filled(plate, 8., HUD_PANEL);
    let hdg = heading.rem_euclid(360.);
    let spacing = if width < 340. { 6.0 } else { 7.1 };
    let base = (hdg / 2.).floor() as i32;
    for step in (base - 17)..=(base + 17) {
        let degree = step * 2;
        let x = c.x + (degree as f32 - hdg as f32) * spacing;
        let delta = (x - c.x).abs();
        if delta > width * 0.5 - 9. || delta < 9. {
            continue;
        }
        let major = degree % 10 == 0;
        p.vline(
            x,
            c.y + if major { 5. } else { 10. }..=c.y + 17.,
            Stroke::new(1.2, DIM),
        );
        if major && delta > 44. && delta < width * 0.5 - 18. {
            p.text(
                Pos2::new(x, c.y - 9.),
                Align2::CENTER_CENTER,
                degree.rem_euclid(360).to_string(),
                mono(FONT_BADGE),
                MUT,
            );
        }
    }
    p.text(
        c - Vec2::new(0., 6.),
        Align2::CENTER_CENTER,
        format!("{:03}°", hdg.round() as i32 % 360),
        mono_bold(FONT_HEADING),
        HUD_TXT,
    );
    p.add(egui::Shape::convex_polygon(
        vec![
            c + Vec2::new(-6., 10.),
            c + Vec2::new(6., 10.),
            c + Vec2::new(0., 17.),
        ],
        ICE,
        Stroke::NONE,
    ));
}

fn draw_horizon(painter: &Painter, rect: Rect, pitch: f64, roll: f64, k: f32) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    let rad = (-roll as f32).to_radians();
    let (cos, sin) = (rad.cos(), rad.sin());
    let ppd = (rect.height() / 60.0).min(8.);
    // Por debajo de la cinta de rumbo y su caja (que acaba en ~top + 73 k): si no, los
    // peldaños de ±20° la cruzan cuando el vídeo es apaisado y el rect, bajo.
    let below_heading = (rect.top() + 76.0 * k).min(rect.bottom());
    let painter = &painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(rect.left(), below_heading),
        rect.max,
    ));

    let seg = |offset: f64, x_in: f32, x_out: f32, width: f32, label: &str| {
        let dy = offset as f32 * ppd;
        if dy.abs() > rect.height() * 0.42 {
            return;
        }
        for sgn in [-1.0f32, 1.0] {
            let mut pts = Vec::new();
            for along in [x_in, x_out] {
                let a = sgn * along;
                pts.push(Pos2::new(cx + a * cos + dy * sin, cy + a * sin - dy * cos));
            }
            line(painter, &pts, HUD_TXT, width);
        }
        if !label.is_empty() {
            let a = x_out + 16.0 * k;
            shadow_text(
                painter,
                Pos2::new(cx + a * cos + dy * sin, cy + a * sin - dy * cos),
                Align2::CENTER_CENTER,
                label,
                mono(FONT_LABEL * k),
                HUD_TXT,
            );
        }
    };
    let length = (rect.width() * 0.235).min(164.0);
    seg(-pitch, 60.0 * k, length, 2.0, "");
    for step in [-10.0, 10.0] {
        // Un peldaño sobre la retícula del dron se lee como ruido: se omite.
        if ((step - pitch) as f32 * ppd).abs() < 16.0 * k {
            continue;
        }
        seg(step - pitch, 34.0 * k, 70.0 * k, 2.0, "");
    }
    // Retícula fija del dron.
    let (a, b, d) = (48.0 * k, 20.0 * k, 10.0 * k);
    let wings = [
        Pos2::new(cx - a, cy),
        Pos2::new(cx - b, cy),
        Pos2::new(cx - d, cy + d),
        Pos2::new(cx, cy),
        Pos2::new(cx + d, cy + d),
        Pos2::new(cx + b, cy),
        Pos2::new(cx + a, cy),
    ];
    line(painter, &wings, HUD_TXT, 2.0);
}

fn fmt_secs(seconds: f64) -> String {
    cometa_core::telemetry::fmt_clock(Some(seconds))
}

/// Alfa del punto REC: latido de ~0,8 Hz (400 ms encendido, 400 ms apagado).
fn rec_dot_alpha(secs: f64) -> u8 {
    if (secs * 2.5).floor() as i64 % 2 == 0 {
        255
    } else {
        60
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_notices_leave_controls_weather_and_telemetry_clear() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        for (width, height) in [
            (696., 456.),
            (960., 600.),
            (984., 640.),
            (1280., 800.),
            (1920., 1080.),
        ] {
            let frame = Rect::from_min_size(Pos2::new(10., 23.), Vec2::new(width, height));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(frame),
                    ..Default::default()
                },
                |ui| {
                    let text = "Fuera de la geocerca · Vuelve hacia casa";
                    let primary = draw_toast(
                        ui.painter(),
                        frame,
                        text,
                        Tone::Warn,
                        NoticePosition::Flight,
                    );
                    let secondary = draw_toast(
                        ui.painter(),
                        frame,
                        text,
                        Tone::Info,
                        NoticePosition::Secondary,
                    );
                    assert!(frame.contains_rect(primary) && frame.contains_rect(secondary));
                    assert!(primary.top() > frame.top() + 64.);
                    assert!(primary.right() < frame.right() - 232.);
                    assert!(!primary.intersects(stream_plate(frame)));
                    assert!(!primary.intersects(secondary));
                    assert!(secondary.bottom() < frame.bottom() - 124.);
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn wrapped_alerts_fit_at_minimum_window_size() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(706.0, 458.0));
        let input = egui::RawInput {
            screen_rect: Some(frame),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let message = "Aviso de conexión. ".repeat(80);
            let alert = draw_warning(ui.painter(), frame, &message, Tone::Danger, true, true);
            let toast = draw_toast(
                ui.painter(),
                frame,
                &message,
                Tone::Warn,
                NoticePosition::Panel,
            );
            assert!(frame.contains_rect(alert) && frame.contains_rect(toast));
            assert!(alert.bottom() + 240.0 < toast.top());
        });
        output.textures_delta.clear();
    }

    #[test]
    fn viewer_leaves_the_compass_clear_with_stream_and_rec_at_every_width() {
        for width in (960..=2880).step_by(4) {
            let view = Rect::from_min_size(Pos2::new(30., 4.), Vec2::new(width as f32, 600.));
            let compass = Rect::from_center_size(
                view.center_top() + Vec2::new(0., 40.),
                Vec2::new(crate::grafito::layout::HUD_COMPASS_WIDTH, 48.),
            );
            let rec = rec_chip_rect(view, 16., 1., Vec2::new(94., 16.));
            let plates = top_plates(view);
            assert!(stream_plate(view).height() >= TOUCH_MIN);
            for (i, p) in plates.iter().enumerate() {
                assert!(view.contains_rect(*p) && !p.intersects(compass) && !p.intersects(rec));
                assert!(plates[..i].iter().all(|other| !other.intersects(*p)));
            }
        }
    }

    #[test]
    fn rec_chip_contains_label_and_dot() {
        let video = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(800.0, 600.0));
        let k = 1.25;
        let galley = Vec2::new(86.0, 13.0);
        let chip = rec_chip_rect(video, 14.0 * k, k, galley);
        let text_right = chip.left() + 20.0 * k + galley.x;
        assert!(
            chip.right() >= text_right + 8.0 * k,
            "texto o dot fuera del chip: {chip:?}"
        );
    }

    #[test]
    fn a_clip_without_flight_data_hides_altitude_battery_and_gps() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let snap = cometa_core::demo::demo_snapshot();
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let layout = crate::layout::Layout::default();
        let texts = |flight_data: bool| -> Vec<String> {
            let info = HudInfo {
                snap: Some(&snap),
                video_live: true,
                fps: 30.0,
                video_res: (960, 540),
                rec_secs: None,
                fauna_model: None,
                hud_on: true,
                flight_data,
                k: hud_k(frame),
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(frame),
                    ..Default::default()
                },
                |ui| {
                    essential(&ui.painter_at(frame), frame, &info, &layout, true, false);
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };
        let full = texts(true);
        let clip = texts(false);
        assert!(full.iter().any(|t| t.contains("100%")), "{full:?}");
        assert!(full.iter().any(|t| t.contains("GPS")), "{full:?}");
        assert!(full.iter().any(|t| t == "m"), "{full:?}");
        assert!(
            !clip.iter().any(|t| t.contains('%')),
            "sin batería: {clip:?}"
        );
        assert!(!clip.iter().any(|t| t.contains("GPS")), "sin GPS: {clip:?}");
        assert!(
            !clip.iter().any(|t| t.contains("HOME")),
            "sin HOME: {clip:?}"
        );
        assert!(!clip.iter().any(|t| t == "m"), "sin altitud: {clip:?}");
        assert!(!clip.iter().any(|t| t == "km/h"), "sin velocidad: {clip:?}");
    }

    #[test]
    fn stacked_chips_keep_a_visible_gap() {
        let first = Rect::from_min_size(Pos2::new(20.0, 30.0), Vec2::new(90.0, 24.0));
        let second = chip_below(first, 4.0, Vec2::new(50.0, 20.0));
        assert_eq!(second.left(), first.left());
        assert!(second.top() >= first.bottom() + 4.0);
    }

    #[test]
    fn rec_dot_blinks_on_and_off() {
        assert_eq!(rec_dot_alpha(0.0), 255);
        assert_eq!(rec_dot_alpha(0.2), 255); // primer ciclo encendido
        assert_eq!(rec_dot_alpha(0.5), 60); // segundo ciclo apagado
        assert_eq!(rec_dot_alpha(0.9), 255); // tercer ciclo encendido
        assert_eq!(rec_dot_alpha(1.2), 60); // cuarto ciclo apagado
                                            // Nunca desaparece del todo ni satura el fondo.
        for t in 0..200 {
            let a = rec_dot_alpha(t as f64 / 10.0);
            assert!(a == 255 || a == 60, "alfa imprevisto {a} en t={t}");
        }
    }
}
