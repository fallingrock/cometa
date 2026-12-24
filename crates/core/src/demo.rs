//! Modo demo: HUD completo con una sesión simulada, sin dron ni Wi-Fi ni Bluetooth.
//! Port de `ally_neo/demo.py`. La UI abre el mismo camino de vídeo con frames sintéticos.

use crate::flight::{decode_battery, decode_gimbal, decode_home_point, decode_osd, LinkState};
use crate::session::{Snapshot, Stage};
use crate::video::RgbFrame;

/// Take-off point of the demo (lat, lon): a clearing beside a dirt track in a dehesa
/// north of Madrid, in the middle of the aerial photo under the simulator.
pub const HOME: [f64; 2] = [40.62365, -3.63916];
/// Where the demo drone starts: about 48 m south-south-east of home.
pub const START: [f64; 2] = [HOME[0] - 0.0004, HOME[1] + 0.0002];

/// Snapshot de la sesión simulada (mismos valores que la demo del original).
pub fn demo_snapshot() -> Snapshot {
    let mut osd_payload = [0u8; 39];
    osd_payload[0..8].copy_from_slice(&START[1].to_le_bytes());
    osd_payload[8..16].copy_from_slice(&START[0].to_le_bytes());
    osd_payload[16..18].copy_from_slice(&124i16.to_le_bytes()); // 12.4 m
    osd_payload[18..20].copy_from_slice(&0i16.to_le_bytes()); // vgx 0 (hover)
    osd_payload[20..22].copy_from_slice(&0i16.to_le_bytes()); // vgy 0
    osd_payload[22..24].copy_from_slice(&0i16.to_le_bytes()); // vgz 0
    osd_payload[24..26].copy_from_slice(&0i16.to_le_bytes()); // pitch 0
    osd_payload[26..28].copy_from_slice(&0i16.to_le_bytes()); // roll 0
    osd_payload[28..30].copy_from_slice(&2750i16.to_le_bytes()); // yaw 275.0
    osd_payload[30] = 0x01; // Atti
    osd_payload[32..36].copy_from_slice(&0x0000_8008u32.to_le_bytes()); // motor_on + gps_used
    osd_payload[36] = 14; // sats
    let osd = decode_osd(&osd_payload);

    let mut batt_payload = [0u8; 21];
    batt_payload[1..5].copy_from_slice(&7650u32.to_le_bytes());
    batt_payload[19] = 2;
    batt_payload[20] = 100;
    let batt = decode_battery(&batt_payload);

    let mut gimbal_payload = [0u8; 6];
    gimbal_payload[0..2].copy_from_slice(&(-180i16).to_le_bytes());
    let gimbal = decode_gimbal(&gimbal_payload);

    let mut home_payload = [0u8; 24];
    home_payload[0..8].copy_from_slice(&HOME[1].to_le_bytes());
    home_payload[8..16].copy_from_slice(&HOME[0].to_le_bytes());
    home_payload[20..22].copy_from_slice(&0x0001u16.to_le_bytes());
    let home = decode_home_point(&home_payload);

    Snapshot {
        stage: Stage::Live,
        method: "ble".into(),
        status_text: "Con vídeo".into(),
        serial_hex: "1581f7f8248001234567".into(),
        authority: Some(LinkState::Granted),
        osd,
        batt,
        gimbal,
        home,
        video_synced: true,
        gps_streak_s: 12,
        video_packets: 1200,
        video_kept: 300,
        video_decoded: 298,
        pad_connected: true,
        gain: 0.60,
        last_sticks: crate::flight::NEUTRAL_STICKS,
        speed_ms: Some(0.0),
        vspeed_ms: Some(0.0),
        dist_home_m: Some(48.0),
        heading_deg: Some(275.0),
        flight_time_s: Some(0.0),
        link_age_s: Some(0.012),
        session_age_s: Some(0.0),
        osd_age_s: Some(0.012),
        battery_age_s: Some(0.012),
        tx_packets: 900,
        rx_packets: 1500,
        recording: false,
        ..Default::default()
    }
}

/// Frame sintético RGB24 en degradado (como el de la demo original).
pub fn gradient_frame(w: u32, h: u32) -> RgbFrame {
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 3) as usize;
            rgb[i] = (x * 255 / w.max(1)) as u8;
            rgb[i + 1] = (y * 255 / h.max(1)) as u8;
            rgb[i + 2] = 90;
        }
    }
    RgbFrame {
        rgb: rgb.into(),
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_snapshot_is_a_stable_hover() {
        let s = demo_snapshot();
        assert_eq!(s.stage, Stage::Live);
        assert!(s.control_ready());
        assert_eq!(s.osd.as_ref().unwrap().sats, 14);
        assert!((s.osd.as_ref().unwrap().height_m - 12.4).abs() < 1e-9);
        // Arranque limpio: batería llena, reloj a cero y sin velocidad residual.
        assert_eq!(s.batt.unwrap().soc, 100);
        assert_eq!(s.flight_time_s, Some(0.0));
        assert_eq!(s.speed_ms, Some(0.0));
        assert_eq!(s.vspeed_ms, Some(0.0));
        assert_eq!(s.last_sticks, crate::flight::NEUTRAL_STICKS);
        assert!(!s.recording);
        assert!(s.home.unwrap().homepoint_set);
        assert!((s.dist_home_m.unwrap() - 48.0).abs() < 5.0);
    }

    #[test]
    fn gradient_frame_layout() {
        let f = gradient_frame(64, 32);
        assert_eq!(f.rgb.len(), 64 * 32 * 3);
        assert_eq!(f.rgb[2], 90);
        assert_eq!(f.rgb[0], 0);
        let last = ((31 * 64 + 63) * 3) as usize;
        assert_eq!(f.rgb[last], 251);
        assert_eq!(f.rgb[last + 1], 247);
    }
}
