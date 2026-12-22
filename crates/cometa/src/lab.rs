//! Passive USB inventory: what is plugged in. Only the controls of the connection page open devices.
use crate::{app::CometaApp, devices::DeviceKind};
use cometa_core::session::Stage;

pub fn radio(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    !flight_controller(label)
        && ["elrs", "expresslrs", "crsf", "micro tx"]
            .iter()
            .any(|key| l.contains(key))
}
pub fn flight_controller(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    [
        "betaflight",
        "flight controller",
        "stm32 virtual com",
        "inav",
    ]
    .iter()
    .any(|key| l.contains(key))
        || cometa_core::ports::FC_VCP
            .iter()
            .any(|(vid, pid)| l.contains(&format!("{vid:04x}:{pid:04x}")))
}

pub fn discover(app: &mut CometaApp) {
    let idle = app.demo.is_none()
        && matches!(
            app.snapshot.stage,
            Stage::Idle | Stage::Error | Stage::Disconnected
        );
    let showing = app.on_connect_page();
    if !showing || app.connect_brand != "betafpv" || app.demo.is_some() || app.capture.is_some() {
        app.capture_devices.cancel_auto_open();
    }
    app.crsf_ports.discover(
        DeviceKind::Serial,
        idle && (cfg!(windows) || showing),
        if showing { 1 } else { 4 },
    );
    // On macOS listing devices launches the FFmpeg CLI. Only do this on demand.
    app.capture_devices.discover(
        DeviceKind::Video,
        app.capture.is_none()
            && ((idle && (cfg!(windows) || (showing && matches!(app.connect_brand.as_str(), "" | "betafpv"))))
                // Windows: ELRS may already be live when the dongle is plugged in.
                || (cfg!(windows) && showing)),
        4,
    );
}
