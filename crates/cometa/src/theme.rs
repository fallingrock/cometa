//! Cometa. Grafito, selección blanca y color reservado al estado.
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
// Los avisos ya existentes conservan su icono y texto.
pub const AMB: Color32 = RED;
pub const AMB_BG: Color32 = RED_BG;
pub const AMB_LINE: Color32 = RED_LINE;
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
pub const AMB_BG_HOVER: Color32 = RED_BG_HOVER;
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
    v.selection.bg_fill = ACCENT_BG;
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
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
            (G0, [5, 6, 7]),
            (CHROME, [9, 11, 14]),
            (G1, [16, 19, 23]),
            (G3, [29, 32, 37]),
        ] {
            assert_eq!(actual.to_array()[..3], rgb);
        }
        let [r, g, b, a] = HUD_PANEL.to_array();
        let bright = Color32::from_rgb(r + (255 - a), g + (255 - a), b + (255 - a));
        for fg in [HUD_TXT, MUT, DIM, ICE, GRN, RED] {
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
        assert!(d(ACCENT_BG, AMB_BG) >= 10, "fondos de selección y aviso");
    }
}
