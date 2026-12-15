//! Primitivas táctiles de Cometa: botón grande, chip, tarjeta, sección, stepper,
//! interruptor y selector segmentado. Todo con la paleta de `theme`.

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2,
};

use crate::theme::*;

/// Lock que sobrevive a un hilo caído: el estado compartido es solo de UI.
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Primary,
    Danger,
    Warn,
    Alarm,
    Ghost,
    Selected,
}

/// Estado de interacción de un control. Antes `look()` comparaba el color de
/// relleno con `ACCENT`/`ACCENT_BG` para decidir el hover: cualquier retoque de la
/// paleta dejaba un estado sin efecto o con el color del tema anterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Rest,
    Hover,
    Pressed,
    Disabled,
}

/// (relleno, borde, texto, subtexto) por `Kind × State`. Es la única tabla de
/// color de los botones: no hay literales en el pintor.
/// Colores de un `Kind` en reposo, para pintar controles a mano.
pub fn kind_colors(kind: Kind) -> (Color32, Color32, Color32) {
    let (fill, line, fg, _) = look(kind, State::Rest);
    (fill, line, fg)
}

fn look(kind: Kind, state: State) -> (Color32, Color32, Color32, Color32) {
    if state == State::Disabled {
        return (G0, G2, DIM, DIM);
    }
    let pressed = state == State::Pressed;
    let hover = state == State::Hover;
    match kind {
        // Primario: marfil con texto casi negro. El acento NO se usa aquí: si
        // todo es champán, el champán deja de significar selección.
        Kind::Primary => {
            let fill = if pressed {
                PRIMARY_PRESSED
            } else if hover {
                PRIMARY_HOVER
            } else {
                TXT
            };
            (fill, fill, INK, INK_MUT)
        }
        Kind::Danger => {
            let fill = if pressed || hover {
                RED_BG_HOVER
            } else {
                RED_BG
            };
            (fill, RED_LINE, RED_HI, RED_HI)
        }
        Kind::Warn => {
            let fill = if pressed || hover {
                AMB_BG_HOVER
            } else {
                AMB_BG
            };
            (fill, AMB_LINE, AMB, AMB)
        }
        Kind::Alarm => {
            let fill = if pressed {
                RED_DEEP_PRESSED
            } else if hover {
                RED_DEEP_HOVER
            } else {
                RED_DEEP
            };
            (fill, fill, ALARM_TXT, ALARM_TXT)
        }
        Kind::Ghost => {
            let fill = if pressed {
                G4
            } else if hover {
                G3
            } else {
                G0
            };
            (fill, if pressed || hover { LINE } else { EDGE }, TXT, MUT)
        }
        Kind::Selected => {
            let fill = if pressed || hover {
                ACCENT_BG_HOVER
            } else {
                ACCENT_BG
            };
            (fill, ACCENT, ACCENT, ACCENT)
        }
        Kind::Normal => {
            let fill = if pressed || hover { G4 } else { G3 };
            (fill, if pressed || hover { LINE } else { EDGE }, TXT, MUT)
        }
    }
}

/// Botón táctil grande con título, subtítulo y barra de retención opcional.
/// `progress` en 0..1 (ATERRIZAR YA mantiene 1 s).
#[allow(clippy::too_many_arguments)]
pub fn touch(
    ui: &mut Ui,
    size: Vec2,
    text: &str,
    sub: &str,
    kind: Kind,
    font_size: f32,
    progress: f64,
    enabled: bool,
) -> Response {
    touch_icon(
        ui, size, None, text, sub, kind, font_size, progress, enabled,
    )
}

/// La misma superficie, estado y retención con un pictograma en el raíl.
#[allow(clippy::too_many_arguments)]
pub fn touch_icon(
    ui: &mut Ui,
    size: Vec2,
    symbol: Option<&str>,
    text: &str,
    sub: &str,
    kind: Kind,
    font_size: f32,
    progress: f64,
    enabled: bool,
) -> Response {
    let text_localized = crate::i18n::render(text);
    let text = text_localized.as_ref();
    let sub_localized = crate::i18n::render(sub);
    let sub = sub_localized.as_ref();
    let enabled = enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let painter = ui.painter_at(rect);
    let pressed = enabled && resp.is_pointer_button_down_on();
    let state = if !enabled {
        State::Disabled
    } else if pressed {
        State::Pressed
    } else if resp.hovered() {
        State::Hover
    } else {
        State::Rest
    };
    let (fill, line, fg, subfg) = look(kind, state);
    let radius = CornerRadius::same(RADIUS);
    painter.rect(
        rect,
        radius,
        fill,
        Stroke::new(
            if resp.has_focus() { 2.0 } else { 1.0 },
            if resp.has_focus() { ACCENT } else { line },
        ),
        StrokeKind::Inside,
    );
    if progress > 0.0 {
        let bar = match kind {
            Kind::Danger => RED_HI,
            Kind::Alarm => ALARM_TXT,
            _ => ACCENT,
        };
        let margin = 7.0;
        let p_rect = Rect::from_min_max(
            Pos2::new(rect.left() + margin, rect.bottom() - 10.0),
            Pos2::new(
                rect.left() + margin + (rect.width() - 2.0 * margin) * progress.min(1.0) as f32,
                rect.bottom() - 5.0,
            ),
        );
        painter.rect_filled(p_rect, CornerRadius::same(RADIUS_SM), bar);
    }
    // Título (admite «\n») y subtítulo, centrados y elipsados al ancho del botón.
    let title_font = head(font_size);
    let lines: Vec<&str> = text.split('\n').collect();
    let line_h = ui
        .painter()
        .layout_no_wrap("Ag".into(), title_font.clone(), fg)
        .size()
        .y;
    let sub_font = proportional(FONT_LABEL);
    let sub_h = if sub.is_empty() {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(sub.into(), sub_font.clone(), subfg)
            .size()
            .y
    };
    let icon_w = if symbol.is_some() { 23.0 } else { 0.0 };
    let text_w = rect.width() - 12.0 - icon_w;
    let total = line_h * lines.len() as f32 + sub_h;
    let mut y = rect.center().y - total * 0.5;
    let center = rect.center().x + icon_w * 0.5;
    if let Some(name) = symbol {
        icon(
            &painter,
            name,
            Pos2::new(rect.left() + 18.0, rect.center().y),
            18.0,
            fg,
        );
    }
    for line in &lines {
        painter.text(
            Pos2::new(center, y + line_h * 0.5),
            Align2::CENTER_CENTER,
            elide(ui, line, &title_font, text_w),
            title_font.clone(),
            fg,
        );
        y += line_h;
    }
    if !sub.is_empty() {
        painter.text(
            Pos2::new(center, y + sub_h * 0.5),
            Align2::CENTER_CENTER,
            elide(ui, sub, &sub_font, text_w),
            sub_font,
            subfg,
        );
    }
    resp
}

/// Chip de estado: ancho según el texto, alto fijo, tono por significado.
/// En un hueco estrecho se recorta con elipsis y tooltip: nunca una astilla
/// ilegible de menos de 48 px.
pub fn chip(ui: &mut Ui, text: &str, tone: Tone, height: f32, font: FontId) -> Response {
    let text_localized = crate::i18n::render(text);
    let text = text_localized.as_ref();
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), tone.fg());
    // CLIP-2: el mínimo de 48 px evita astillas ilegibles cuando casi no hay sitio.
    let size = Vec2::new(
        (galley.size().x + 20.0)
            .min(ui.available_width().max(48.0))
            .max(48.0),
        height,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let (fill, line, fg) = tone.colors();
    let shown = elide(ui, text, &font, (rect.width() - 16.0).max(0.0));
    paint_chip(ui, rect, &shown, fill, line, fg, &font);
    if shown == text {
        resp
    } else {
        resp.on_hover_text(text)
    }
}

pub fn paint_chip(
    ui: &Ui,
    rect: Rect,
    text: &str,
    fill: Color32,
    line: Color32,
    fg: Color32,
    font: &FontId,
) {
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(RADIUS),
        fill,
        Stroke::new(1.0, line),
        StrokeKind::Inside,
    );
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font.clone(), fg);
}

/// Una línea de navegación, con el atajo alineado a la derecha.
pub fn nav_item(
    ui: &mut Ui,
    symbol: &str,
    title: &str,
    shortcut: &str,
    selected: bool,
) -> Response {
    let title_localized = crate::i18n::render(title);
    let title = title_localized.as_ref();
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), TAB_ITEM_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, title));
    let p = ui.painter_at(rect);
    let active = resp.hovered() || resp.has_focus();
    let fg = if selected || active { TXT } else { MUT };
    let bg = if resp.is_pointer_button_down_on() || selected {
        G4
    } else if active {
        G3
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, CornerRadius::same(RADIUS), bg);
    if selected {
        let marker = Rect::from_center_size(
            rect.left_center() + Vec2::new(1.5, 0.0),
            Vec2::new(3.0, 20.0),
        );
        p.rect_filled(marker, CornerRadius::same(RADIUS_SM), GRN);
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            CornerRadius::same(RADIUS),
            Stroke::new(1.0, ACCENT),
            StrokeKind::Inside,
        );
    }
    icon(
        &p,
        symbol,
        rect.left_center() + Vec2::new(20.0, 0.0),
        18.0,
        if selected { GRN } else { fg },
    );
    // El título se elide contra el ancho del atajo: una etiqueta larga de DE/RU
    // nunca entra en zona del atajo «F5».
    let shortcut_w = p
        .layout_no_wrap(shortcut.to_string(), mono(FONT_LABEL), MUT)
        .size()
        .x;
    let title_max = (rect.width() - 37.0 - shortcut_w - 24.0).max(24.0);
    let key_rect = Rect::from_center_size(
        rect.right_center() - Vec2::new(12. + shortcut_w / 2., 0.),
        Vec2::new(shortcut_w + 10., 19.),
    );
    p.rect(
        key_rect,
        CornerRadius::same(RADIUS),
        if selected { G3 } else { G0 },
        Stroke::new(1., if selected { EDGE } else { G2 }),
        StrokeKind::Inside,
    );
    p.text(
        rect.left_center() + Vec2::new(37.0, 0.0),
        Align2::LEFT_CENTER,
        elide(ui, title, &medium(FONT_BODY), title_max),
        if selected {
            head(FONT_BODY)
        } else {
            medium(FONT_BODY)
        },
        fg,
    );
    p.text(
        key_rect.center(),
        Align2::CENTER_CENTER,
        shortcut,
        mono(FONT_LABEL),
        if selected { TXT } else { DIM },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fila de datos: sin esto, `horizontal_wrapped` arranca con la altura táctil
/// de 44 px por línea y el REGISTRO enseña 8 líneas donde caben 20. Un `touch()`
/// reserva su tamaño exacto, así que puede seguir dentro.
pub fn dense<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().item_spacing.y = SPACE_1;
        add(ui)
    })
    .inner
}

/// Lista de comprobación con marca, color y texto por fila. Estaba copiada
/// literalmente en CONEXIÓN (menu.rs) y en la tarjeta central (app.rs), con las
/// mismas constantes mágicas (18/4 px) en las dos: un sitio, una verdad.
pub fn checklist(ui: &mut Ui, items: &[(String, crate::format::CheckState)]) {
    use crate::format::CheckState;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        for (item, state) in items {
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 18.0), Sense::hover());
                let name = match state {
                    CheckState::Ok => "check",
                    CheckState::Info => "info",
                    CheckState::Warn => "alert",
                    CheckState::Pending => "dot",
                };
                icon(ui.painter(), name, icon_rect.center(), 14.0, state.color());
                ui.label(
                    egui::RichText::new(crate::i18n::text(item))
                        .font(proportional(FONT_SMALL))
                        .color(if *state == CheckState::Pending {
                            MUT
                        } else {
                            TXT
                        }),
                );
            });
        }
    });
}

/// Regla fina que continúa el título, sin añadir otra fila al bloque.
pub fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let title_localized = crate::i18n::render(title);
    let title = title_localized.as_ref();
    let title = ui.label(egui::RichText::new(title).font(head(FONT_SUB)).color(TXT));
    let x = title.rect.right() + SPACE_3;
    if x < ui.max_rect().right() {
        ui.painter().hline(
            x..=ui.max_rect().right(),
            title.rect.center().y,
            Stroke::new(1.0, G2),
        );
    }
    // Dentro de una sección, los controles van más juntos que dos secciones
    // entre sí: así se lee como grupo y no como una lista continua.
    let prev = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = SPACE_2;
    let out = add(ui);
    ui.spacing_mut().item_spacing.y = prev;
    out
}

/// Etiqueta + explicación + valor numérico con − / +.
///
/// El visor central NO es un slider: antes era una barra vacía con `Sense::hover`
/// que invitaba a arrastrar y no hacía nada. Ahora se arrastra de verdad, con
/// el mismo redondeo que los botones, y se ve la posición dentro del rango.
#[allow(clippy::too_many_arguments)]
pub fn stepper(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    value: f64,
    lo: f64,
    hi: f64,
    step: f64,
    fmt: &dyn Fn(f64) -> String,
) -> Option<f64> {
    stepper_enabled(ui, label, hint, value, lo, hi, step, fmt, true)
}

#[allow(clippy::too_many_arguments)]
pub fn stepper_enabled(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    value: f64,
    lo: f64,
    hi: f64,
    step: f64,
    fmt: &dyn Fn(f64) -> String,
    enabled: bool,
) -> Option<f64> {
    let label_localized = crate::i18n::render(label);
    let label = label_localized.as_ref();
    let hint_localized = crate::i18n::render(hint);
    let hint = hint_localized.as_ref();
    // La barra de scroll del panel reduce el ancho útil real: descontamos su
    // hueco para que el último «+» nunca quede cortado por el borde derecho.
    let usable = (ui.available_width() - ui.spacing().scroll.bar_width - SPACE_1).max(120.0);
    let control_w = (usable * 0.48).min(340.0);
    let mut changed = None;
    // Ancho: etiqueta a la izquierda y control a la derecha (como `switch`);
    // estrecho: apilado. El control va junto a la etiqueta solo si caben los
    // dos: forzar 120 px de etiqueta junto a un control ancho desbordaba la
    // tarjeta de 340 px.
    let wide = usable >= control_w + 150.0;
    let text = |ui: &mut Ui| {
        ui.label(
            egui::RichText::new(label)
                .font(medium(FONT_CAPTION))
                .color(if enabled { TXT } else { DIM }),
        );
        if !hint.is_empty() {
            ui.label(
                egui::RichText::new(hint)
                    .font(proportional(FONT_LABEL))
                    .color(if enabled { MUT } else { DIM }),
            );
        }
    };
    let mut control = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            let h = TOUCH_MIN;
            let bw = TOUCH_MIN;
            // `control_w` es el ancho TOTAL del control (−, valor, +); los dos
            // botones y sus huecos ya consumen parte, así que el valor recibe el
            // resto. Antes se restaba dos veces y los +/− se salían del marco.
            let avail = if wide {
                control_w
            } else {
                ui.available_width()
            };
            let inner_w = (avail - 2.0 * (bw + ui.spacing().item_spacing.x)).max(40.0);
            if touch(
                ui,
                Vec2::new(bw, h),
                "−",
                "",
                Kind::Normal,
                18.0,
                0.0,
                enabled,
            )
            .clicked()
                && enabled
            {
                changed = Some((value - step).clamp(lo, hi));
            }
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::new(inner_w, h),
                if enabled {
                    Sense::click_and_drag()
                } else {
                    Sense::hover()
                },
            );
            let painter = ui.painter_at(rect);
            resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled() && enabled, value, label));
            let hovered = enabled && (resp.hovered() || resp.dragged() || resp.has_focus());
            painter.rect(
                rect,
                CornerRadius::same(RADIUS),
                if hovered { G3 } else { G0 },
                Stroke::new(1.0, if hovered { LINE } else { G2 }),
                StrokeKind::Inside,
            );
            // Riel de posición: dice de un vistazo dónde está el valor en el rango.
            let frac = ((value - lo) / (hi - lo).max(f64::EPSILON)).clamp(0.0, 1.0) as f32;
            let rail = Rect::from_min_max(
                Pos2::new(rect.left() + 10.0, rect.bottom() - 7.0),
                Pos2::new(rect.right() - 10.0, rect.bottom() - 4.0),
            );
            painter.rect_filled(rail, CornerRadius::same(RADIUS_SM), G2);
            if frac > 0.0 {
                painter.rect_filled(
                    Rect::from_min_max(
                        rail.min,
                        Pos2::new(rail.left() + rail.width() * frac, rail.max.y),
                    ),
                    CornerRadius::same(RADIUS_SM),
                    if enabled { ACCENT } else { DIM },
                );
            }
            painter.text(
                Pos2::new(rect.center().x, rect.center().y - 3.0),
                Align2::CENTER_CENTER,
                fmt(value),
                mono_bold(FONT_TITLE),
                if enabled { TXT } else { DIM },
            );
            if enabled && resp.dragged() {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    let t = ((pos.x - rail.left()) / rail.width().max(1.0)).clamp(0.0, 1.0) as f64;
                    // Se redondea al mismo paso que los botones: sin esto el
                    // arrastre producía valores con decimales que nadie pidió.
                    let raw = lo + t * (hi - lo);
                    let v = snap_to_step(raw, lo, hi, step);
                    if (v - value).abs() > step / 2.0 {
                        changed = Some(v);
                    }
                }
            }
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if touch(
                ui,
                Vec2::new(bw, h),
                "+",
                "",
                Kind::Normal,
                18.0,
                0.0,
                enabled,
            )
            .clicked()
                && enabled
            {
                changed = Some((value + step).clamp(lo, hi));
            }
        });
    };
    if wide {
        ui.horizontal(|ui| {
            let tw = (ui.available_width() - control_w - ui.spacing().item_spacing.x).max(40.0);
            ui.allocate_ui_with_layout(
                Vec2::new(tw, TOUCH_MIN),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(tw);
                    text(ui);
                },
            );
            control(ui);
        });
    } else {
        text(ui);
        control(ui);
    }
    ui.add_space(6.0);
    changed
}

/// Campo de texto de una línea con la altura de control estándar.
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    text_field_ex(ui, text, hint, width, false, false)
}

/// Como [`text_field`], con tipografía mono y/o enmascarado (claves).
pub fn text_field_ex(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    width: f32,
    mono_font: bool,
    password: bool,
) -> Response {
    let hint_localized = crate::i18n::render(hint);
    let hint = hint_localized.as_ref();
    let font = if mono_font {
        mono(FONT_MONO_DATA)
    } else {
        proportional(FONT_BODY)
    };
    let line_h = ui.fonts_mut(|f| f.row_height(&font));
    let pad = ((CONTROL_H - line_h) / 2.0).max(0.0).round() as i8;
    ui.add(
        egui::TextEdit::singleline(text)
            .font(font)
            .hint_text(hint)
            .password(password)
            .desired_width(width)
            .margin(egui::Margin::symmetric(10, pad))
            .min_size(Vec2::new(0.0, CONTROL_H))
            .align(Align2::LEFT_CENTER),
    )
}

/// Valor de arrastre redondeado al paso del stepper y dentro del rango.
fn snap_to_step(raw: f64, lo: f64, hi: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return raw.clamp(lo, hi);
    }
    (((raw - lo) / step).round() * step + lo).clamp(lo, hi)
}

/// El texto y la posición del mando indican el estado incluso sin color.
/// Sólo el interruptor cambia el valor, para poder desplazar la lista por su texto.
pub fn switch(ui: &mut Ui, label: &str, hint: &str, value: bool) -> Option<bool> {
    let label_localized = crate::i18n::render(label);
    let label = label_localized.as_ref();
    let hint_localized = crate::i18n::render(hint);
    let hint = hint_localized.as_ref();
    // La fila mide: los hints largos de DE/RU envuelven a dos líneas sin sacar
    // el carril del interruptor de su columna ni cortar el texto. Con sitio de
    // sobra, el alto es el táctil estándar.
    let w = 88.0;
    let text_w = (ui.available_width() - w - ui.spacing().item_spacing.x).max(120.0);
    let line_h = ui
        .fonts_mut(|f| f.row_height(&proportional(FONT_SMALL)))
        .max(ui.fonts_mut(|f| f.row_height(&medium(FONT_BODY))));
    let rows = 1.0
        + if hint.is_empty() {
            0.0
        } else {
            (ui.painter()
                .layout_no_wrap(hint.to_string(), proportional(FONT_SMALL), MUT)
                .size()
                .x
                / text_w.max(1.0))
            .ceil()
        };
    let height = (rows * line_h + if rows > 1.0 { SPACE_1 } else { 0.0 }).max(TOUCH_MIN);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(text_w, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(text_w);
                ui.spacing_mut().item_spacing.y = SPACE_1;
                ui.label(
                    egui::RichText::new(label)
                        .font(medium(FONT_BODY))
                        .color(TXT),
                );
                if !hint.is_empty() {
                    ui.label(
                        egui::RichText::new(hint)
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                }
            },
        );
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), value, label)
        });
        let p = ui.painter_at(r);
        let rail = Rect::from_center_size(
            r.right_center() - Vec2::new(25.0, 0.0),
            Vec2::new(44.0, 24.0),
        );
        let active = resp.hovered() || resp.has_focus();
        let radius = CornerRadius::same((rail.height() * 0.5) as u8);
        p.rect(
            rail,
            radius,
            if value { ACCENT } else { G4 },
            Stroke::new(1.0, if active || value { ACCENT } else { LINE }),
            StrokeKind::Inside,
        );
        let knob = rail.center() + Vec2::new(if value { 10.0 } else { -10.0 }, 0.0);
        p.circle_filled(knob, 8.5, if value { INK } else { MUT });
        if active {
            p.rect_stroke(
                rail.expand(3.0),
                CornerRadius::same(radius.nw + 3),
                Stroke::new(1.0, MUT),
                StrokeKind::Inside,
            );
        }
        p.text(
            rail.left_center() - Vec2::new(10.0, 0.0),
            Align2::RIGHT_CENTER,
            crate::i18n::t(if value { "Sí" } else { "No" }),
            medium(FONT_SMALL),
            if value { TXT } else { MUT },
        );
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            .then_some(!value)
    })
    .inner
}

/// Selector de una opción entre varias.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, options: &[(String, T)], value: T) -> Option<T> {
    segmented_sized(ui, options, value, 104.0, TOUCH_MIN)
}

/// Igual que `segmented`, con ancho y alto: los selectores de la app tienen
/// etiquetas de longitudes muy distintas y algunos van más compactos.
pub fn segmented_sized<T: Copy + PartialEq>(
    ui: &mut Ui,
    options: &[(String, T)],
    value: T,
    item_w: f32,
    item_h: f32,
) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = item_h;
        for (label, val) in options {
            let kind = if *val == value {
                Kind::Selected
            } else {
                Kind::Normal
            };
            if touch(
                ui,
                Vec2::new(item_w, item_h),
                label,
                "",
                kind,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                picked = Some(*val);
            }
        }
    });
    ui.add_space(SPACE_2);
    picked
}

/// Icono de trazo vectorial centrado, en la rejilla de 24 del diseño C2.
pub fn icon(painter: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32) {
    let k = size / 24.0;
    let lw = (2.0 * k).max(1.2);
    let p = |x: f32, y: f32| Pos2::new(center.x + (x - 12.0) * k, center.y + (y - 12.0) * k);
    let stroke = Stroke::new(lw, color);
    match name {
        "expand" | "contract" => {
            for sx in [-1.0, 1.0] {
                for sy in [-1.0, 1.0] {
                    let (a, b) = if name == "expand" {
                        (9.0, 3.0)
                    } else {
                        (3.0, 9.0)
                    };
                    painter.add(Shape::line(
                        vec![
                            p(12.0 + sx * a, 12.0 + sy * b),
                            p(12.0 + sx * a, 12.0 + sy * a),
                            p(12.0 + sx * b, 12.0 + sy * a),
                        ],
                        stroke,
                    ));
                }
            }
        }
        "link" => {
            for y in [4.0, 9.0, 14.0] {
                let half = (19.0 - y) * 0.62;
                painter.add(Shape::line(
                    vec![
                        p(12.0 - half, y + 3.0),
                        p(12.0 - half * 0.52, y + 0.8),
                        p(12.0, y),
                        p(12.0 + half * 0.52, y + 0.8),
                        p(12.0 + half, y + 3.0),
                    ],
                    stroke,
                ));
            }
            painter.circle_filled(p(12.0, 20.0), 1.5 * k, color);
        }
        "vision" => {
            for sx in [-1.0, 1.0] {
                for sy in [-1.0, 1.0] {
                    let corner = center + Vec2::new(sx, sy) * (9.0 * k);
                    painter.add(Shape::line(
                        vec![
                            corner - Vec2::new(sx * 5.0 * k, 0.0),
                            corner,
                            corner - Vec2::new(0.0, sy * 5.0 * k),
                        ],
                        stroke,
                    ));
                }
            }
            painter.circle_stroke(center, 4.0 * k, stroke);
        }
        "log" => {
            for y in [5.0, 12.0, 19.0] {
                painter.circle_filled(p(4.0, y), 1.4 * k, color);
                painter.line_segment([p(8.0, y), p(21.0, y)], stroke);
            }
        }
        "replay" => {
            painter.add(Shape::line(
                vec![p(3.0, 3.0), p(3.0, 21.0), p(22.0, 21.0)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![p(6.0, 15.0), p(11.0, 9.0), p(15.0, 13.0), p(21.0, 5.0)],
                stroke,
            ));
        }
        "pad" => {
            painter.add(Shape::closed_line(
                vec![
                    p(1.0, 17.0),
                    p(3.0, 8.0),
                    p(6.0, 5.0),
                    p(18.0, 5.0),
                    p(21.0, 8.0),
                    p(23.0, 17.0),
                    p(21.0, 19.0),
                    p(19.0, 19.0),
                    p(16.0, 15.0),
                    p(8.0, 15.0),
                    p(5.0, 19.0),
                    p(3.0, 19.0),
                ],
                stroke,
            ));
            painter.line_segment([p(5.5, 10.0), p(10.0, 10.0)], stroke);
            painter.line_segment([p(7.75, 7.8), p(7.75, 12.2)], stroke);
            painter.circle_filled(p(15.0, 11.0), 1.1 * k, color);
            painter.circle_filled(p(18.0, 9.0), 1.1 * k, color);
        }
        "settings" => {
            for (x, y) in [(8.0, 5.0), (16.0, 12.0), (10.0, 19.0)] {
                painter.line_segment([p(2.0, y), p(x - 2.5, y)], stroke);
                painter.circle_stroke(p(x, y), 2.5 * k, stroke);
                painter.line_segment([p(x + 2.5, y), p(22.0, y)], stroke);
            }
        }
        "chat" => {
            painter.add(Shape::closed_line(
                vec![
                    p(3.0, 5.0),
                    p(5.0, 3.0),
                    p(19.0, 3.0),
                    p(21.0, 5.0),
                    p(21.0, 15.0),
                    p(19.0, 17.0),
                    p(10.0, 17.0),
                    p(4.0, 21.0),
                    p(4.0, 17.0),
                    p(3.0, 15.0),
                ],
                stroke,
            ));
            for x in [8.0, 12.0, 16.0] {
                painter.circle_filled(p(x, 10.0), 1.0 * k, color);
            }
        }
        "clock" => {
            painter.circle_stroke(center, 9.0 * k, stroke);
            painter.add(Shape::line(
                vec![p(12.0, 6.0), center, p(16.0, 14.0)],
                stroke,
            ));
        }
        "menu" => {
            for y in [5.0, 12.0, 19.0] {
                painter.line_segment([p(3.0, y), p(21.0, y)], stroke);
            }
        }
        "close" => {
            painter.line_segment([p(5.0, 5.0), p(19.0, 19.0)], stroke);
            painter.line_segment([p(5.0, 19.0), p(19.0, 5.0)], stroke);
        }
        "home" => {
            painter.add(Shape::closed_line(
                vec![
                    p(3.0, 10.0),
                    p(12.0, 2.5),
                    p(21.0, 10.0),
                    p(21.0, 21.0),
                    p(14.5, 21.0),
                    p(14.5, 14.0),
                    p(9.5, 14.0),
                    p(9.5, 21.0),
                    p(3.0, 21.0),
                ],
                stroke,
            ));
        }
        "dot" => {
            painter.circle_filled(center, 4.5 * k, color);
        }
        "stop" => {
            painter.rect_filled(
                Rect::from_min_max(p(7.0, 7.0), p(17.0, 17.0)),
                CornerRadius::ZERO,
                color,
            );
        }
        "up" => {
            painter.line_segment([p(12.0, 19.0), p(12.0, 5.0)], stroke);
            painter.line_segment([p(5.0, 12.0), p(12.0, 5.0)], stroke);
            painter.line_segment([p(12.0, 5.0), p(19.0, 12.0)], stroke);
        }
        "down" => {
            painter.line_segment([p(12.0, 5.0), p(12.0, 19.0)], stroke);
            painter.line_segment([p(5.0, 12.0), p(12.0, 19.0)], stroke);
            painter.line_segment([p(12.0, 19.0), p(19.0, 12.0)], stroke);
        }
        "lock" => {
            painter.rect_stroke(
                Rect::from_min_max(p(5.0, 11.0), p(19.0, 21.0)),
                CornerRadius::same((2.0 * k) as u8),
                stroke,
                StrokeKind::Inside,
            );
            painter.add(Shape::line(
                vec![
                    p(8.0, 11.0),
                    p(8.0, 8.0),
                    p(12.0, 4.5),
                    p(16.0, 8.0),
                    p(16.0, 11.0),
                ],
                stroke,
            ));
        }
        "camera" => {
            painter.rect_stroke(
                Rect::from_min_max(p(2.0, 7.0), p(22.0, 20.0)),
                CornerRadius::same((3.0 * k) as u8),
                stroke,
                StrokeKind::Inside,
            );
            painter.circle_stroke(center + Vec2::new(0.0, 2.0 * k), 4.0 * k, stroke);
            painter.line_segment([p(8.0, 7.0), p(10.0, 4.0)], stroke);
            painter.line_segment([p(10.0, 4.0), p(14.0, 4.0)], stroke);
            painter.line_segment([p(14.0, 4.0), p(16.0, 7.0)], stroke);
        }
        "rth" => {
            let mut pts = Vec::new();
            for i in 0..=24 {
                let a = std::f32::consts::PI * (0.5 + 1.5 * i as f32 / 24.0);
                pts.push(center + Vec2::new(a.cos(), a.sin()) * 8.5 * k);
            }
            painter.add(Shape::line(pts, stroke));
            painter.add(Shape::convex_polygon(
                vec![
                    p(13.0, 3.0),
                    p(8.0, 5.0),
                    p(4.0, 9.0),
                    p(9.0, 9.5),
                    p(9.0, 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        "bluetooth" => {
            painter.add(Shape::line(
                vec![
                    p(6.5, 6.5),
                    p(17.5, 17.5),
                    p(12.0, 22.0),
                    p(12.0, 2.0),
                    p(17.5, 6.5),
                    p(6.5, 17.5),
                ],
                stroke,
            ));
        }
        "wifi" => {
            painter.circle_filled(p(12.0, 18.0), 1.6 * k, color);
            let mut pts1 = Vec::new();
            for i in 0..=12 {
                let a = std::f32::consts::PI * (0.75 + 0.5 * i as f32 / 12.0);
                pts1.push(p(12.0, 20.0) + Vec2::new(a.cos(), a.sin()) * 13.0 * k);
            }
            painter.add(Shape::line(pts1, stroke));
            let mut pts2 = Vec::new();
            for i in 0..=12 {
                let a = std::f32::consts::PI * (0.75 + 0.5 * i as f32 / 12.0);
                pts2.push(p(12.0, 20.0) + Vec2::new(a.cos(), a.sin()) * 8.0 * k);
            }
            painter.add(Shape::line(pts2, stroke));
        }
        "globe" => {
            painter.circle_stroke(center, 9.0 * k, stroke);
            painter.line_segment([p(3.0, 12.0), p(21.0, 12.0)], stroke);
            painter.line_segment([p(12.0, 3.0), p(12.0, 21.0)], stroke);
        }
        "plane" => {
            painter.add(Shape::convex_polygon(
                vec![p(3.0, 11.0), p(22.0, 2.0), p(13.0, 21.0), p(11.0, 13.0)],
                color,
                Stroke::NONE,
            ));
        }
        "check" => {
            painter.add(Shape::line(
                vec![p(5.0, 12.5), p(10.0, 17.5), p(19.5, 7.0)],
                stroke,
            ));
        }
        "alert" | "info" => {
            painter.circle_stroke(center, 9.0 * k, stroke);
            let (y0, y1, yd) = if name == "info" {
                (11.0, 16.5, 7.5)
            } else {
                (7.0, 12.5, 16.5)
            };
            painter.line_segment([p(12.0, y0), p(12.0, y1)], stroke);
            painter.circle_filled(p(12.0, yd), 1.4 * k, color);
        }
        "ring" => {
            painter.circle_stroke(center, 9.0 * k, Stroke::new(lw.max(1.0), color));
        }
        "fullscreen" => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.add(Shape::line(
                    vec![
                        p(12.0 + dx * 9.0, 12.0 + dy * 3.0),
                        p(12.0 + dx * 9.0, 12.0 + dy * 9.0),
                        p(12.0 + dx * 3.0, 12.0 + dy * 9.0),
                    ],
                    stroke,
                ));
            }
        }
        "layers" => {
            painter.add(Shape::closed_line(
                vec![p(12.0, 3.0), p(21.0, 8.0), p(12.0, 13.0), p(3.0, 8.0)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![p(4.5, 12.0), p(12.0, 16.0), p(19.5, 12.0)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![p(4.5, 16.5), p(12.0, 20.5), p(19.5, 16.5)],
                stroke,
            ));
        }
        "route" => {
            painter.circle_stroke(p(5.5, 18.5), 2.5 * k, stroke);
            painter.circle_stroke(p(18.5, 5.5), 2.5 * k, stroke);
            painter.add(Shape::line(
                vec![p(7.0, 16.5), p(10.0, 12.0), p(14.0, 12.0), p(17.0, 7.5)],
                stroke,
            ));
        }
        "terrain" => {
            painter.add(Shape::line(
                vec![p(2.0, 19.0), p(9.0, 8.0), p(14.0, 15.5)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![p(12.0, 19.0), p(16.5, 11.0), p(22.0, 19.0), p(2.0, 19.0)],
                stroke,
            ));
        }
        "compare" => {
            painter.circle_stroke(p(7.5, 12.0), 5.0 * k, stroke);
            painter.circle_stroke(p(16.5, 12.0), 5.0 * k, stroke);
        }
        "forest" => {
            painter.add(Shape::closed_line(
                vec![
                    p(12.0, 2.5),
                    p(17.5, 11.0),
                    p(14.5, 11.0),
                    p(19.0, 17.5),
                    p(5.0, 17.5),
                    p(9.5, 11.0),
                    p(6.5, 11.0),
                ],
                stroke,
            ));
            painter.line_segment([p(12.0, 17.5), p(12.0, 21.5)], stroke);
        }
        "play" => {
            painter.add(Shape::convex_polygon(
                vec![p(8.0, 5.0), p(19.0, 12.0), p(8.0, 19.0)],
                color,
                Stroke::NONE,
            ));
        }
        "pause" => {
            painter.line_segment([p(9.0, 6.0), p(9.0, 18.0)], stroke);
            painter.line_segment([p(15.0, 6.0), p(15.0, 18.0)], stroke);
        }
        "sound" => {
            painter.add(Shape::closed_line(
                vec![
                    p(4.0, 9.5),
                    p(8.0, 9.5),
                    p(13.0, 5.0),
                    p(13.0, 19.0),
                    p(8.0, 14.5),
                    p(4.0, 14.5),
                ],
                stroke,
            ));
            let mut pts = Vec::new();
            for i in 0..=8 {
                let t = i as f32 / 8.0;
                let a = -0.55 + 1.1 * t;
                pts.push(p(15.0 + 6.5 * a.cos(), 12.0 - 6.5 * a.sin()));
            }
            painter.add(Shape::line(pts, stroke));
        }
        "battery" => {
            painter.rect_stroke(
                Rect::from_min_max(p(3.0, 8.0), p(19.0, 16.0)),
                CornerRadius::same((2.0 * k) as u8),
                Stroke::new(lw.max(1.2), color),
                StrokeKind::Inside,
            );
            painter.line_segment([p(20.5, 10.5), p(20.5, 13.5)], stroke);
            painter.rect_filled(
                Rect::from_min_max(p(5.5, 10.0), p(9.5, 14.0)),
                CornerRadius::same((1.0 * k) as u8),
                color,
            );
        }
        _ => {}
    }
}

/// Logos de fabricante para el selector de conexión. Vectoriales y simples:
/// a 28 px un logo detallado es una mancha, así que son siluetas reconocibles.
pub fn brand(painter: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32) {
    let s = size / 2.0;
    let c = center;
    let k = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
    let stroke = Stroke::new((size / 14.0).max(1.2), color);
    match name {
        // DJI: el dron de cuatro brazos, visto cenital.
        "dji" => {
            for (dx, dy) in [(-0.62, -0.62), (0.62, -0.62), (-0.62, 0.62), (0.62, 0.62)] {
                painter.line_segment([c, k(dx, dy)], Stroke::new(stroke.width * 0.7, color));
                painter.circle_stroke(k(dx, dy), 0.26 * s, stroke);
            }
            painter.circle_filled(c, 0.2 * s, color);
        }
        // BetaFPV / ELRS: onda de radio saliendo de una base.
        "betafpv" => {
            // Subido 0.13·s: el glifo queda centrado óptico en la tarjeta.
            let c = c - Vec2::new(0.0, 0.13 * s);
            let k = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.circle_filled(k(0.0, 0.55), 0.16 * s, color);
            for (i, r) in [0.4f32, 0.7, 1.0].iter().enumerate() {
                let r = r * s;
                let a0 = 0.82;
                let span = 1.50;
                let pts: Vec<Pos2> = (0..=10)
                    .map(|n| {
                        let t = a0 + span * n as f32 / 10.0;
                        Pos2::new(c.x + r * t.cos(), c.y + 0.55 * s - r * t.sin())
                    })
                    .collect();
                painter.add(Shape::line(
                    pts,
                    Stroke::new(stroke.width * (1.0 - 0.15 * i as f32), color),
                ));
            }
        }
        // Betaflight: hélice de dos palas en movimiento.
        "betaflight" => {
            painter.circle_stroke(c, 0.85 * s, stroke);
            for a in [0.0f32, std::f32::consts::FRAC_PI_2] {
                let (sin, cos) = (a.sin(), a.cos());
                painter.line_segment(
                    [
                        c + Vec2::new(-cos, -sin) * 0.75 * s,
                        c + Vec2::new(cos, sin) * 0.75 * s,
                    ],
                    Stroke::new(stroke.width * 1.4, color),
                );
            }
            painter.circle_filled(c, 0.18 * s, color);
        }
        // ArduPilot / MAVLink: triángulo con punto de enlace.
        "mavlink" => {
            painter.add(Shape::convex_polygon(
                vec![k(0.0, -0.9), k(0.9, 0.6), k(-0.9, 0.6)],
                Color32::TRANSPARENT,
                stroke,
            ));
            painter.circle_filled(k(0.0, 0.1), 0.22 * s, color);
        }
        _ => {
            painter.circle_stroke(c, 0.8 * s, stroke);
        }
    }
}

/// Marca de Cometa: cometa facetada en marfil y champán.
pub fn logo(painter: &egui::Painter, center: Pos2, size: f32) {
    // Cometa de cuatro facetas con silueta más afilada y cola de dos trazos.
    // A 26 px el logo anterior era una mancha: ahora la faceta de luz es casi
    // blanca, la de sombra casi negra, y el perfil lleva un borde fino para que
    // el contorno se lea aunque el tamaño sea diminuto.
    let s = size / 2.0;
    let c = center;
    // Silueta: punta arriba a la derecha, quilla abajo, ala izquierda corta.
    let top = c + Vec2::new(1.35 * s, -s);
    let right = c + Vec2::new(0.95 * s, -0.10 * s);
    let bottom = c + Vec2::new(-0.10 * s, 1.0 * s);
    let left = c + Vec2::new(-s, -0.10 * s);
    let cross = c + Vec2::new(0.05 * s, -0.18 * s);

    let edge = Stroke::new((size / 26.0).max(0.7), G0);
    for (pts, fill) in [
        (vec![top, left, cross], ACCENT),           // luz: blanco pleno
        (vec![top, right, cross], TXT),             // segundo plano: blanco roto
        (vec![left, bottom, cross], LOGO_SHADE_1),  // sombra media
        (vec![right, bottom, cross], LOGO_SHADE_2), // sombra profunda
    ] {
        painter.add(Shape::convex_polygon(pts, fill, edge));
    }

    // La cola queda dentro del símbolo, incluso a escala de icono.
    let tail = [(-0.15, 0.87), (-0.58, 0.82), (-0.79, 1.11), (-1.20, 1.06)];
    let points = tail.map(|(x, y)| c + Vec2::new(x, y) * s);
    painter.add(Shape::line(
        points.to_vec(),
        Stroke::new((size * 0.055).max(1.1), MUT),
    ));
}

/// Pestañas subordinadas de la cabecera (estilo `Tab::Settings`): etiquetas
/// medidas y repartidas por el ancho disponible. Si no caben en una línea se
/// envuelven con elipsis y tooltip, y en ventanas muy estrechas van en una
/// barra fina con scroll lateral: ninguna pestaña se recorta ni colisiona ni
/// a 960×600 en alemán o ruso.
pub fn sub_tabs<T: Copy + PartialEq>(ui: &mut Ui, items: &[(&str, T)], active: T) -> Option<T> {
    let width = ui.available_width();
    let narrow = width < items.len() as f32 * 96.0;
    let mut picked = None;
    let mut draw = |ui: &mut Ui, spread: bool, width: f32| {
        // Mide todas las etiquetas primero; el sobrante se reparte si hay sitio.
        let fonts: Vec<FontId> = items
            .iter()
            .map(|(_, value)| {
                if *value == active {
                    head(FONT_BODY)
                } else {
                    medium(FONT_BODY)
                }
            })
            .collect();
        let natural: Vec<f32> = items
            .iter()
            .enumerate()
            .map(|(i, (label, _))| {
                let text = crate::i18n::t(label).to_string();
                ui.painter()
                    .layout_no_wrap(text, fonts[i].clone(), TXT)
                    .size()
                    .x
                    + 24.0
            })
            .collect();
        let sum: f32 = natural.iter().sum::<f32>() + SPACE_1 * items.len().saturating_sub(1) as f32;
        let share = if spread && !items.is_empty() {
            ((width - sum) / items.len() as f32).max(0.0)
        } else {
            0.0
        };
        ui.spacing_mut().item_spacing.x = SPACE_1;
        let start_y = ui.cursor().min.y;
        let mut x = ui.cursor().min.x;
        for (i, (label, value)) in items.iter().enumerate() {
            // Mínimo táctil por pestaña cuando hay holgura; apretado, cada una
            // guarda al menos su texto.
            let w = if spread {
                if sum > width {
                    ((width - SPACE_1 * items.len().saturating_sub(1) as f32) / items.len() as f32)
                        .max(1.)
                } else {
                    natural[i] + share
                }
            } else {
                natural[i]
            };
            let selected = *value == active;
            let text = crate::i18n::t(label);
            // allocate_exact_size apila en vertical dentro de un scope de ancho
            // fijo; colocamos el rect a mano para que queden en FILA.
            let rect = Rect::from_min_size(Pos2::new(x, start_y), Vec2::new(w, CONTROL_H_SM));
            let resp = ui.allocate_rect(rect, Sense::click());
            x += w + SPACE_1;
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, text)
            });
            let hovered = resp.hovered();
            let focused = resp.has_focus();
            let clicked = resp.clicked();
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter_at(rect);
            if hovered || focused {
                p.rect_filled(rect.shrink(2.), CornerRadius::same(RADIUS), G4);
            }
            let glyph = match *label {
                "Historial" => "clock",
                "Mapa" => "globe",
                "Reproductor" => "play",
                "Gráficas" => "replay",
                "En directo" => "vision",
                "Tienda de modelos" => "layers",
                "Vuelo" => "plane",
                "Seguridad" => "lock",
                "Vídeo" => "camera",
                "Práctica" => "pad",
                "Enlaces" => "link",
                "Atajos" => "menu",
                "Sistema" => "settings",
                _ => "",
            };
            let ink = if selected || focused { TXT } else { MUT };
            let fits = natural[i] + 15. < w && !glyph.is_empty();
            let lead = if fits { 23. } else { 0. };
            let shown = elide(ui, text, &fonts[i], (w - lead - 12.).max(12.));
            let tooltip = shown != text;
            let block = natural[i] - 24. + lead;
            if fits {
                icon(
                    &p,
                    glyph,
                    rect.center() - Vec2::new(block * 0.5 - 8., 0.),
                    16.,
                    if selected { GRN } else { MUT },
                );
            }
            p.text(
                rect.center() + Vec2::new(lead * 0.5, 0.),
                Align2::CENTER_CENTER,
                shown,
                fonts[i].clone(),
                ink,
            );
            let base = rect.bottom() - 1.;
            p.hline(
                rect.left()..=rect.right() + SPACE_1,
                base,
                Stroke::new(1., G2),
            );
            if selected {
                let half = ((block + 20.) * 0.5).min(w * 0.5);
                p.hline(
                    (rect.center().x - half)..=(rect.center().x + half),
                    base,
                    Stroke::new(2., GRN),
                );
            }
            let resp = if tooltip {
                resp.on_hover_text(text)
            } else {
                resp
            };
            let _ = resp;
            if clicked && !selected {
                picked = Some(*value);
            }
        }
    };
    if narrow {
        // Barra fina con scroll lateral: cada pestaña guarda su ancho natural.
        egui::ScrollArea::horizontal()
            .id_salt("sub_tabs_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                draw(ui, false, items.len() as f32 * 96.0);
            });
    } else {
        ui.scope_builder(
            UiBuilder::new().max_rect(Rect::from_min_size(
                ui.cursor().min,
                Vec2::new(width, CONTROL_H_SM),
            )),
            |ui| {
                ui.set_width(width);
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                draw(ui, true, width);
            },
        );
    }
    ui.add_space(SPACE_1);
    picked
}

/// Botón compacto tipo «píldora». Mismo `Kind`/`State` que el resto, altura
/// táctil de `CONTROL_H_SM` salvo petición explícita. Etiqueta elipsada con
/// tooltip cuando no cabe.
pub fn pill_button(ui: &mut Ui, label: &str, kind: Kind, enabled: bool) -> Response {
    pill_button_sized(ui, label, kind, CONTROL_H_SM, enabled)
}

/// Igual con altura propia: todo control de la app pasa por esta escala.
pub fn pill_button_sized(
    ui: &mut Ui,
    label: &str,
    kind: Kind,
    height: f32,
    enabled: bool,
) -> Response {
    let label_localized = crate::i18n::render(label);
    let label = label_localized.as_ref();
    let enabled = enabled && ui.is_enabled();
    let font = if matches!(kind, Kind::Normal | Kind::Ghost) {
        medium(FONT_BODY)
    } else {
        head(FONT_BODY)
    };
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), TXT)
        .size()
        .x;
    // A wrapped row must reserve the full button before asking egui to
    // allocate it. The unused tail of the current row may be only a few px.
    let room = if ui.layout().main_wrap() && ui.layout().main_dir().is_horizontal() {
        ui.max_rect().width()
    } else {
        ui.available_width()
    };
    let width = (text_w + 24.0).min(room).max(48.0);
    let size = Vec2::new(width, height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let pressed = enabled && resp.is_pointer_button_down_on();
    let state = if !enabled {
        State::Disabled
    } else if pressed {
        State::Pressed
    } else if resp.hovered() {
        State::Hover
    } else {
        State::Rest
    };
    // Keep the high-contrast frame for safety and focus. Repeated toolbar
    // actions use less ink than the primary action or the active selection.
    let (fill, line, fg) = match (kind, state) {
        (Kind::Ghost, State::Rest) => (Color32::TRANSPARENT, Color32::TRANSPARENT, MUT),
        (Kind::Normal, State::Rest) => (G4, G2, TXT),
        (Kind::Selected, State::Rest) => (ACCENT_BG, LINE, TXT),
        _ => {
            let (fill, line, fg, _) = look(kind, state);
            (fill, line, fg)
        }
    };
    let focus = resp.has_focus();
    ui.painter_at(rect).rect(
        rect,
        CornerRadius::same(RADIUS),
        fill,
        Stroke::new(
            if focus { 2.0 } else { 1.0 },
            if focus { ACCENT } else { line },
        ),
        StrokeKind::Inside,
    );
    let shown = elide(ui, label, &font, (rect.width() - 16.0).max(4.0));
    let truncated = shown != label;
    let p = ui.painter_at(rect);
    p.text(rect.center(), Align2::CENTER_CENTER, shown, font, fg);
    if truncated {
        resp.on_hover_text(label)
    } else {
        resp
    }
}

/// Botón de barra de herramientas: alto `CONTROL_H_SM` y ancho mínimo con su
/// texto, dentro del sitio disponible de la fila.
#[cfg_attr(not(test), allow(dead_code))]
pub fn toolbar_button(ui: &mut Ui, label: &str, kind: Kind, enabled: bool) -> Response {
    pill_button_sized(ui, label, kind, CONTROL_H_SM, ui.is_enabled() && enabled)
}

/// Fila seleccionable de lista (sustituye `egui::Button::selectable`): ancho
/// completo, altura táctil, texto elipsado con tooltip.
pub fn selectable_row(
    ui: &mut Ui,
    label: &str,
    mono_font: bool,
    selected: bool,
    enabled: bool,
) -> Response {
    let label_localized = crate::i18n::render(label);
    let label = label_localized.as_ref();
    let enabled = enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), TOUCH_MIN), sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    let active = resp.hovered() || resp.has_focus();
    let bg = if resp.is_pointer_button_down_on() {
        G4
    } else if selected {
        ACCENT_BG
    } else if active {
        G3
    } else {
        Color32::TRANSPARENT
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(RADIUS), bg);
    if selected {
        let marker = Rect::from_center_size(
            rect.left_center() + Vec2::new(1.5, 0.0),
            Vec2::new(3.0, 18.0),
        );
        p.rect_filled(marker, CornerRadius::same(RADIUS_SM), ACCENT);
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            CornerRadius::same(RADIUS),
            Stroke::new(1.0, ACCENT),
            StrokeKind::Inside,
        );
    }
    let font = if mono_font {
        mono(FONT_MONO_DATA)
    } else {
        medium(FONT_BODY)
    };
    let text_max = (rect.width() - 24.0).max(8.0);
    let shown = elide(ui, label, &font, text_max);
    let truncated = shown != label;
    let fg = if selected || active { TXT } else { MUT };
    p.text(
        rect.left_center() + Vec2::new(SPACE_3, 0.0),
        Align2::LEFT_CENTER,
        shown,
        font,
        fg,
    );
    if truncated {
        resp.on_hover_text(label)
    } else {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// Tesela de imagen marcable (sustituye `egui::Button::image`): esquinas,
/// anillo de foco y cursor de mano, como el resto de controles.
pub fn image_tile(ui: &mut Ui, tex: &egui::TextureHandle, size: Vec2, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), ""));
    let focus = resp.has_focus();
    let p = ui.painter_at(rect);
    p.rect(
        rect,
        CornerRadius::same(RADIUS),
        G0,
        Stroke::new(
            if focus || selected { 2.0 } else { 1.0 },
            if focus || selected { ACCENT } else { EDGE },
        ),
        StrokeKind::Inside,
    );
    let inset = 2.0;
    let img_rect = rect.shrink(inset);
    let ratio = img_rect.aspect_ratio() / tex.aspect_ratio();
    let uv = egui::Rect::from_center_size(
        Pos2::new(0.5, 0.5),
        Vec2::new(ratio.min(1.0), (1.0 / ratio).min(1.0)),
    );
    p.image(tex.id(), img_rect, uv, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Tira de KPI: `items` de (etiqueta, valor, color) en 5 columnas y, por
/// debajo de 660 px, en 3. El valor usa el token de cifra grande del tema.
pub fn kpi_strip(ui: &mut Ui, items: &[(&str, String, Color32)]) {
    widgets_card(ui, G3, G2, |ui| {
        let cols = if ui.available_width() > 660.0 { 5 } else { 3 };
        ui.vertical(|ui| {
            for chunk in items.chunks(cols) {
                let cw = (ui.available_width()
                    - ui.spacing().item_spacing.x * (chunk.len() - 1) as f32)
                    / chunk.len() as f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = TOUCH_MIN;
                    for (key, value, color) in chunk {
                        ui.allocate_ui_with_layout(
                            Vec2::new(cw, 48.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(cw);
                                ui.spacing_mut().item_spacing.y = SPACE_1;
                                for (label, font, tint) in [
                                    (crate::i18n::t(key), medium(FONT_SMALL), MUT),
                                    (value.as_str(), mono_bold(FONT_KPI), *color),
                                ] {
                                    let w = ui
                                        .painter()
                                        .layout_no_wrap(label.to_owned(), font.clone(), tint)
                                        .size()
                                        .x;
                                    let mut fitted = font;
                                    if w > cw {
                                        fitted.size = (fitted.size * (cw - 1.) / w).max(FONT_LABEL);
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(label).font(fitted).color(tint),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(label);
                                }
                            },
                        );
                    }
                });
            }
        });
    });
}

/// Tarjeta unificada: relleno, filete y radio de panel. Un solo marco para
/// toda la app; los literales dispersos de antes vivían sin tema.
pub fn card<R>(ui: &mut Ui, fill: Color32, stroke: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    widgets_card(ui, fill, stroke, add)
}

fn widgets_card<R>(
    ui: &mut Ui,
    fill: Color32,
    stroke: Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(egui::Margin::same(SPACE_3 as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

#[cfg(test)]
mod stepper_tests {
    use super::snap_to_step;
    /// El arrastre redondea al mismo paso que los botones. Sin esto daba
    /// valores con decimales que el usuario no había pedido.
    #[test]
    fn dragging_lands_on_a_step() {
        assert_eq!(snap_to_step(63.4, 20.0, 100.0, 5.0), 65.0);
        assert_eq!(snap_to_step(61.0, 20.0, 100.0, 5.0), 60.0);
        // Extremos: nunca fuera del rango.
        assert_eq!(snap_to_step(999.0, 20.0, 100.0, 5.0), 100.0);
        assert_eq!(snap_to_step(-50.0, 20.0, 100.0, 5.0), 20.0);
        // Paso inválido no divide por cero.
        assert_eq!(snap_to_step(55.0, 20.0, 100.0, 0.0), 55.0);
    }
}
