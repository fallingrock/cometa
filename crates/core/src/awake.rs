//! Sticks and gamepads do not count as activity for the system: without this the
//! screen goes dark in the middle of a flight.

#[derive(Default)]
pub struct Awake {
    on: bool,
    #[cfg(target_os = "macos")]
    helper: Option<std::process::Child>,
}

impl Awake {
    /// Keeps the screen on while `on`. Always from the same thread: Windows ties
    /// the request to it and forgets it when the thread ends.
    pub fn set(&mut self, on: bool) {
        if std::mem::replace(&mut self.on, on) == on {
            return;
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Power::{
                SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
            };
            let need = if on {
                ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
            } else {
                0
            };
            // SAFETY: flags for the calling thread, no pointers.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | need) };
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(mut helper) = self.helper.take() {
                let _ = helper.kill();
                let _ = helper.wait();
            }
            if on {
                // -w: it also leaves if Cometa ends without saying goodbye.
                self.helper = crate::proc::command("/usr/bin/caffeinate")
                    .args(["-di", "-w", &std::process::id().to_string()])
                    .spawn()
                    .ok();
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_request_ends_when_the_flight_does() {
        let mut awake = Awake::default();
        awake.set(false);
        assert!(awake.helper.is_none());
        awake.set(true);
        let first = awake.helper.as_ref().map(std::process::Child::id);
        assert!(first.is_some());
        awake.set(true);
        assert_eq!(awake.helper.as_ref().map(std::process::Child::id), first);
        awake.set(false);
        assert!(awake.helper.is_none());
    }
}
