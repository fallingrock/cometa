//! Local video-output rehearsal. The simulator path has no socket, encoder or
//! saved settings. A loopback publisher starts only after `arm_loopback` with
//! the pilot's consent, and only toward 127.0.0.1. Recording stays independent.
use std::time::{Duration, Instant};

const PROTOCOLS: [&str; 2] = ["RTMPS", "RTMP"];
const SIGNALS: [&str; 2] = ["Solo cámara", "Con indicadores"];
const SIZES: [&str; 3] = ["1080p · 30 fps", "720p · 30 fps", "480p · 30 fps"];
const RATES: [&str; 4] = ["6000 kb/s", "4000 kb/s", "2500 kb/s", "1500 kb/s"];
const NOTICE: &str = "Simulación local. No se envía vídeo a ningún servidor.";

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Step {
    #[default]
    Edit,
    Check,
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
    fn sample(protocol: usize) -> Self {
        Self {
            server: format!(
                "{}://directo.example/live",
                PROTOCOLS[protocol].to_ascii_lowercase()
            ),
            key: "cometa-demo".into(),
        }
    }

    fn set_protocol(&mut self, protocol: usize) {
        if let Some((_, address)) = self.server.split_once("://") {
            self.server = format!("{}://{address}", PROTOCOLS[protocol].to_ascii_lowercase());
        }
    }

    fn check(&self, protocol: usize) -> Step {
        if protocol == 1 {
            if let Ok(endpoint) = cometa_core::emit::vet_endpoint(&self.server) {
                if endpoint.protocol == cometa_core::emit::Protocol::Rtmp {
                    return self.key_step();
                }
            }
        }
        let prefix = if protocol == 0 { "rtmps://" } else { "rtmp://" };
        // Deliberately narrow grammar for a rehearsal. No userinfo, real host,
        // query, fragment, encoded delimiters or extra path containing a key.
        let invalid = Step::Failed(
            "Usa un destino .example y una ruta de aplicación. Escribe la clave aparte.",
        );
        let Some((authority, path)) = self
            .server
            .strip_prefix(prefix)
            .and_then(|v| v.split_once('/'))
        else {
            return invalid;
        };
        let host = match authority.split_once(':') {
            Some((h, port))
                if port.bytes().all(|c| c.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|v| v > 0) =>
            {
                h
            }
            Some(_) => return invalid,
            None => authority,
        };
        let valid_label = |s: &str| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        };
        if !host.ends_with(".example")
            || host.len() > 253
            || !host.split('.').all(valid_label)
            || !valid_label(path)
        {
            return invalid;
        }
        self.key_step()
    }

    fn key_step(&self) -> Step {
        if self.key.is_empty()
            || self
                .key
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Step::Failed("Escribe una clave ficticia sin espacios.");
        }
        Step::Ready
    }
}

#[derive(Default)]
pub struct Stream {
    step: Step,
    destination: Option<Destination>,
    protocol: usize,
    signal: usize,
    resolution: usize,
    rate: usize,
    cuts: u32,
    elapsed: Duration,
    since: Option<Instant>,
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

    pub fn set_in_flight(&mut self, in_flight: bool) {
        self.in_flight = in_flight;
        if in_flight {
            self.disarm_emit();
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
        let (width, height, fps) = match self.resolution {
            0 => (1920, 1080, 30),
            1 => (1280, 720, 30),
            _ => (854, 480, 30),
        };
        req.width = width;
        req.height = height;
        req.fps = fps;
        req.bitrate_kbps = [6000, 4000, 2500, 1500][self.rate.min(3)];
        req.hud = self.signal == 1;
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

    pub fn emit_metrics(&self) -> Option<cometa_core::emit::Metrics> {
        self.emit.as_ref().map(|emit| emit.metrics())
    }

    pub fn disarm_emit(&mut self) {
        if let Some(emit) = self.emit.take() {
            emit.cancel();
        }
    }

    pub fn leave(&mut self) {
        if self.live() || self.interrupted() {
            cometa_core::logbuf::info("stream", "rehearsal_left");
        }
        self.disarm_emit();
        self.destination = None;
        self.step = if self.live() {
            Step::Live
        } else if self.interrupted() {
            Step::Interrupted
        } else {
            Step::Edit
        };
    }

    fn start(&mut self, demo: bool, now: Instant) {
        cometa_core::logbuf::info(
            "stream",
            &format!("rehearsal_started demo={demo} protocol={}", self.protocol),
        );
        if !demo || !matches!(self.step, Step::Ready | Step::Interrupted) {
            return;
        }
        if self.step == Step::Ready {
            self.elapsed = Duration::ZERO;
            self.cuts = 0;
        }
        self.destination = None;
        self.since = Some(now);
        self.step = Step::Live;
    }

    fn interrupt(&mut self, now: Instant) {
        if self.step != Step::Live {
            return;
        }
        if let Some(start) = self.since.take() {
            self.elapsed += now.saturating_duration_since(start);
        }
        self.cuts = self.cuts.saturating_add(1);
        self.step = Step::Interrupted;
    }

    fn confirm(&mut self, end: bool) {
        if let Step::Confirm { interrupted } = self.step {
            if end {
                self.disarm_emit();
            }
            self.step = if end {
                self.since = None;
                self.destination = None;
                Step::Finished
            } else if interrupted {
                Step::Interrupted
            } else {
                Step::Live
            };
        }
    }

    fn publishing(&self) -> bool {
        matches!(
            self.emit_phase(),
            Some(
                cometa_core::emit::Phase::Preparing
                    | cometa_core::emit::Phase::Emitting
                    | cometa_core::emit::Phase::Retrying
                    | cometa_core::emit::Phase::Cut
            )
        )
    }

    fn ready_loopback(&self) -> bool {
        self.destination.as_ref().is_some_and(|dest| {
            !dest.key.is_empty()
                && cometa_core::emit::vet_endpoint(&dest.server)
                    .is_ok_and(|endpoint| endpoint.protocol == cometa_core::emit::Protocol::Rtmp)
        })
    }

    fn arm_from_destination(&mut self) {
        if self.in_flight {
            self.step = Step::Failed("La emisión está desactivada en vuelo. Usa el ensayo local.");
            return;
        }
        let Some(dest) = self.destination.as_mut() else {
            return;
        };
        let server = dest.server.clone();
        let key = dest.key.clone();
        let Ok(endpoint) = cometa_core::emit::vet_endpoint(&server) else {
            return;
        };
        let armed = self.arm_loopback(true, endpoint.port, &endpoint.app, &key);
        if armed.is_ok() {
            // Drop the key from memory only once the emitter accepted it.
            if let Some(dest) = self.destination.as_mut() {
                dest.key.clear();
            }
            let mut bytes = key.into_bytes();
            bytes.fill(0);
        } else {
            self.step =
                Step::Failed("Fallo simulado. Puedes revisar los datos o repetir la prueba.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_separate_key_and_a_mock_endpoint_can_pass_the_format_check() {
        let mut dest = Destination::sample(0);
        assert!(dest.check(0) == Step::Ready);
        dest.set_protocol(1);
        assert!(dest.server.starts_with("rtmp://"));
        assert!(dest.check(1) == Step::Ready);
        assert!(dest.check(0) != Step::Ready);
        for address in [
            "rtmps://real.invalid/live",
            "rtmps://stream.example/live?key=sample",
            "rtmps://stream.example/live/fake-key",
            "rtmps://stream.example/live#key",
            "rtmps://username:secret@stream.example/live",
            "rtmps://.example/live",
            "rtmps://stream.example:0/live",
            "rtmps://stream.example:99999/live",
            "rtmps://stream.example/",
            "rtmps://stream.example/live%2Fsample",
            "rtmp://stream.example/live",
        ] {
            dest.server = address.into();
            assert!(matches!(dest.check(0), Step::Failed(_)));
        }
        dest.server = "rtmps://stream.example:443/live".into();
        assert!(dest.check(0) == Step::Ready);
        dest.key.clear();
        assert!(matches!(dest.check(0), Step::Failed(_)));
    }

    #[test]
    fn start_requires_a_review_and_simulator_and_never_resurrects_inputs() {
        let now = Instant::now();
        let mut stream = Stream {
            destination: Some(Destination::sample(0)),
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
        assert_eq!(stream.elapsed, Duration::from_secs(10));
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
        stream.set_in_flight(true);
        let err = stream.arm_loopback(true, 1935, "live", "pilot-secret-value");
        assert_eq!(err, Err("in_flight"));
        assert!(stream.emit_phase().is_none());
        stream.set_in_flight(false);
        assert!(stream
            .arm_loopback(false, 1935, "live", "pilot-secret-value")
            .is_err());
    }
}
