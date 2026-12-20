//! Grafito 2. White actions, ice selection, mint confirmation and separate warning levels.
//! Los instrumentos sobre vídeo llevan su propio fondo para seguir siendo
//! legibles sobre una imagen clara o con mucho detalle.

use std::sync::Arc;

use egui::{Color32, FontFamily, FontId};

use crate::grafito::{color, component, extra, role, state};

pub const fn rgba([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

// Mantener nombres cortos para el pintor. Los valores vienen de Grafito.
pub const G0: Color32 = rgba(role::CANVAS);
pub const CHROME: Color32 = rgba(role::CHROME);
pub const G1: Color32 = rgba(role::SURFACE);
pub const G2: Color32 = rgba(role::SEPARATOR);
pub const G3: Color32 = rgba(role::CONTROL);
pub const G4: Color32 = rgba(role::SELECTED);
pub const LINE: Color32 = rgba(role::CONTROL_EDGE);
pub const TXT: Color32 = rgba(role::TEXT);
pub const MUT: Color32 = rgba(role::SECONDARY_TEXT);
pub const DIM: Color32 = rgba(role::QUIET_TEXT);
pub const INK: Color32 = rgba(role::ON_PRIMARY);
pub const ACCENT: Color32 = rgba(role::PRIMARY);
pub const ACCENT_BG: Color32 = G4;
pub const ACCENT_LINE: Color32 = rgba(role::EMPHASIS_EDGE);
pub const GRN: Color32 = rgba(role::SUCCESS);
pub const GRN_BG: Color32 = rgba(role::SUCCESS_SURFACE);
pub const GRN_LINE: Color32 = rgba(role::SUCCESS_EDGE);
pub const ICE: Color32 = rgba(role::INFO);
pub const ICE_BG: Color32 = rgba(role::INFO_SURFACE);
pub const ICE_LINE: Color32 = rgba(role::INFO_EDGE);
pub const RED: Color32 = rgba(role::ERROR);
pub const RED_HI: Color32 = RED;
pub const RED_BG: Color32 = rgba(role::ERROR_SURFACE);
pub const RED_LINE: Color32 = rgba(role::ERROR_EDGE);
pub const AMB: Color32 = rgba(role::WARNING);
pub const AMB_BG: Color32 = rgba(role::WARNING_SURFACE);
pub const AMB_LINE: Color32 = rgba(role::WARNING_EDGE);
pub const OFF_LINE: Color32 = LINE;
pub const RED_DEEP: Color32 = rgba(role::URGENT);
pub const ALARM_TXT: Color32 = rgba(role::ON_URGENT);
pub const HUD_MINT: Color32 = GRN;
pub const HUD_TXT: Color32 = ACCENT;
pub const HUD_MUT: Color32 = MUT;
pub const HUD_PANEL: Color32 = rgba(role::OVERLAY);
pub const HUD_LINE: Color32 = rgba(role::TRIM);
/// Zonas UAS de ENAIRE en el mapa y sus etiquetas (base: `enaire::Layer::rgb`).
pub const ENAIRE_AERO: Color32 = rgba(state::ENAIRE_AERO);
pub const ENAIRE_URBANO: Color32 = rgba(state::ENAIRE_URBANO);
pub const ENAIRE_INFRA: Color32 = rgba(state::ENAIRE_INFRA);
/// Relleno translúcido de copas en el mapa de práctica.
pub const CANOPY_FILL: Color32 = rgba(state::CANOPY);
/// Navegación seleccionada: fondo y borde del rol `navActive`/`navActiveEdge`.
pub const NAV_ACTIVE_BG: Color32 = rgba(role::NAV_ACTIVE);
pub const NAV_ACTIVE_LINE: Color32 = rgba(role::NAV_ACTIVE_EDGE);
pub const PRIMARY_HOVER: Color32 = TXT;
pub const PRIMARY_PRESSED: Color32 = MUT;
pub const ACCENT_BG_HOVER: Color32 = rgba(color::ACTIVE);
pub const AMB_BG_HOVER: Color32 = rgba(state::AMBER_BG_HOVER);
pub const RED_BG_HOVER: Color32 = rgba(state::RED_BG_HOVER);
pub const RED_DEEP_HOVER: Color32 = rgba(state::RED_DEEP_HOVER);
pub const RED_DEEP_PRESSED: Color32 = rgba(state::RED_DEEP_PRESSED);
pub const INK_MUT: Color32 = rgba(extra::KEYLINE);
pub const EDGE: Color32 = rgba(role::TRIM);
pub const RADIUS_SM: u8 = 2; // barras y progreso
pub const RADIUS: u8 = component::BUTTON_RADIUS as u8; // controles: botones, celdas, chips
pub const RADIUS_PANEL: u8 = component::PANEL_RADIUS as u8; // tarjetas, menú, modales

// ---- Tokens de diseño (UX/UI) ----
/// Escala de espacio (px lógicos): 4, 8, 12, 16, 24, 32.
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 24.0;
pub const SPACE_6: f32 = 32.0;

/// Escala de espaciado de la UI: `space(n)` con n=1..6.
pub fn space(n: u8) -> f32 {
    match n {
        1 => SPACE_1,
        2 => SPACE_2,
        3 => SPACE_3,
        4 => SPACE_4,
        5 => SPACE_5,
        _ => SPACE_6,
    }
}
/// Objetivo táctil mínimo para cabina de vuelo (Apple HIG / Material): 44 px.
pub const TOUCH_MIN: f32 = component::TARGET_MIN_HEIGHT;
pub const CONTROL_H: f32 = component::BUTTON_HEIGHT;
pub const CONTROL_H_LG: f32 = component::BUTTON_HEIGHT;
pub const CONTROL_H_SM: f32 = component::BUTTON_HEIGHT;
/// Tipografía: cuerpo, etiqueta, título, cifra grande.
/// Escala cerrada: cualquier tamaño fuera de esta lista es un bug de diseño.
pub const FONT_BADGE: f32 = component::BADGE_LABEL_SIZE;
pub const FONT_FIELD: f32 = component::FIELD_TEXT_SIZE;
pub const FONT_BAR: f32 = crate::grafito::typography::UI17_SEMI_BOLD.size;
pub const FONT_LEAD: f32 = crate::grafito::typography::UI18_SEMI_BOLD.size;
pub const FONT_HEADING: f32 = crate::grafito::typography::UI18_SEMI_BOLD.size;
pub const FONT_READOUT_COMPACT: f32 = crate::grafito::layout::COMPACT_READOUT_SIZE;
pub const FONT_READOUT: f32 = crate::grafito::layout::STANDARD_READOUT_SIZE;
pub const FONT_LABEL: f32 = component::KEY_LABEL_SIZE; // etiquetas de sección/campo
pub const FONT_SMALL: f32 = 12.0; // texto secundario y notas
pub const FONT_CAPTION: f32 = 12.0; // texto de apoyo bajo un control
pub const FONT_DISPLAY: f32 = crate::grafito::typography::UI30_SEMI_BOLD.size;
pub const FONT_H1: f32 = crate::grafito::typography::DATA20_BOLD.size; // título de modal/tarjeta
pub const FONT_SUB: f32 = 14.0; // subtítulo de sección
pub const FONT_KPI: f32 = crate::grafito::typography::UI24_SEMI_BOLD.size; // cifra grande (telemetría, KPI)
pub const FONT_MONO_DATA: f32 = 12.0; // datos numéricos en mono
pub const FONT_BODY: f32 = component::BUTTON_LABEL_SIZE;
pub const FONT_TITLE: f32 = crate::grafito::typography::UI16_SEMI_BOLD.size;
/// Altura de cada pestaña en la columna del menú (44 px también en ventanas compactas).
pub const TAB_ITEM_H: f32 = 44.0;

// ---- Movimiento ----
/// Fundido corto de filas y pestañas.
pub const MOTION_FAST: f32 = 0.090;
/// Apertura de menú, modal y aviso.
pub const MOTION_MENU: f32 = 0.120;
/// Desplazamiento leve, en la escala de espacio (8 px).
pub const MOTION_SHIFT: f32 = SPACE_2;
/// Escala inicial de menú y tarjetas. El reposo es 1.
pub const MOTION_SCALE_FROM: f32 = 0.98;

/// Segundos de animación. Con movimiento reducido el cambio es inmediato.
pub fn motion_secs(reduced: bool, seconds: f32) -> f32 {
    if reduced {
        0.0
    } else {
        seconds
    }
}

/// `COMETA_REDUCED_MOTION=1` (también true/yes/on).
pub fn env_requests_reduced_motion(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Ajuste, variable de entorno o preferencia del sistema.
pub fn prefers_reduced_motion(setting: bool, env_value: Option<&str>, system: bool) -> bool {
    setting || env_requests_reduced_motion(env_value) || system
}

/// Variable de entorno o preferencia del sistema, sin el interruptor.
pub fn motion_environment() -> bool {
    env_requests_reduced_motion(std::env::var("COMETA_REDUCED_MOTION").ok().as_deref())
        || system_prefers_reduced_motion()
}

/// Preferencia del sistema, leída una sola vez y sin dependencias nuevas.
///
/// - macOS: `defaults read com.apple.universalaccess reduceMotion` igual a 1.
/// - Windows: `HKCU\Control Panel\Desktop\WindowMetrics\MinAnimate` igual a 0.
/// - Linux: `gtk-enable-animations=0` en `~/.config/gtk-3.0` o `gtk-4.0/settings.ini`.
///
/// No se consulta el portal de Wayland ni `gsettings` (puede bloquear si D-Bus no
/// responde). Si no hay lectura, no se supone movimiento reducido.
pub fn system_prefers_reduced_motion() -> bool {
    static CACHE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHE.get_or_init(read_system_reduced_motion)
}

fn read_system_reduced_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_reduce_motion()
    }
    #[cfg(target_os = "windows")]
    {
        windows_reduce_motion()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        gtk_reduce_motion()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
fn macos_reduce_motion() -> bool {
    let Ok(out) = std::process::Command::new("defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return false;
    };
    out.status.success() && std::str::from_utf8(&out.stdout).is_ok_and(|s| s.trim() == "1")
}

#[cfg(target_os = "windows")]
fn windows_reduce_motion() -> bool {
    let Ok(out) = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Control Panel\Desktop\WindowMetrics",
            "/v",
            "MinAnimate",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    out.status.success()
        && text.contains("MinAnimate")
        && text.split_whitespace().last() == Some("0")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn gtk_reduce_motion() -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let home = std::path::PathBuf::from(home);
    for rel in [
        ".config/gtk-3.0/settings.ini",
        ".config/gtk-4.0/settings.ini",
    ] {
        let Ok(text) = std::fs::read_to_string(home.join(rel)) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            let Some(value) = line.strip_prefix("gtk-enable-animations") else {
                continue;
            };
            let value = value.trim().trim_start_matches('=').trim();
            if value == "0" || value.eq_ignore_ascii_case("false") {
                return true;
            }
        }
    }
    false
}

/// 0..1 con ease-out. La primera vez que egui ve el id parte del destino;
/// los cambios siguientes duran `seconds`, o cero si `reduced`.
pub fn motion_bool(
    ctx: &egui::Context,
    id: egui::Id,
    on: bool,
    reduced: bool,
    seconds: f32,
) -> f32 {
    ctx.animate_bool_with_time_and_easing(
        id,
        on,
        motion_secs(reduced, seconds),
        egui::emath::easing::cubic_out,
    )
}

/// Valor continuo (subrayado). Con movimiento reducido salta al destino.
pub fn motion_value(
    ctx: &egui::Context,
    id: egui::Id,
    target: f32,
    reduced: bool,
    seconds: f32,
) -> f32 {
    ctx.animate_value_with_time(id, target, motion_secs(reduced, seconds))
}

/// Escala 0,98→1 alrededor del centro y un desplazamiento vertical leve.
/// En reposo (`t` = 1) es la identidad: no mueve los clics.
pub fn menu_transform(bounds: egui::Rect, t: f32) -> egui::emath::TSTransform {
    let t = t.clamp(0.0, 1.0);
    let scale = MOTION_SCALE_FROM + (1.0 - MOTION_SCALE_FROM) * t;
    let shift = MOTION_SHIFT * (1.0 - t);
    if (scale - 1.0).abs() < f32::EPSILON && shift.abs() < f32::EPSILON {
        return egui::emath::TSTransform::IDENTITY;
    }
    let c = bounds.center();
    egui::emath::TSTransform::new(
        egui::vec2(c.x * (1.0 - scale), c.y * (1.0 - scale) + shift),
        scale,
    )
}

/// Opacidad de un toast. Los avisos críticos y el movimiento reducido quedan en 1.
pub fn toast_motion(reduced: bool, critical: bool, age_s: f32, left_s: f32) -> f32 {
    if reduced || critical {
        return 1.0;
    }
    let enter = (age_s / MOTION_MENU).clamp(0.0, 1.0);
    let leave = (left_s / MOTION_MENU).clamp(0.0, 1.0);
    egui::emath::easing::cubic_out(enter.min(leave))
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        ch(a.r(), b.r()),
        ch(a.g(), b.g()),
        ch(a.b(), b.b()),
        ch(a.a(), b.a()),
    )
}

pub fn scale_alpha(color: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (color.a() as f32 * t).round() as u8,
    )
}

fn reduced_key() -> egui::Id {
    egui::Id::unique("cometa_reduced_motion")
}

/// La vista del menú publica si este frame debe saltarse el movimiento.
pub fn note_reduced(ui: &egui::Ui, reduced: bool) {
    ui.data_mut(|d| d.insert_temp(reduced_key(), reduced));
}

pub fn ui_reduced(ui: &egui::Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(reduced_key()).unwrap_or(false))
}

/// Tono de estado de chips y avisos: (relleno, borde, texto).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Quiet,
    Off,
    Info,
    Ok,
    Warn,
    Danger,
}

impl Tone {
    pub fn colors(self) -> (Color32, Color32, Color32) {
        match self {
            Tone::Neutral => (G1, G2, TXT),
            Tone::Quiet => (G3, G2, MUT),
            Tone::Off => (G0, OFF_LINE, DIM),
            Tone::Info => (ICE_BG, ICE_LINE, ICE),
            Tone::Ok => (GRN_BG, GRN_LINE, GRN),
            Tone::Warn => (AMB_BG, AMB_LINE, AMB),
            Tone::Danger => (RED_BG, RED_LINE, RED_HI),
        }
    }

    pub fn fg(self) -> Color32 {
        self.colors().2
    }
}

// ---- Fuentes de interfaz ----
const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");
const GEIST_MONO: &[u8] = include_bytes!("../assets/fonts/GeistMono-Regular.ttf");
const GEIST_MONO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/GeistMono-Medium.ttf");
const GEIST_MONO_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/GeistMono-SemiBold.ttf");

pub fn family(name: &str) -> FontFamily {
    FontFamily::Name(Arc::from(name))
}

pub fn proportional(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, family("InterMedium"))
}

pub fn head(size: f32) -> FontId {
    FontId::new(size, family("InterSemiBold"))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, family("GeistMonoSemiBold"))
}

/// Carga Inter y fija el estilo oscuro de Cometa. Se llama una vez al arrancar.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, data) in [
        ("inter-regular", INTER_REGULAR),
        ("inter-medium", INTER_MEDIUM),
        ("inter-semibold", INTER_SEMIBOLD),
        ("inter-bold", INTER_BOLD),
        ("geistmono-regular", GEIST_MONO),
        ("geistmono-medium", GEIST_MONO_MEDIUM),
        ("geistmono-semibold", GEIST_MONO_SEMIBOLD),
    ] {
        fonts.font_data.insert(
            name.to_string(),
            Arc::new(egui::FontData::from_static(data)),
        );
    }
    // Leer Menlo únicamente del sistema local. Nunca se empaqueta ni se exporta.
    #[cfg(target_os = "macos")]
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Menlo.ttc") {
        let mut face = egui::FontData::from_owned(bytes);
        for (name, index) in [("geistmono-regular", 0), ("geistmono-semibold", 1)] {
            face.index = index;
            fonts.font_data.insert(name.into(), Arc::new(face.clone()));
        }
    }
    // Inter delante, pero conservando las fuentes de serie como respaldo: así no
    // desaparecen glifos que Inter no trae (≤, ✓, flechas, emoji).
    let prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut prop = vec!["inter-regular".to_string()];
    prop.extend(prop_fallback.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);
    let mut mono_list = vec!["geistmono-regular".to_string()];
    mono_list.extend(mono_fallback.iter().cloned());
    fonts.families.insert(FontFamily::Monospace, mono_list);
    let custom = |first: &str, second: &str| -> Vec<String> {
        let mut list = vec![first.to_string(), second.to_string()];
        list.extend(prop_fallback.iter().cloned());
        list
    };
    fonts.families.insert(
        family("InterMedium"),
        custom("inter-medium", "inter-regular"),
    );
    fonts.families.insert(
        family("InterSemiBold"),
        custom("inter-semibold", "inter-medium"),
    );
    fonts
        .families
        .insert(family("InterBold"), custom("inter-bold", "inter-semibold"));
    fonts.families.insert(family("GeistMonoSemiBold"), {
        let mut list = vec![
            "geistmono-semibold".to_string(),
            "geistmono-regular".to_string(),
        ];
        list.extend(mono_fallback.iter().cloned());
        list
    });
    // Cobertura de los ideogramas de la interfaz, también en familias mono.
    fonts.font_data.insert(
        "noto-sc".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/NotoSansSC-UI.ttf"
        ))),
    );
    for family in fonts.families.values_mut() {
        family.push("noto-sc".into());
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style
        .text_styles
        .insert(egui::TextStyle::Body, proportional(FONT_BODY));
    style
        .text_styles
        .insert(egui::TextStyle::Button, head(FONT_BODY));
    style
        .text_styles
        .insert(egui::TextStyle::Small, proportional(FONT_LABEL));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, head(FONT_TITLE));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, mono(FONT_MONO_DATA));
    style.spacing.item_spacing = egui::vec2(SPACE_2, SPACE_2);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    // Legion Go: nada táctil por debajo de 44 px de alto.
    style.spacing.interact_size.y = TOUCH_MIN;
    style.visuals = visuals();
    ctx.set_global_style(style);
}

fn visuals() -> egui::Visuals {
    // TEMA OSCURO: los widgets nativos (combos, sliders, tooltips) deben seguir
    // la paleta de la app, no el gris de serie de egui.
    let mut v = egui::Visuals::dark();
    v.panel_fill = G0;
    v.window_fill = G1;
    // Receso (fondo de campos de texto): un tono por debajo del panel.
    v.extreme_bg_color = G3;
    v.faint_bg_color = G1;
    v.window_stroke = egui::Stroke::new(1.0, G2);
    v.window_corner_radius = egui::CornerRadius::same(RADIUS_PANEL);
    v.menu_corner_radius = egui::CornerRadius::same(RADIUS);
    v.selection.bg_fill = ICE_BG;
    v.selection.stroke = egui::Stroke::new(1.0, ICE);
    v.hyperlink_color = ICE;
    v.override_text_color = Some(TXT);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = G1;
    w.noninteractive.weak_bg_fill = G1;
    w.noninteractive.bg_stroke = egui::Stroke::new(1.0, G2);
    w.noninteractive.fg_stroke = egui::Stroke::new(1.0, TXT);
    w.noninteractive.corner_radius = egui::CornerRadius::same(RADIUS);
    w.inactive.bg_fill = G3;
    w.inactive.weak_bg_fill = G3;
    w.inactive.bg_stroke = egui::Stroke::new(1.0, LINE);
    w.inactive.fg_stroke = egui::Stroke::new(1.0, TXT);
    w.inactive.corner_radius = egui::CornerRadius::same(RADIUS);
    w.hovered.bg_fill = G4;
    w.hovered.weak_bg_fill = G4;
    w.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT_LINE);
    w.hovered.fg_stroke = egui::Stroke::new(1.0, TXT);
    w.hovered.corner_radius = egui::CornerRadius::same(RADIUS);
    w.active.bg_fill = ACCENT_BG;
    w.active.weak_bg_fill = ACCENT_BG;
    w.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    w.active.fg_stroke = egui::Stroke::new(1.0, ACCENT);
    w.active.corner_radius = egui::CornerRadius::same(RADIUS);
    w.open.bg_fill = G1;
    w.open.bg_stroke = egui::Stroke::new(1.0, G2);
    w.open.fg_stroke = egui::Stroke::new(1.0, TXT);
    w.open.corner_radius = egui::CornerRadius::same(RADIUS);
    // Hover de elementos de lista/selectable: relleno neutro, no el de serie.
    v.widgets.hovered.weak_bg_fill = G4;
    v
}

/// Parpadeo a 2 Hz del indicador crítico (batería < 15 %).
pub fn blink_crit(now: f64) -> bool {
    (now * 2.0) as i64 % 2 == 0
}

/// Texto con «…» si no cabe en `max_w` (el mismo recorte que el Tk original).
pub fn elide(ui: &egui::Ui, text: &str, font: &FontId, max_w: f32) -> String {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), TXT);
    if galley.size().x <= max_w {
        return text.to_string();
    }
    // Acota las mediciones de texto incluso con errores y rutas muy largos.
    // Los índices de char_indices nunca dividen una secuencia UTF-8.
    let boundaries: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
    let fits = boundaries.partition_point(|&end| {
        let candidate = format!("{}…", text[..end].trim_end());
        ui.painter()
            .layout_no_wrap(candidate, font.clone(), TXT)
            .size()
            .x
            <= max_w
    });
    let end = boundaries.get(fits.saturating_sub(1)).copied().unwrap_or(0);
    format!("{}…", text[..end].trim_end())
}

#[cfg(test)]
mod contrast {
    use super::*;

    fn lum(c: Color32) -> f64 {
        let f = |v: u8| {
            let x = v as f64 / 255.0;
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn ratio(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (lum(a), lum(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// WCAG AA (4.5:1) para cada PAR texto/fondo que la app pinta de verdad:
    /// el texto de cada tono sobre su propio fondo, y el texto neutro sobre los
    /// fondos neutros. No se prueba cualquier color sobre cualquier fondo: un
    /// texto verde sobre fondo rojo nunca se usa, y un test que lo exija
    /// inventaría un requisito que no existe.
    #[test]
    fn real_text_pairs_meet_aa() {
        let mut pairs: Vec<(String, Color32, Color32)> = Vec::new();
        for tone in [
            Tone::Neutral,
            Tone::Quiet,
            Tone::Off,
            Tone::Info,
            Tone::Ok,
            Tone::Warn,
            Tone::Danger,
        ] {
            let (bg, _, fg) = tone.colors();
            pairs.push((format!("{tone:?}"), fg, bg));
        }
        // Botón primario: blanco de relleno con texto INK.
        pairs.push(("primario".into(), INK, TXT));
        // Emergencia: texto blanco sobre rojo profundo.
        pairs.push(("emergencia".into(), ALARM_TXT, RED_DEEP));
        // Foco/selección: blanco sobre su relleno y sobre el fondo.
        pairs.push(("acento/G0".into(), ACCENT, G0));
        pairs.push(("acento/ACCENT_BG".into(), ACCENT, ACCENT_BG));
        // Texto sobre los recesos donde de verdad se escribe.
        pairs.push(("TXT/G3".into(), TXT, G3));
        pairs.push(("TXT/G4".into(), TXT, G4));
        pairs.push(("MUT/G3".into(), MUT, G3));
        pairs.push(("atajo".into(), MUT, ACCENT_BG));
        pairs.push(("descripción".into(), DIM, G1));
        pairs.push(("selector".into(), TXT, ACCENT_BG_HOVER));
        pairs.push(("interruptor".into(), INK, ACCENT));
        let mut bad = Vec::new();
        for (name, fg, bg) in pairs {
            let r = ratio(fg, bg);
            if r < 4.5 {
                bad.push(format!("{name} = {r:.2}"));
            }
        }
        assert!(bad.is_empty(), "contraste bajo AA: {bad:?}");
    }

    /// DIM es solo para lo deshabilitado/decorativo (WCAG exime los componentes
    /// inactivos), pero aun así debe distinguirse del fondo: ≥3:1.
    #[test]
    fn dim_is_still_visible() {
        for (name, bg) in [("G0", G0), ("G1", G1), ("G2", G2), ("G3", G3), ("G4", G4)] {
            let r = ratio(DIM, bg);
            assert!(r >= 3.0, "DIM sobre {name} = {r:.2}");
        }
    }

    /// WCAG 1.4.11: el borde de un control se distingue del fondo (3:1).
    #[test]
    fn control_borders_meet_3_to_1() {
        for (name, bg) in [("G0", G0), ("G1", G1), ("G3", G3)] {
            let r = ratio(LINE, bg);
            assert!(r >= 3.0, "borde LINE sobre {name} = {r:.2} (<3:1)");
        }
        // Borde de selección sobre su propio relleno.
        let r = ratio(ACCENT_LINE, ACCENT_BG);
        assert!(r >= 3.0, "ACCENT_LINE sobre ACCENT_BG = {r:.2}");
    }

    /// Los bordes semánticos de cada tono deben separarse de su relleno, o el
    /// chip de estado se lee como una mancha.
    #[test]
    fn semantic_borders_meet_3_to_1() {
        for (name, line, bg) in [
            ("Ok", GRN_LINE, GRN_BG),
            ("Warn", AMB_LINE, AMB_BG),
            ("Danger", RED_LINE, RED_BG),
            ("Off", OFF_LINE, G0),
        ] {
            let r = ratio(line, bg);
            assert!(r >= 3.0, "borde {name} sobre su fondo = {r:.2}");
        }
    }

    /// Un control APAGADO no puede parecer un panel vacío: su borde tiene que
    /// leerse (≥3:1 sobre el fondo) y distinguirse del tono Quiet, que antes
    /// compartía borde y solo cambiaba el relleno (1.07:1, indistinguible).
    #[test]
    fn off_tone_is_visible_and_distinct() {
        let (off_bg, off_line, _) = Tone::Off.colors();
        let (quiet_bg, quiet_line, _) = Tone::Quiet.colors();
        assert!(ratio(off_line, off_bg) >= 3.0, "borde Off sobre su fondo");
        assert_ne!(
            off_line, quiet_line,
            "Off y Quiet no pueden compartir borde"
        );
        assert_ne!(off_bg, quiet_bg);
    }

    /// La alarma es texto blanco sobre rojo profundo. Con el tema oscuro INK es
    /// casi negro y se quedaría en 2.2:1: por eso existe ALARM_TXT.
    #[test]
    fn alarm_is_legible() {
        let r = ratio(ALARM_TXT, RED_DEEP);
        assert!(r >= 4.5, "ALARM_TXT sobre RED_DEEP = {r:.2}");
        assert!(
            ratio(INK, RED_DEEP) < 4.5,
            "si INK pasara, el token ALARM_TXT sobraría"
        );
    }

    #[test]
    fn grafito_uses_the_canonical_surfaces_and_readable_glass() {
        for (actual, rgb) in [
            (G0, [11, 15, 19]),
            (CHROME, [11, 16, 20]),
            (G1, [18, 24, 29]),
            (G3, [27, 35, 42]),
        ] {
            assert_eq!(actual.to_array()[..3], rgb);
        }
        let [r, g, b, a] = HUD_PANEL.to_array();
        let bright = Color32::from_rgb(r + (255 - a), g + (255 - a), b + (255 - a));
        for fg in [HUD_TXT, MUT, DIM, ICE, GRN, AMB, RED] {
            assert!(ratio(fg, bright) >= 4.5);
        }
        assert!(ratio(ICE_LINE, ICE_BG) >= 3.0);
    }

    /// Selección y aviso no pueden parecer el mismo color. Con el primer blanco
    /// saturado se confundían en FAUNA: un control elegido y uno en alerta.
    #[test]
    fn selection_and_warning_are_distinguishable() {
        let d = |a: Color32, b: Color32| {
            (a.r() as i32 - b.r() as i32).abs()
                + (a.g() as i32 - b.g() as i32).abs()
                + (a.b() as i32 - b.b() as i32).abs()
        };
        assert!(
            d(ACCENT, AMB) >= 120,
            "selección y aviso demasiado parecidos: {}",
            d(ACCENT, AMB)
        );
        assert!(d(RED, AMB) >= 60);
        assert!(ratio(AMB, AMB_BG_HOVER) >= 4.5);
        assert!(d(ACCENT_BG, AMB_BG) >= 10, "fondos de selección y aviso");
    }
}

#[cfg(test)]
mod motion {
    use super::*;

    #[test]
    fn tokens_keep_grafito_color_size_and_radius() {
        assert_eq!(G0.to_array()[..3], [11, 15, 19]);
        assert_eq!(G1.to_array()[..3], [18, 24, 29]);
        assert_eq!(TXT.to_array()[..3], [245, 247, 249]);
        assert_eq!(RADIUS_SM, 2);
        assert_eq!(RADIUS, component::BUTTON_RADIUS as u8);
        assert_eq!(RADIUS_PANEL, component::PANEL_RADIUS as u8);
        assert_eq!(
            [SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5, SPACE_6],
            [4.0, 8.0, 12.0, 16.0, 24.0, 32.0]
        );
        assert_eq!(TOUCH_MIN, component::TARGET_MIN_HEIGHT);
        assert_eq!(MOTION_SHIFT, SPACE_2);
        assert!((MOTION_FAST - 0.090).abs() < f32::EPSILON);
        assert!((MOTION_MENU - 0.120).abs() < f32::EPSILON);
        assert!((MOTION_SCALE_FROM - 0.98).abs() < f32::EPSILON);
        assert_eq!(motion_secs(true, MOTION_MENU), 0.0);
        assert_eq!(motion_secs(false, MOTION_FAST), MOTION_FAST);
    }

    #[test]
    fn reduced_motion_comes_from_the_setting_the_env_or_the_system() {
        assert!(!env_requests_reduced_motion(None));
        assert!(!env_requests_reduced_motion(Some("0")));
        assert!(!env_requests_reduced_motion(Some("false")));
        assert!(env_requests_reduced_motion(Some("1")));
        assert!(env_requests_reduced_motion(Some(" YES ")));
        assert!(!prefers_reduced_motion(false, None, false));
        assert!(prefers_reduced_motion(true, None, false));
        assert!(prefers_reduced_motion(false, Some("1"), false));
        assert!(prefers_reduced_motion(false, None, true));
    }

    #[test]
    fn reduced_motion_skips_the_duration_and_toasts_stay_put_when_critical() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("motion-duration");
        let run = |time: f64, on: bool, reduced: bool| {
            let mut value = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    predicted_dt: 1.0 / 60.0,
                    ..Default::default()
                },
                |ui| {
                    value = motion_bool(ui.ctx(), id, on, reduced, MOTION_MENU);
                },
            );
            output.textures_delta.clear();
            value
        };
        assert_eq!(run(0.0, false, false), 0.0);
        let moving = run(1.0 / 60.0, true, false);
        assert!(
            moving < 1.0,
            "sin reducirlo, 120 ms no caben en un frame: {moving}"
        );
        let id_off = egui::Id::unique("motion-reduced");
        let mut snapped = 0.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(0.0),
                predicted_dt: 1.0 / 60.0,
                ..Default::default()
            },
            |ui| {
                assert_eq!(motion_bool(ui.ctx(), id_off, false, true, MOTION_MENU), 0.0);
            },
        );
        output.textures_delta.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(5.0),
                predicted_dt: 1.0 / 60.0,
                ..Default::default()
            },
            |ui| {
                snapped = motion_bool(ui.ctx(), id_off, true, true, MOTION_MENU);
            },
        );
        output.textures_delta.clear();
        assert_eq!(snapped, 1.0, "el movimiento reducido anula la duración");
        assert_eq!(toast_motion(true, false, 0.0, 5.0), 1.0);
        assert_eq!(toast_motion(false, true, 0.0, 5.0), 1.0);
        assert!(toast_motion(false, false, 0.0, 5.0) < 1.0);
        assert_eq!(toast_motion(false, false, 1.0, 5.0), 1.0);
        assert!(toast_motion(false, false, 1.0, 0.0) < 1.0);
    }

    #[test]
    fn a_click_lands_while_the_menu_is_still_moving() {
        let ctx = egui::Context::default();
        install(&ctx);
        let id = egui::Id::unique("motion-click");
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 320.0));
        let button =
            egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(160.0, TOUCH_MIN));
        let frame = |time: f64, on: bool, events: Vec<egui::Event>| {
            let mut progress = 0.0;
            let mut clicked = false;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(area),
                    time: Some(time),
                    predicted_dt: 1.0 / 60.0,
                    events,
                    ..Default::default()
                },
                |ui| {
                    progress = motion_bool(ui.ctx(), id, on, false, MOTION_MENU);
                    let transform = menu_transform(area, progress);
                    ui.set_opacity(progress.clamp(0.05, 1.0));
                    ui.with_visual_transform(transform, |ui| {
                        if ui
                            .interact(button, ui.scope_id().with("cerrar"), egui::Sense::click())
                            .clicked()
                        {
                            clicked = true;
                        }
                    });
                },
            );
            output.textures_delta.clear();
            (progress, clicked)
        };
        let _ = frame(0.0, false, Vec::new());
        let (progress, _) = frame(1.0 / 60.0, true, Vec::new());
        assert!(
            progress < 1.0,
            "el botón se pulsa durante el fundido, no al terminar: {progress}"
        );
        let pos = button.center();
        let _ = frame(
            2.0 / 60.0,
            true,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let (progress, clicked) = frame(
            3.0 / 60.0,
            true,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(clicked, "el fundido no retrasa ni tapa el clic");
        assert!(progress < 1.0);
        assert_eq!(
            menu_transform(area, 1.0),
            egui::emath::TSTransform::IDENTITY
        );
        assert!((menu_transform(area, 0.0).scaling - MOTION_SCALE_FROM).abs() < 0.001);
    }
}
