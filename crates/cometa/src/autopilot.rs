//! What a practice exercise can start from. Nothing here reaches a flight
//! driver: an exercise only ever moves the simulator.
use cometa_core::demo_guide::{SearchArea, Task};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Observation {
    NeedsModel,
    Off,
    NoFrame,
    Waiting,
    Error,
    Live(usize),
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Offline,
    // Only the application can establish this from an existing in-memory demo.
    Simulator {
        recorded: bool,
        start: [f64; 2],
        rotation: f64,
    },
    Connected {
        frame: bool,
        vision: Observation,
        position: bool,
    },
    Blocked(&'static str),
}

/// The exercise the pilot is preparing.
#[derive(Default)]
pub struct Autopilot {
    pub(crate) task: Task,
    pub(crate) area: SearchArea,
}
