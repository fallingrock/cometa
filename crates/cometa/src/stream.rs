//! Local video-output rehearsal. The simulator path has no socket, encoder or
//! saved settings. A loopback publisher starts only after `arm_loopback` with
//! the pilot's consent, and only toward 127.0.0.1. Recording stays independent.
use std::time::{Duration, Instant};

/// Lines of the picture and bits per second (in kb/s) the pilot may choose.
const SIZES: [(u32, u32); 3] = [(1920, 1080), (1280, 720), (854, 480)];
pub(crate) const RATES: [u32; 4] = [6000, 4000, 2500, 1500];
/// Where a program such as OBS listens by default.
pub(crate) const RECEIVER: &str = "rtmp://127.0.0.1:1935/live";

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    #[default]
    Edit,
    Ready,
    Failed(&'static str),
    Live,
    Interrupted,
    Confirm {
        interrupted: bool,
    },
    Finished,
}

// Intentionally neither Debug, Clone nor Serialize. These two fields never enter
// any app settings, history or formatted message, including validation errors.
struct Destination {
    server: String,
    key: String,
}

impl Destination {
    fn key_step(&self) -> Step {
        if !cometa_core::emit::valid_key(&self.key) {
            return Step::Failed(
                "La clave tiene entre 4 y 128 letras, números o signos, sin espacios ni tildes.",
            );
        }
        Step::Ready
    }
}

/// How long the current directo has been going, cuts left out.
#[derive(Default)]
struct Clock {
    elapsed: Duration,
    since: Option<Instant>,
}

impl Clock {
    fn run(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    fn stop(&mut self, now: Instant) {
        if let Some(start) = self.since.take() {
            self.elapsed += now.saturating_duration_since(start);
        }
    }

    fn read(&self, now: Instant) -> Duration {
        self.elapsed
            + self
                .since
                .map_or(Duration::ZERO, |at| now.saturating_duration_since(at))
    }
}

#[derive(Default)]
pub struct Stream {
    step: Step,
    destination: Option<Destination>,
    /// The picture carries the flight data.
    pub(crate) overlay: bool,
    pub(crate) size: usize,
    pub(crate) rate: usize,
    cuts: u32,
    clock: Clock,
    emit: Option<cometa_core::emit::Handle>,
    in_flight: bool,
}

impl Stream {
    #[cfg(test)]
    pub(crate) fn asking_to_stop() -> Self {
        Self {
            step: Step::Confirm { interrupted: false },
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn at(step: Step) -> Self {
        Self {
            step,
            ..Default::default()
        }
    }

    pub(crate) fn step(&self) -> Step {
        self.step
    }

    pub(crate) fn server(&self) -> Option<&str> {
        self.destination.as_ref().map(|d| d.server.as_str())
    }

    /// The key itself never leaves this file.
    pub(crate) fn has_key(&self) -> bool {
        self.destination.as_ref().is_some_and(|d| !d.key.is_empty())
    }

    pub(crate) fn cuts(&self) -> u32 {
        self.cuts
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.clock.read(Instant::now())
    }

    /// A publisher is running: this is not a rehearsal.
    pub(crate) fn publishing(&self) -> bool {
        self.emit.is_some()
    }

    pub fn live(&self) -> bool {
        matches!(self.step, Step::Live | Step::Confirm { interrupted: false })
    }

    pub fn interrupted(&self) -> bool {
        matches!(
            self.step,
            Step::Interrupted | Step::Confirm { interrupted: true }
        )
    }

    pub fn confirming(&self) -> bool {
        matches!(self.step, Step::Confirm { .. })
    }

    pub fn cancel_confirmation(&mut self) {
        if self.confirming() {
            self.confirm(false);
        }
    }

    /// Every turn. In flight nothing is published; a publisher that gave up says
    /// why, and a rehearsal ends with the simulator.
    pub(crate) fn tick(&mut self, demo: bool, in_flight: bool) {
        self.in_flight = in_flight;
        let phase = self.emit_phase();
        if self.publishing() && in_flight {
            self.end(Step::Failed(
                "En vuelo no se emite. Aterriza para volver a empezar.",
            ));
        } else if matches!(phase, Some(cometa_core::emit::Phase::Error)) {
            self.end(Step::Failed(
                "No se pudo conectar con el programa que recibe. Ábrelo y comprueba la dirección.",
            ));
        } else if matches!(phase, Some(cometa_core::emit::Phase::Finished)) {
            self.end(Step::Finished);
        } else if !demo && !self.publishing() && (self.live() || self.interrupted()) {
            *self = Self::default();
        }
    }

    fn end(&mut self, step: Step) {
        self.disarm_emit();
        self.clock.stop(Instant::now());
        self.step = step;
    }

    /// Takes the destination as written and says whether it could be used. An
    /// empty key keeps the one already typed; the rehearsal can do without one.
    pub(crate) fn review(&mut self, server: &str, key: &str, demo: bool) {
        if self.live() || self.interrupted() {
            return;
        }
        let kept = self.destination.take().map(|d| d.key).unwrap_or_default();
        let key = match key.trim() {
            "" if !kept.is_empty() => kept,
            "" if demo => "cometa-demo".into(),
            typed => typed.to_owned(),
        };
        let dest = Destination {
            server: server.trim().to_owned(),
            key,
        };
        self.step = match cometa_core::emit::vet_endpoint(&dest.server) {
            Ok(endpoint) if endpoint.protocol == cometa_core::emit::Protocol::Rtmp => {
                dest.key_step()
            }
            _ => Step::Failed(
                "Solo se puede emitir a un programa de este equipo, como rtmp://127.0.0.1:1935/live.",
            ),
        };
        self.destination = Some(dest);
    }

    /// Back to the form, with what was written.
    pub(crate) fn edit(&mut self) {
        if !self.live() && !self.interrupted() {
            self.step = Step::Edit;
        }
    }

    /// The press that starts: it is the consent to publish.
    pub(crate) fn begin(&mut self, demo: bool) {
        if demo {
            self.start(true, Instant::now());
        } else if self.step == Step::Ready {
            self.arm_from_destination();
        }
    }

    /// Arms a real RTMP publish to 127.0.0.1. Refuses without consent and never
    /// opens a socket for the simulator rehearsal.
    pub fn arm_loopback(
        &mut self,
        consent: bool,
        port: u16,
        app: &str,
        key: &str,
    ) -> Result<(), &'static str> {
        if self.in_flight {
            return Err("in_flight");
        }
        let url = format!("rtmp://127.0.0.1:{port}/{app}");
        let mut req =
            cometa_core::emit::Request::try_url(&url, key, consent).map_err(|e| e.code())?;
        (req.width, req.height) = SIZES[self.size.min(2)];
        req.fps = 30;
        req.bitrate_kbps = RATES[self.rate.min(3)];
        req.hud = self.overlay;
        let handle = cometa_core::emit::Handle::start(req).map_err(|e| e.code())?;
        self.disarm_emit();
        self.emit = Some(handle);
        Ok(())
    }

    pub fn submit_rgb(&mut self, rgb: &[u8], width: u32, height: u32) {
        if let Some(emit) = &self.emit {
            emit.push_rgb(rgb, width, height);
        }
    }

    pub fn emit_phase(&self) -> Option<cometa_core::emit::Phase> {
        self.emit.as_ref().map(|emit| emit.phase())
    }

    pub(crate) fn engine(&self) -> Option<cometa_core::emit::Engine> {
        self.emit.as_ref().map(|emit| emit.engine())
    }

    pub fn emit_metrics(&self) -> Option<cometa_core::emit::Metrics> {
        self.emit.as_ref().map(|emit| emit.metrics())
    }

    pub fn disarm_emit(&mut self) {
        if let Some(emit) = self.emit.take() {
            emit.cancel();
        }
    }

    /// Leaving the page stops a real publisher and forgets what was typed; a
    /// rehearsal goes on, and the cockpit says so. Returns whether it stopped one.
    pub fn leave(&mut self) -> bool {
        let stopped = self.publishing();
        self.destination = None;
        if stopped {
            cometa_core::logbuf::info("stream", "publisher_left");
            self.end(Step::Edit);
            self.clock = Clock::default();
        } else if !self.live() && !self.interrupted() {
            self.step = Step::Edit;
        } else {
            self.step = if self.live() {
                Step::Live
            } else {
                Step::Interrupted
            };
        }
        stopped
    }

    fn start(&mut self, demo: bool, now: Instant) {
        cometa_core::logbuf::info("stream", &format!("rehearsal_started demo={demo}"));
        if !demo || !matches!(self.step, Step::Ready | Step::Interrupted) {
            return;
        }
        if self.step == Step::Ready {
            self.clock = Clock::default();
            self.cuts = 0;
        }
        self.destination = None;
        self.clock.run(now);
        self.step = Step::Live;
    }

    /// Rehearses a lost connection.
    pub(crate) fn interrupt(&mut self, now: Instant) {
        if self.step != Step::Live || self.publishing() {
            return;
        }
        self.clock.stop(now);
        self.cuts = self.cuts.saturating_add(1);
        self.step = Step::Interrupted;
    }

    /// Asks to stop: only the answer to the question ends it.
    pub(crate) fn ask_stop(&mut self) {
        if matches!(self.step, Step::Live | Step::Interrupted) {
            self.step = Step::Confirm {
                interrupted: self.step == Step::Interrupted,
            };
        }
    }

    pub(crate) fn confirm(&mut self, end: bool) {
        if let Step::Confirm { interrupted } = self.step {
            if end {
                self.destination = None;
                self.end(Step::Finished);
            } else if interrupted {
                self.step = Step::Interrupted;
            } else {
                self.step = Step::Live;
            }
        }
    }

    fn arm_from_destination(&mut self) {
        if self.in_flight {
            self.step = Step::Failed("En vuelo no se emite. Aterriza para volver a empezar.");
            return;
        }
        let Some(dest) = self.destination.as_mut() else {
            return;
        };
        // The key leaves memory here, whether or not the emitter takes it.
        let mut key = std::mem::take(&mut dest.key).into_bytes();
        let armed = cometa_core::emit::vet_endpoint(&dest.server)
            .map_err(|e| e.code())
            .and_then(|endpoint| {
                let key = std::str::from_utf8(&key).unwrap_or_default();
                self.arm_loopback(true, endpoint.port, &endpoint.app, key)
            });
        key.fill(0);
        match armed {
            Ok(()) => {
                self.clock = Clock::default();
                self.clock.run(Instant::now());
                self.cuts = 0;
                self.step = Step::Live;
            }
            Err(_) => {
                self.step = Step::Failed("No se pudo preparar la emisión. Revisa los datos.");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same with a drone and in the simulator.
    #[test]
    fn only_this_computer_and_a_separate_key_pass_the_review() {
        for demo in [false, true] {
            let review = |server: &str, key: &str| {
                let mut stream = Stream::default();
                stream.review(server, key, demo);
                stream.step
            };
            assert!(review(RECEIVER, "test-key") == Step::Ready);
            assert!((review(RECEIVER, "") == Step::Ready) == demo);
            for server in [
                "rtmps://127.0.0.1/live",
                "rtmp://stream.example/live",
                "rtmp://127.0.0.1:1935/live?key=sample",
                "rtmp://username:secret@127.0.0.1/live",
                "",
            ] {
                assert!(
                    matches!(review(server, "test-key"), Step::Failed(_)),
                    "{server}"
                );
            }
        }
    }

    #[test]
    fn start_requires_a_review_and_simulator_and_never_resurrects_inputs() {
        let now = Instant::now();
        let mut stream = Stream {
            destination: Some(Destination {
                server: RECEIVER.into(),
                key: "test-key".into(),
            }),
            ..Default::default()
        };
        stream.start(true, now);
        assert!(!stream.live());
        stream.step = Step::Ready;
        stream.start(false, now);
        assert!(!stream.live());
        stream.start(true, now);
        assert!(stream.live() && stream.destination.is_none());
        stream.leave();
        assert!(stream.live());
        stream.interrupt(now + Duration::from_secs(8));
        stream.leave();
        assert!(stream.interrupted());
        stream.start(true, now + Duration::from_secs(90));
        stream.interrupt(now + Duration::from_secs(92));
        assert_eq!(stream.cuts, 2);
        assert_eq!(stream.clock.elapsed, Duration::from_secs(10));
        stream.step = Step::Confirm { interrupted: true };
        assert!(stream.confirming());
        stream.cancel_confirmation();
        assert!(stream.interrupted() && !stream.confirming());
        stream.step = Step::Confirm { interrupted: true };
        stream.confirm(true);
        assert!(!stream.live() && !stream.interrupted());
    }

    #[test]
    fn loopback_without_consent_stays_on_the_rehearsal() {
        let mut stream = Stream::default();
        let err = stream.arm_loopback(false, 1935, "live", "pilot-secret-value");
        assert_eq!(err, Err("needs_consent"));
        assert!(stream.emit_phase().is_none());
        assert!(!stream.live());
        stream.submit_rgb(&[], 0, 0);
    }

    #[test]
    fn flight_blocks_loopback_publishing() {
        let mut stream = Stream::default();
        stream.tick(false, true);
        let err = stream.arm_loopback(true, 1935, "live", "pilot-secret-value");
        assert_eq!(err, Err("in_flight"));
        assert!(stream.emit_phase().is_none());
        stream.tick(false, false);
        assert!(stream
            .arm_loopback(false, 1935, "live", "pilot-secret-value")
            .is_err());
    }

    #[test]
    fn a_typed_key_is_kept_between_reviews_and_gone_once_armed() {
        let mut stream = Stream::default();
        stream.review(RECEIVER, "typed-secret", false);
        assert_eq!(stream.step(), Step::Ready);
        stream.edit();
        stream.review("rtmp://127.0.0.1:1940/app", "", false);
        assert!(stream.has_key() && stream.step() == Step::Ready);
        stream.begin(false);
        assert!(stream.live() && stream.publishing() && !stream.has_key());
        // A real publisher cannot be told to pretend a cut.
        stream.interrupt(Instant::now());
        assert!(stream.live());
        stream.ask_stop();
        assert!(stream.confirming() && stream.publishing());
        stream.confirm(false);
        assert!(stream.live() && stream.publishing());
        assert!(stream.leave() && !stream.publishing() && !stream.live());
    }

    #[test]
    fn outside_the_simulator_only_this_computer_is_a_destination() {
        let mut stream = Stream::default();
        for server in ["rtmp://live.example/app", "rtmps://127.0.0.1/live", ""] {
            stream.review(server, "testkey", false);
            assert!(matches!(stream.step(), Step::Failed(_)), "{server}");
            stream.begin(false);
            assert!(!stream.publishing());
        }
        for key in ["with space", "abc", "clañe"] {
            stream.review(RECEIVER, key, false);
            assert!(matches!(stream.step(), Step::Failed(_)), "{key}");
        }
    }

    #[test]
    fn flight_takes_the_publisher_down_and_says_why() {
        let mut stream = Stream::default();
        stream.review(RECEIVER, "testkey", false);
        stream.begin(false);
        assert!(stream.publishing());
        stream.tick(false, true);
        assert!(!stream.publishing() && !stream.live());
        assert!(matches!(stream.step(), Step::Failed(_)));
    }

    #[test]
    fn a_picture_of_odd_size_reaches_the_publisher() {
        let mut stream = Stream::default();
        stream.arm_loopback(true, 65000, "live", "testkey").unwrap();
        stream.submit_rgb(&vec![0; 1172 * 733 * 3], 1172, 733);
        assert_eq!(stream.emit_metrics().unwrap().dropped_invalid, 0);
    }
}
