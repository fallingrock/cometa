//! When Cometa may update itself. There is no dialog: a new version is a line in
//! the sidebar that leads to Settings, never something that asks before a flight.

use super::*;
use cometa_core::update::{is_newer, UpdateState};

impl CometaApp {
    /// Version waiting for the pilot, never while there is a drone to look at.
    pub(crate) fn update_waiting(&self) -> Option<String> {
        match self.updater.state() {
            UpdateState::Available(r)
                if self.demo.is_none()
                    && !self.update_blocked()
                    && is_newer(&r.version, cometa_core::VERSION) =>
            {
                Some(r.version)
            }
            UpdateState::Installed(version) => Some(version),
            _ => None,
        }
    }

    /// Settings can be open during local REC, a USB session or a pending
    /// connection. None of those necessarily has a live flight link.
    pub(crate) fn update_action_blocker(&self) -> Option<&'static str> {
        if self.demo.is_some() {
            return Some("Salir del simulador");
        }
        if self.snapshot.recording
            || self.recorder.active()
            || self.controller.record_path.is_some()
        {
            return Some("Detén la grabación antes de actualizar.");
        }
        if self.auto_connect.is_some() || !self.controller.idle_for_demo() || self.update_blocked()
        {
            return Some("Desconecta el dron para actualizar: el reinicio corta el enlace.");
        }
        if self.capture.is_some() || self.video_live {
            return Some("Cierra el vídeo externo antes de actualizar.");
        }
        if self.banco.active() {
            return Some("Cierra el banco USB antes de actualizar.");
        }
        if self.map_studio.edited() {
            return Some("Guarda el plan antes de actualizar.");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::interaction::isolated_app;

    #[test]
    fn settings_can_update_only_after_local_recording_and_video_stop() {
        let mut app = isolated_app();
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(app.update_action_blocker(), None);

        app.recorder.start(folder.path().to_owned(), None).unwrap();
        assert!(!app.update_blocked()); // no flight link
        let recording = Some("Detén la grabación antes de actualizar.");
        assert_eq!(app.update_action_blocker(), recording);
        app.video_live = true;
        app.recorder.close();
        assert_eq!(
            app.update_action_blocker(),
            Some("Cierra el vídeo externo antes de actualizar.")
        );
        app.video_live = false;
        app.snapshot.recording = true;
        assert_eq!(app.update_action_blocker(), recording);
        app.snapshot.recording = false;
        app.controller.record_path = Some(folder.path().join("test.hevc"));
        assert_eq!(app.update_action_blocker(), recording);
        app.controller.record_path = None;
        assert_eq!(app.update_action_blocker(), None);
    }

    #[test]
    fn manual_update_protects_pending_connections_but_recovers_after_failure() {
        let mut app = isolated_app();
        app.auto_connect = Some(AutoConnect::Wifi);
        assert!(app.update_action_blocker().is_some());
        app.auto_connect = None;
        app.controller.connecting.store(true, Ordering::SeqCst);
        assert!(app.update_action_blocker().is_some());
        app.controller.connecting.store(false, Ordering::SeqCst);
        app.snapshot.stage = Stage::Live;
        assert!(app.update_action_blocker().is_some());
        app.snapshot.stage = Stage::Error;
        app.banner_stage = "error".into();
        assert_eq!(app.update_action_blocker(), None);
    }

    #[test]
    fn browser_opens_only_the_allowed_hosts() {
        assert!(browser_url_allowed(
            "https://github.com/josete734/cometa/releases/tag/v1.6.0"
        ));
        assert!(browser_url_allowed(
            "https://josete734.github.io/cometa/manual/"
        ));
        assert!(browser_url_allowed("https://huggingface.co/org/model"));
        assert!(browser_url_allowed("https://zenodo.org/records/1"));
        assert!(browser_url_allowed("https://open-meteo.com/"));
        assert!(browser_url_allowed("https://drones.enaire.es/"));
        assert!(browser_url_allowed(cometa_core::detect::gpu::LICENSE));
        for url in [
            "https://example.com/",
            "https://github.com.evil.test/",
            "https://evilgithub.com/",
            "http://github.com/",
            "https://hub.huggingface.co.evil/",
        ] {
            assert!(!browser_url_allowed(url), "{url}");
        }
    }

    #[test]
    fn browser_rejects_non_https_and_invalid_targets() {
        for url in [
            "file:///tmp/test",
            "http://example.org",
            "https:///test",
            "https://a\nb",
            "https://a b",
            "https://a\"b",
        ] {
            assert!(!open_url(url));
        }
    }
}
