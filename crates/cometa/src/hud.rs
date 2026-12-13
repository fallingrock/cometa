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
    let pos = Pos2::new(video.left() + 10.0, video.bottom().min(floor) - 8.0);
    shadow_text(
        painter,
        pos,
        Align2::LEFT_BOTTOM,
        text,
        medium(FONT_SMALL),
        HUD_MUT,
    );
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
    let dot_r = 3.5 * k;
    let gap = 5.0 * k;
    let size = Vec2::new(16.0 * k + 2.0 * dot_r + gap + galley.x, galley.y + 12.0 * k);
    Rect::from_min_size(
        Pos2::new(
            video.right() - margin - 10.0 * k - size.x,
            video.top() + margin + 8.0 * k,
        ),
        size,
    )
}

fn chip_below(previous: Rect, gap: f32, size: Vec2) -> Rect {
    Rect::from_min_size(Pos2::new(previous.left(), previous.bottom() + gap), size)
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
) {
    use crate::layout::*;
    let visible = |i| info.hud_on && layout.enabled(i);
    let at_point = |i, w: f32, h: f32| {
        r.shrink2(Vec2::new(w.min(r.width() * 0.49), h.min(r.height() * 0.49)))
            .clamp(layout.at(i, r))
    };
    let Some(s) = info.snap else { return };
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
    let pad = 24.0 * k;
    let at = r.min + Vec2::new(pad, pad);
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
    } else if s.dry {
        "SEGURO"
    } else if crsf {
        "SIN SEGURO"
    } else {
        "ARMADO"
    };
    let state = crate::i18n::t(state);
    shadow_text(
        p,
        at,
        Align2::LEFT_TOP,
        &format!("{source}   {state}"),
        mono_bold(FONT_SUB * k),
        if demo || stale { AMB } else { mint },
    );
    if visible(VIDEO) {
        shadow_text(
            p,
            at_point(VIDEO, 64. * k, 12. * k),
            Align2::CENTER_CENTER,
            &format!("{}p  ·  {:.0} fps", info.video_res.1, info.fps),
            mono(FONT_CAPTION * k),
            HUD_TXT,
        );
    }
    if let Some(b) = s
        .batt
        .filter(|b| fly && !stale && (visible(BATT) || b.soc <= 30))
    {
        shadow_text(
            p,
            at_point(BATT, 74. * k, 13. * k),
            Align2::CENTER_CENTER,
            &format!("{:.2} V   {}%", b.voltage_mv as f64 / 1000.0, b.soc),
            mono_bold(FONT_SUB * k),
            match cometa_core::telemetry::battery_state(Some(b.soc)) {
                "crit" => RED_HI,
                "warn" => AMB,
                _ => mint,
            },
        );
    }
    let right = Pos2::new(r.right() - pad, at.y + 24.0 * k);
    if let Some(sec) = info.rec_secs {
        shadow_text(
            p,
            right,
            Align2::RIGHT_TOP,
            &format!("● REC  {}", fmt_secs(sec)),
            mono_bold(FONT_CAPTION * k),
            RED_HI,
        );
    }
    if let Some(model) = info.fauna_model.filter(|_| visible(VIDEO)) {
        shadow_text(
            p,
            right + Vec2::new(0.0, 22.0 * k),
            Align2::RIGHT_TOP,
            &format!("{} · {model}", crate::i18n::t("VISIÓN")),
            mono(FONT_CAPTION * k),
            HUD_TXT,
        );
    }
    if let Some(h) = s
        .heading_deg
        .filter(|h| visible(HEADING) && !stale && h.is_finite())
    {
        let c = at_point(HEADING, 76. * k, 40. * k);
        if layout.style == Style::Instrument {
            draw_heading(
                p,
                r.translate(c - Pos2::new(r.center().x, r.top() + 40. * k)),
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
        }
        footer
    };
    if visible(INFO) && !stale && !crsf && !external && !footer.is_empty() {
        shadow_text(
            p,
            at_point(INFO, 215. * k, 12. * k),
            Align2::CENTER_CENTER,
            &footer.join("   ·   "),
            mono_bold(FONT_SUB * k),
            HUD_TXT,
        );
    }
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
        let origin = Pos2::new(rect.left() + m + 10.0 * k, rect.top() + m + 8.0 * k);
        let health_rect = (!health_label.is_empty()).then(|| {
            // El cuarto central izquierdo ya contiene la escala del rumbo.
            let width = (rect.width() * 0.25 - 38.0 * k).max(100.0);
            let galley = painter.layout(
                crate::i18n::text(health_label),
                mono(FONT_LABEL * k),
                h_fg,
                width,
            );
            let r = Rect::from_min_size(origin, galley.size() + Vec2::new(16.0 * k, 12.0 * k));
            boxed(painter, r, h_fill, h_line);
            painter.galley(r.min + Vec2::new(8.0 * k, 6.0 * k), galley, h_fg);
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
    let mut rec_rect = None;
    if let Some(secs) = info.rec_secs {
        let label = format!("REC {}", fmt_secs(secs));
        let font = mono_bold(FONT_LABEL * k);
        let galley = painter.layout_no_wrap(label.clone(), font.clone(), RED_HI);
        let dot_r = 3.5 * k;
        let gap = 5.0 * k;
        let r = rec_chip_rect(rect, m, k, galley.size());
        rec_rect = Some(r);
        boxed(painter, r, RED_BG, RED_LINE);
        let alpha = rec_dot_alpha(secs);
        painter.circle_filled(
            Pos2::new(r.min.x + 8.0 * k + dot_r, r.center().y),
            dot_r,
            Color32::from_rgba_unmultiplied(RED_HI.r(), RED_HI.g(), RED_HI.b(), alpha),
        );
        painter.galley(
            r.min + Vec2::new(8.0 * k + 2.0 * dot_r + gap, 6.0 * k),
            galley,
            RED_HI,
        );
    }

    // Badge VISIÓN: bajo REC si existe, nunca solapado con él.
    if let Some(model) = info.fauna_model {
        let label = format!("{} · {model}", crate::i18n::t("VISIÓN"));
        let font = mono(FONT_LABEL * k);
        let galley = painter.layout_no_wrap(label.clone(), font.clone(), AMB);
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
        painter.galley(r.min + Vec2::new(8.0 * k, 6.0 * k), galley, AMB);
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

/// Los mensajes persistentes se colocan bajo la brújula. Con menú o sin
/// imagen, su rectángulo se reserva arriba del todo, fuera de los controles.
pub fn draw_warning(
    painter: &Painter,
    rect: Rect,
    msg: &str,
    tone: Tone,
    lost: bool,
    pinned: bool,
) -> Rect {
    let k = hud_k(rect);
    let (fill, outline, fg) = tone.colors();
    let font = head(if lost { FONT_TITLE } else { FONT_BODY } * k);
    let mut job = egui::text::LayoutJob::simple(
        crate::i18n::text(msg),
        font,
        fg,
        (rect.width() - 72.0 * k).max(64.0),
    );
    // Un rechazo también aparece íntegro en el raíl desplazable. La banda
    // deja sitio a la confirmación aunque el dispositivo envíe un texto largo.
    job.wrap.max_rows = 3;
    let galley = painter.layout_job(job);
    let width = if lost {
        rect.width() - 32.0 * k
    } else {
        galley.size().x + 32.0 * k
    };
    let height = (galley.size().y + 16.0 * k).max(if lost { 46.0 } else { 36.0 } * k);
    let y = if pinned {
        rect.top() + SPACE_2 + height * 0.5
    } else {
        rect.top() + 103.0 * k
    };
    let band = Rect::from_center_size(Pos2::new(rect.center().x, y), Vec2::new(width, height));
    boxed(painter, band, fill, if lost { fg } else { outline });
    painter.galley(band.center() - galley.size() * 0.5, galley, fg);
    band
}

/// El área devuelta es la misma que se pinta, también si el texto ocupa varias líneas.
pub fn draw_toast(painter: &Painter, rect: Rect, text: &str, tone: Tone) -> Rect {
    let k = hud_k(rect);
    let (fill, outline, fg) = tone.colors();
    let layout = |text: &str| {
        let mut job = egui::text::LayoutJob::simple(
            crate::i18n::text(text),
            proportional(FONT_BODY * k),
            fg,
            (rect.width() - 80.0 * k).max(120.0),
        );
        job.wrap.max_rows = 3;
        painter.layout_job(job)
    };
    let mut galley = layout(text);
    // A technical tail (paths, ONNX errors) is already in the log: keep the sentence.
    let mut shown = text;
    while galley.elided {
        let Some((head, _)) = shown.rsplit_once(" · ") else {
            break;
        };
        shown = head;
        galley = layout(&format!("{shown} · Detalle en Registro"));
    }
    let size = galley.size() + Vec2::new(28.0 * k, 16.0 * k);
    let center = Pos2::new(rect.center().x, rect.bottom() - size.y * 0.5 - SPACE_2);
    let r = Rect::from_center_size(center, size);
    boxed(painter, r, fill, outline);
    painter.galley(center - galley.size() * 0.5, galley, fg);
    r
}

fn draw_heading(painter: &Painter, rect: Rect, heading: f64, k: f32) {
    let cx = rect.center().x;
    let cy = rect.top() + 30.0 * k;
    let half = (230.0 * k).min(rect.width() / 4.0);
    let ppd = half / 60.0;
    let base = heading.floor() as i64;
    for deg in (base - 60)..=(base + 60) {
        if deg % 5 != 0 {
            continue;
        }
        let dx = (deg as f64 - heading) * ppd as f64;
        if dx.abs() > (half - 8.0 * k) as f64 {
            continue;
        }
        let x = cx + dx as f32;
        let major = deg % 15 == 0;
        line(
            painter,
            &[
                Pos2::new(x, cy + 15.0 * k),
                Pos2::new(x, cy + if major { 5.0 } else { 10.0 } * k),
            ],
            if major { HUD_TXT } else { HUD_MUT },
            1.0,
        );
        if deg % 30 == 0 {
            let d = deg.rem_euclid(360);
            let label = if d % 90 == 0 {
                crate::i18n::compass(d as f64).to_string()
            } else {
                format!("{d}")
            };
            let cardinal = d % 90 == 0;
            shadow_text(
                painter,
                Pos2::new(x, cy - 5.0 * k),
                Align2::CENTER_CENTER,
                &label,
                if cardinal {
                    head(FONT_SMALL * k)
                } else {
                    mono(FONT_LABEL * k)
                },
                if cardinal { HUD_TXT } else { HUD_MUT },
            );
        }
    }
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(cx - 7.0 * k, cy + 17.0 * k),
            Pos2::new(cx + 7.0 * k, cy + 17.0 * k),
            Pos2::new(cx, cy + 7.0 * k),
        ],
        HUD_TXT,
        Stroke::new(1.0, Color32::BLACK),
    ));
    // Número en mono y letras en proporcional: en mono la O se confunde con el 0.
    let num = painter.layout_no_wrap(
        format!("{heading:03.0}° "),
        mono_bold(FONT_LABEL * k),
        HUD_TXT,
    );
    let card = painter.layout_no_wrap(
        crate::i18n::compass(heading).to_string(),
        head(FONT_LABEL * k),
        HUD_TXT,
    );
    let size = Vec2::new(
        num.size().x + card.size().x,
        num.size().y.max(card.size().y),
    );
    let r = Rect::from_center_size(
        Pos2::new(cx, cy + 31.0 * k),
        size + Vec2::new(20.0 * k, 12.0 * k),
    );
    boxed(painter, r, HUD_PANEL, HUD_LINE);
    let top = r.center().y - size.y / 2.0;
    let x0 = r.center().x - size.x / 2.0;
    let card_x = x0 + num.size().x;
    painter.galley(
        Pos2::new(x0, top + (size.y - num.size().y) / 2.0),
        num,
        HUD_TXT,
    );
    painter.galley(
        Pos2::new(card_x, top + (size.y - card.size().y) / 2.0),
        card,
        HUD_TXT,
    );
}

fn draw_horizon(painter: &Painter, rect: Rect, pitch: f64, roll: f64, k: f32) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    let rad = (-roll as f32).to_radians();
    let (cos, sin) = (rad.cos(), rad.sin());
    let ppd = rect.height() / 60.0;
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
    let length = (rect.width() * 0.22).min(230.0 * k);
    seg(-pitch, 60.0 * k, length, 2.0, "");
    for step in [-20.0, -10.0, 10.0, 20.0] {
        // Un peldaño sobre la retícula del dron se lee como ruido: se omite.
        if ((step - pitch) as f32 * ppd).abs() < 16.0 * k {
            continue;
        }
        seg(
            step - pitch,
            34.0 * k,
            70.0 * k,
            2.0,
            &format!("{:.0}", step.abs()),
        );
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
            let toast = draw_toast(ui.painter(), frame, &message, Tone::Warn);
            assert!(frame.contains_rect(alert) && frame.contains_rect(toast));
            assert!(alert.bottom() + 240.0 < toast.top());
        });
        output.textures_delta.clear();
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
                |ui| essential(&ui.painter_at(frame), frame, &info, &layout, true, false),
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
