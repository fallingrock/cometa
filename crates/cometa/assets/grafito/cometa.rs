// Cometa · Grafito 2.0.0 · tokens.json.
// Colores RGBA sRGB sin premultiplicar y dimensiones en píxeles lógicos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub family: &'static str,
    pub size: f32,
    pub weight: u16,
    pub line_height: f32,
    pub tracking: f32,
}

pub mod color {
    pub const A_EDGE: [u8; 4] = [202, 147, 73, 255];
    pub const A_DARK: [u8; 4] = [48, 35, 20, 255];
    pub const AMBER: [u8; 4] = [255, 202, 125, 255];
    pub const BASE: [u8; 4] = [11, 15, 19, 255];
    pub const DECK: [u8; 4] = [11, 16, 20, 255];
    pub const PANEL: [u8; 4] = [18, 24, 29, 255];
    pub const CELL: [u8; 4] = [27, 35, 42, 255];
    pub const SEL: [u8; 4] = [39, 51, 61, 255];
    pub const ACTIVE: [u8; 4] = [51, 66, 79, 255];
    pub const HAIR: [u8; 4] = [46, 57, 66, 255];
    pub const RAISED: [u8; 4] = [117, 129, 140, 255];
    pub const EDGE: [u8; 4] = [136, 154, 168, 255];
    pub const TEXT: [u8; 4] = [245, 247, 249, 255];
    pub const MUT: [u8; 4] = [193, 204, 213, 255];
    pub const LOW: [u8; 4] = [166, 180, 191, 255];
    pub const WHITE: [u8; 4] = [255, 255, 255, 255];
    pub const INK: [u8; 4] = [10, 17, 22, 255];
    pub const MINT: [u8; 4] = [139, 226, 190, 255];
    pub const M_DARK: [u8; 4] = [16, 36, 31, 255];
    pub const M_EDGE: [u8; 4] = [73, 131, 103, 255];
    pub const ICE: [u8; 4] = [157, 220, 255, 255];
    pub const I_DARK: [u8; 4] = [21, 45, 62, 255];
    pub const I_EDGE: [u8; 4] = [97, 143, 176, 255];
    pub const RED: [u8; 4] = [255, 153, 141, 255];
    pub const R_DARK: [u8; 4] = [49, 25, 24, 255];
    pub const R_EDGE: [u8; 4] = [193, 100, 90, 255];
    pub const ALARM: [u8; 4] = [166, 48, 48, 255];
}

pub mod extra {
    pub const GLASS: [u8; 4] = [9, 15, 21, 242];
    pub const TRIM: [u8; 4] = [69, 82, 93, 255];
    pub const KEYLINE: [u8; 4] = [52, 66, 80, 255];
    pub const NAV_ACTIVE_EDGE: [u8; 4] = [74, 119, 149, 255];
    pub const AUTOPILOT_EDGE: [u8; 4] = [56, 91, 121, 255];
    pub const FLIGHT_SURFACE: [u8; 4] = [13, 25, 30, 255];
    pub const FLIGHT_EDGE: [u8; 4] = [49, 69, 79, 255];
    pub const RECORD_SURFACE: [u8; 4] = [36, 23, 25, 255];
    pub const RECORD_EDGE: [u8; 4] = [137, 67, 68, 255];
    pub const URGENT_EDGE: [u8; 4] = [223, 108, 103, 255];
    pub const ANGLE_TRACK: [u8; 4] = [65, 70, 79, 255];
    pub const STREAM_EDGE: [u8; 4] = [57, 93, 123, 255];
}

pub mod state {
    pub const AMBER_BG_HOVER: [u8; 4] = [73, 49, 21, 255];
    pub const RED_BG_HOVER: [u8; 4] = [62, 27, 29, 255];
    pub const RED_DEEP_HOVER: [u8; 4] = [182, 53, 53, 255];
    pub const RED_DEEP_PRESSED: [u8; 4] = [134, 35, 35, 255];
    pub const ENAIRE_AERO: [u8; 4] = [255, 129, 129, 255];
    pub const ENAIRE_URBANO: [u8; 4] = [255, 205, 95, 255];
    pub const ENAIRE_INFRA: [u8; 4] = [147, 197, 255, 255];
    pub const CANOPY: [u8; 4] = [25, 75, 60, 155];
}

pub mod role {
    pub const CANVAS: [u8; 4] = super::color::BASE;
    pub const CHROME: [u8; 4] = super::color::DECK;
    pub const SURFACE: [u8; 4] = super::color::PANEL;
    pub const CONTROL: [u8; 4] = super::color::CELL;
    pub const SELECTED: [u8; 4] = super::color::SEL;
    pub const SWITCH_OFF: [u8; 4] = super::color::ACTIVE;
    pub const SEPARATOR: [u8; 4] = super::color::HAIR;
    pub const CONTROL_EDGE: [u8; 4] = super::color::RAISED;
    pub const EMPHASIS_EDGE: [u8; 4] = super::color::EDGE;
    pub const TEXT: [u8; 4] = super::color::TEXT;
    pub const SECONDARY_TEXT: [u8; 4] = super::color::MUT;
    pub const QUIET_TEXT: [u8; 4] = super::color::LOW;
    pub const PRIMARY: [u8; 4] = super::color::WHITE;
    pub const ON_PRIMARY: [u8; 4] = super::color::INK;
    pub const FOCUS: [u8; 4] = super::color::WHITE;
    pub const FOCUS_LINK: [u8; 4] = super::color::ICE;
    pub const INFO: [u8; 4] = super::color::ICE;
    pub const INFO_SURFACE: [u8; 4] = super::color::I_DARK;
    pub const INFO_EDGE: [u8; 4] = super::color::I_EDGE;
    pub const SUCCESS: [u8; 4] = super::color::MINT;
    pub const SUCCESS_SURFACE: [u8; 4] = super::color::M_DARK;
    pub const SUCCESS_EDGE: [u8; 4] = super::color::M_EDGE;
    pub const WARNING: [u8; 4] = super::color::AMBER;
    pub const WARNING_SURFACE: [u8; 4] = super::color::A_DARK;
    pub const WARNING_EDGE: [u8; 4] = super::color::A_EDGE;
    pub const ERROR: [u8; 4] = super::color::RED;
    pub const ERROR_SURFACE: [u8; 4] = super::color::R_DARK;
    pub const ERROR_EDGE: [u8; 4] = super::color::R_EDGE;
    pub const URGENT: [u8; 4] = super::color::ALARM;
    pub const ON_URGENT: [u8; 4] = super::color::WHITE;
    pub const OVERLAY: [u8; 4] = super::extra::GLASS;
    pub const TRIM: [u8; 4] = super::extra::TRIM;
    pub const RECORD_SURFACE: [u8; 4] = super::extra::RECORD_SURFACE;
    pub const RECORD_MARK: [u8; 4] = super::color::RED;
    pub const NAV_ACTIVE: [u8; 4] = super::color::I_DARK;
    pub const NAV_ACTIVE_EDGE: [u8; 4] = super::extra::NAV_ACTIVE_EDGE;
    pub const NAV_ACTIVE_ICON: [u8; 4] = super::color::ICE;
    pub const STREAM_TEXT: [u8; 4] = super::color::ICE;
    pub const STREAM_SURFACE: [u8; 4] = super::color::I_DARK;
    pub const STREAM_EDGE: [u8; 4] = super::extra::STREAM_EDGE;
    pub const LIVE_TEXT: [u8; 4] = super::color::MINT;
    pub const LIVE_SURFACE: [u8; 4] = super::color::M_DARK;
    pub const LIVE_EDGE: [u8; 4] = super::color::M_EDGE;
}

pub mod typography {
    pub const UI: &str = "Inter";
    pub const DATA: &str = "Menlo";
    pub const TABULAR: bool = true;
    pub const DATA12_REGULAR: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 12.0,
        weight: 400,
        line_height: 15.0,
        tracking: 0.0,
    };
    pub const DATA13_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 13.0,
        weight: 700,
        line_height: 16.0,
        tracking: 0.0,
    };
    pub const DATA13_REGULAR: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 13.0,
        weight: 400,
        line_height: 16.0,
        tracking: 0.0,
    };
    pub const DATA14_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 14.0,
        weight: 700,
        line_height: 18.0,
        tracking: 0.0,
    };
    pub const DATA14_REGULAR: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 14.0,
        weight: 400,
        line_height: 18.0,
        tracking: 0.0,
    };
    pub const DATA15_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 15.0,
        weight: 700,
        line_height: 19.0,
        tracking: 0.0,
    };
    pub const DATA15_REGULAR: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 15.0,
        weight: 400,
        line_height: 19.0,
        tracking: 0.0,
    };
    pub const DATA16_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 16.0,
        weight: 700,
        line_height: 20.0,
        tracking: 0.0,
    };
    pub const DATA18_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 18.0,
        weight: 700,
        line_height: 23.0,
        tracking: 0.0,
    };
    pub const DATA20_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 20.0,
        weight: 700,
        line_height: 25.0,
        tracking: 0.0,
    };
    pub const DATA28_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 28.0,
        weight: 700,
        line_height: 35.0,
        tracking: -0.6,
    };
    pub const UI12_REGULAR: super::TextStyle = super::TextStyle {
        family: UI,
        size: 12.0,
        weight: 400,
        line_height: 15.0,
        tracking: 0.0,
    };
    pub const UI12_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 12.0,
        weight: 600,
        line_height: 15.0,
        tracking: 0.85,
    };
    pub const UI13_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 13.0,
        weight: 700,
        line_height: 16.0,
        tracking: 0.0,
    };
    pub const UI13_REGULAR: super::TextStyle = super::TextStyle {
        family: UI,
        size: 13.0,
        weight: 400,
        line_height: 16.0,
        tracking: 0.0,
    };
    pub const UI13_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 13.0,
        weight: 600,
        line_height: 16.0,
        tracking: 0.0,
    };
    pub const UI14_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 14.0,
        weight: 700,
        line_height: 18.0,
        tracking: 0.5,
    };
    pub const UI14_REGULAR: super::TextStyle = super::TextStyle {
        family: UI,
        size: 14.0,
        weight: 400,
        line_height: 18.0,
        tracking: 0.0,
    };
    pub const UI14_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 14.0,
        weight: 600,
        line_height: 18.0,
        tracking: 0.0,
    };
    pub const UI15_REGULAR: super::TextStyle = super::TextStyle {
        family: UI,
        size: 15.0,
        weight: 400,
        line_height: 19.0,
        tracking: 0.0,
    };
    pub const UI15_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 15.0,
        weight: 600,
        line_height: 19.0,
        tracking: 0.0,
    };
    pub const UI16_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 16.0,
        weight: 700,
        line_height: 20.0,
        tracking: 0.0,
    };
    pub const UI16_REGULAR: super::TextStyle = super::TextStyle {
        family: UI,
        size: 16.0,
        weight: 400,
        line_height: 20.0,
        tracking: 0.0,
    };
    pub const UI16_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 16.0,
        weight: 600,
        line_height: 20.0,
        tracking: 0.0,
    };
    pub const UI18_REGULAR: super::TextStyle = super::TextStyle {
        family: UI,
        size: 18.0,
        weight: 400,
        line_height: 23.0,
        tracking: 0.0,
    };
    pub const UI18_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 18.0,
        weight: 600,
        line_height: 23.0,
        tracking: 0.0,
    };
    pub const UI24_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 24.0,
        weight: 600,
        line_height: 30.0,
        tracking: -0.48,
    };
    pub const UI28_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 28.0,
        weight: 600,
        line_height: 35.0,
        tracking: -0.56,
    };
    pub const UI30_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 30.0,
        weight: 600,
        line_height: 38.0,
        tracking: -0.6,
    };
    pub const UI32_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 32.0,
        weight: 600,
        line_height: 40.0,
        tracking: -0.7,
    };
    pub const UI36_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 36.0,
        weight: 600,
        line_height: 45.0,
        tracking: -0.72,
    };
    pub const DATA22_BOLD: super::TextStyle = super::TextStyle {
        family: DATA,
        size: 22.0,
        weight: 700,
        line_height: 28.0,
        tracking: -0.6,
    };
    pub const UI29_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 29.0,
        weight: 600,
        line_height: 36.0,
        tracking: -0.58,
    };
    pub const UI17_SEMI_BOLD: super::TextStyle = super::TextStyle {
        family: UI,
        size: 17.0,
        weight: 600,
        line_height: 21.0,
        tracking: 0.0,
    };
}

pub mod layout {
    pub const STANDARD_WIDTH: f32 = 1280.0;
    pub const STANDARD_HEIGHT: f32 = 800.0;
    pub const STANDARD_RAIL: f32 = 148.0;
    pub const STANDARD_HEADER: f32 = 66.0;
    pub const STANDARD_FOOTER: f32 = 94.0;
    pub const STANDARD_IMAGE_WIDTH: f32 = 984.0;
    pub const STANDARD_IMAGE_HEIGHT: f32 = 640.0;
    pub const STANDARD_RAIL_INSET: f32 = 12.0;
    pub const STANDARD_FLIGHT_ACTION_HEIGHT: f32 = 72.0;
    pub const STANDARD_FLIGHT_ACTION_GAP: f32 = 10.0;
    pub const STANDARD_HEADER_MARK_HEIGHT: f32 = 19.0;
    pub const STANDARD_AUTOPILOT_WIDTH: f32 = 166.0;
    pub const STANDARD_READOUT_SIZE: f32 = 28.0;
    pub const STANDARD_CAMERA_ACTION_HEIGHT: f32 = 72.0;
    pub const STANDARD_STREAM_ACTION_HEIGHT: f32 = 72.0;
    pub const COMPACT_WIDTH: f32 = 960.0;
    pub const COMPACT_HEIGHT: f32 = 600.0;
    pub const COMPACT_RAIL: f32 = 132.0;
    pub const COMPACT_HEADER: f32 = 66.0;
    pub const COMPACT_FOOTER: f32 = 78.0;
    pub const COMPACT_IMAGE_WIDTH: f32 = 696.0;
    pub const COMPACT_IMAGE_HEIGHT: f32 = 456.0;
    pub const COMPACT_RAIL_INSET: f32 = 12.0;
    pub const COMPACT_FLIGHT_ACTION_HEIGHT: f32 = 48.0;
    pub const COMPACT_FLIGHT_ACTION_GAP: f32 = 8.0;
    pub const COMPACT_HEADER_MARK_HEIGHT: f32 = 17.0;
    pub const COMPACT_AUTOPILOT_WIDTH: f32 = 126.0;
    pub const COMPACT_READOUT_SIZE: f32 = 22.0;
    pub const COMPACT_CAMERA_ACTION_HEIGHT: f32 = 52.0;
    pub const COMPACT_STREAM_ACTION_HEIGHT: f32 = 48.0;
    pub const MENU_WIDTH: f32 = 1280.0;
    pub const MENU_HEIGHT: f32 = 800.0;
    pub const MENU_SIDEBAR: f32 = 218.0;
    pub const MENU_TABS: f32 = 72.0;
    pub const MENU_FOOTER: f32 = 76.0;
    pub const MENU_GUTTER: f32 = 32.0;
    pub const MENU_CONTENT_WIDTH: f32 = 998.0;
    pub const MENU_TAB_UNDERLINE: f32 = 3.0;
    pub const MENU_NAV_INSET: f32 = 12.0;
    pub const MENU_NAV_ROW_WIDTH: f32 = 193.0;
    pub const MENU_NAV_ROW_HEIGHT: f32 = 49.0;
    pub const AUTOPILOT_COLUMN_WIDTH: f32 = 490.0;
    pub const AUTOPILOT_GAP: f32 = 18.0;
    pub const AUTOPILOT_INSET: f32 = 24.0;
    pub const AUTOPILOT_FIELD_WIDTH: f32 = 442.0;
    pub const AUTOPILOT_ACTIONS_HEIGHT: f32 = 48.0;
    pub const HUD_INSET: f32 = 16.0;
    pub const HUD_PLATE_WIDTH: f32 = 136.0;
    pub const HUD_PLATE_HEIGHT: f32 = 48.0;
    pub const HUD_COMPASS_WIDTH: f32 = 396.0;
    pub const HUD_COMPASS_COMPACT_WIDTH: f32 = 308.0;
    pub const STREAM_PANEL_HEIGHT: f32 = 438.0;
    pub const STREAM_COLUMN_WIDTH: f32 = 490.0;
    pub const STREAM_GAP: f32 = 18.0;
    pub const STREAM_INSET: f32 = 24.0;
    pub const STREAM_FIELD_WIDTH: f32 = 442.0;
    pub const STREAM_FIELD_HEIGHT: f32 = 46.0;
    pub const STREAM_HALF_FIELD_WIDTH: f32 = 213.0;
    pub const STREAM_HALF_FIELD_GAP: f32 = 16.0;
    pub const STREAM_ACTIONS_HEIGHT: f32 = 48.0;
    pub const STREAM_PREVIEW_COLUMN_WIDTH: f32 = 588.0;
    pub const STREAM_SUMMARY_COLUMN_WIDTH: f32 = 392.0;
    pub const STREAM_PREVIEW_WIDTH: f32 = 586.0;
    pub const STREAM_PREVIEW_HEIGHT: f32 = 330.0;
    pub const STREAM_LIVE_PLATE_WIDTH: f32 = 136.0;
    pub const STREAM_LIVE_PLATE_HEIGHT: f32 = 44.0;
    pub const STREAM_SETUP_PREVIEW_WIDTH: f32 = 488.0;
    pub const STREAM_SETUP_PREVIEW_HEIGHT: f32 = 198.0;
}

pub mod component {
    pub const TARGET_MIN_WIDTH: f32 = 44.0;
    pub const TARGET_MIN_HEIGHT: f32 = 44.0;
    pub const FOCUS_WIDTH: f32 = 3.0;
    pub const FOCUS_GAP: f32 = 3.0;
    pub const BUTTON_HEIGHT: f32 = 44.0;
    pub const BUTTON_RADIUS: f32 = 8.0;
    pub const BUTTON_LABEL_SIZE: f32 = 14.0;
    pub const BUTTON_ICON_SIZE: f32 = 19.0;
    pub const BUTTON_ICON_GAP: f32 = 10.0;
    pub const BUTTON_OUTLINE: f32 = 1.0;
    pub const ICON_BUTTON_SIZE: f32 = 44.0;
    pub const ICON_BUTTON_ICON_SIZE: f32 = 21.0;
    pub const ICON_BUTTON_RADIUS: f32 = 8.0;
    pub const FIELD_HEIGHT: f32 = 44.0;
    pub const FIELD_RADIUS: f32 = 7.0;
    pub const FIELD_INSET: f32 = 14.0;
    pub const FIELD_TEXT_SIZE: f32 = 15.0;
    pub const FIELD_ICON_SIZE: f32 = 18.0;
    pub const FIELD_TRAILING_ICON_SIZE: f32 = 17.0;
    pub const SEGMENT_HEIGHT: f32 = 46.0;
    pub const SEGMENT_RADIUS: f32 = 8.0;
    pub const SEGMENT_INSET: f32 = 4.0;
    pub const SEGMENT_CHOICE_RADIUS: f32 = 5.0;
    pub const TOGGLE_TRACK_WIDTH: f32 = 44.0;
    pub const TOGGLE_TRACK_HEIGHT: f32 = 25.0;
    pub const TOGGLE_RADIUS: f32 = 13.0;
    pub const TOGGLE_THUMB_SIZE: f32 = 17.0;
    pub const TOGGLE_INSET: f32 = 4.0;
    pub const BADGE_HEIGHT: f32 = 30.0;
    pub const BADGE_RADIUS: f32 = 7.0;
    pub const BADGE_LABEL_SIZE: f32 = 13.0;
    pub const BADGE_ICON_SIZE: f32 = 16.0;
    pub const PANEL_RADIUS: f32 = 10.0;
    pub const PANEL_OUTLINE: f32 = 1.0;
    pub const KEY_WIDTH: f32 = 28.0;
    pub const KEY_HEIGHT: f32 = 23.0;
    pub const KEY_RADIUS: f32 = 5.0;
    pub const KEY_LABEL_SIZE: f32 = 12.0;
    pub const RAIL_ACTION_RADIUS: f32 = 9.0;
    pub const RAIL_ACTION_OUTLINE: f32 = 1.0;
    pub const MODAL_WIDTH: f32 = 590.0;
    pub const MODAL_HEIGHT: f32 = 380.0;
    pub const MODAL_RADIUS: f32 = 14.0;
    pub const GESTURE_HOLD_MS: u64 = 1000;
}

pub mod viewer {
    pub const UI: &str = "Geist";
    pub const DATA: &str = "Geist Mono";
    pub mod color {
    pub const A_EDGE: [u8; 4] = [202, 147, 73, 255];
    pub const A_DARK: [u8; 4] = [48, 35, 20, 255];
    pub const AMBER: [u8; 4] = [255, 202, 125, 255];
        pub const G0: [u8; 4] = [5, 6, 7, 255];
        pub const G1: [u8; 4] = [16, 17, 20, 255];
        pub const G2: [u8; 4] = [50, 55, 61, 255];
        pub const G3: [u8; 4] = [27, 29, 33, 255];
        pub const G4: [u8; 4] = [41, 45, 51, 255];
        pub const LINE: [u8; 4] = [120, 127, 135, 255];
        pub const TEXT: [u8; 4] = [245, 247, 249, 255];
        pub const MUTED: [u8; 4] = [198, 203, 211, 255];
        pub const DIM: [u8; 4] = [165, 173, 185, 255];
        pub const INK: [u8; 4] = [10, 17, 22, 255];
        pub const SEL: [u8; 4] = [39, 51, 61, 255];
        pub const FOCUS: [u8; 4] = [255, 255, 255, 255];
        pub const ICE: [u8; 4] = [157, 220, 255, 255];
        pub const ICE_BASE: [u8; 4] = [16, 35, 55, 255];
        pub const BAR_BASE: [u8; 4] = [11, 12, 14, 255];
    }
    pub const BAR_MOBILE_MAX: f32 = 710.0;
    pub const BAR_SMALL_MAX: f32 = 460.0;
    pub const BAR_BUTTON_RADIUS: f32 = 4.0;
    pub const BAR_PICKER_RADIUS: f32 = 6.0;
    pub const BAR_LINK_FOCUS_WIDTH: f32 = 2.0;
    pub const EDITOR_FOCUS_WIDTH: f32 = 3.0;
    pub const EDITOR_FOCUS_GAP: f32 = 2.0;
    pub const EDITOR_ACTION_HEIGHT: f32 = 48.0;
    pub const EDITOR_DIALOG_MOBILE_MAX: f32 = 560.0;
    pub const EDITOR_DIALOG_SHORT_MAX: f32 = 460.0;
}
