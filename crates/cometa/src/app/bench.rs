//! The page of the USB bench: what the flight controller says, its tests and its report. Cometa only reads.
use super::*;
use crate::bridge::{Answer, Args, Zone};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[],
    command,
    #[cfg(test)]
    scenes: Vec::new,
};

fn command(_app: &mut CometaApp, _ctx: &egui::Context, _name: &str, _args: &Args) -> Answer {
    Ok(None)
}
