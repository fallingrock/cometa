use super::{
    review::{Cause, Review},
    share::Share,
    Mission,
};

#[derive(Default, Copy, Clone, PartialEq)]
enum Panel {
    #[default]
    None,
    Events,
    Share,
}

#[derive(Default)]
pub(super) struct Inspector {
    panel: Panel,
    share: Share,
}

impl Inspector {
    pub(super) fn expanded(&self) -> bool {
        self.panel != Panel::None
    }

    pub(super) fn poll_export(
        &mut self,
        ctx: &egui::Context,
        same_session: bool,
    ) -> Option<&'static str> {
        self.share.poll(ctx, same_session)
    }

    pub(super) fn finish_export(&mut self, same_session: bool) {
        // Selection may have changed since the last UI poll. Drop only
        // the old choice, then join any write that was already started.
        if !same_session {
            self.share.reset();
        }
        self.share.finish();
    }

    pub fn reset(&mut self) {
        self.panel = Panel::None;
        self.share.reset();
    }

    /// Warning shown by the inspector at `time`, without drawing it.
    pub fn warning_at(&self, r: &Review, time: f64) -> Option<Cause> {
        if self.panel != Panel::None {
            return None;
        }
        r.current_event(time).map(|e| e.kind)
    }
}

pub(super) fn subtitle_track(mission: &Mission, time: f64, hud: bool) -> Option<(usize, bool)> {
    let (clip, track) = mission.playback_clip_at(time, hud)?;
    let index = mission.videos.iter().position(|v| std::ptr::eq(v, clip))?;
    let hud = clip.hud.as_ref().is_some_and(|h| h.path == track.path);
    Some((index, hud))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_after_selection_change_drops_only_the_uncollected_choice() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        for (case, start_write, final_revision, saved) in [
            ("changed", false, 2, false),
            ("unchanged", false, 1, true),
            ("writing", true, 2, true),
        ] {
            let mut player = crate::player::MissionPlayer::default();
            player.select(&Mission::default(), 1);
            let path = dir.path().join(format!("{case}.json"));
            let (tx, rx) = futures::channel::oneshot::channel();
            player.inspector.share.choose_test_summary(rx);
            tx.send(Some(path.clone())).unwrap();
            if start_write {
                assert_eq!(player.poll_export(&ctx, 1), None);
            }
            // Close immediately, without a UI poll for the new selection.
            player.finish_export(final_revision);
            if saved {
                let bytes = std::fs::read(path).unwrap();
                let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(report["format"], "cometa.review.v1");
            } else {
                assert!(!path.exists());
            }
        }
    }
}
