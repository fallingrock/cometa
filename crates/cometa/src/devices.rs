//! Serial ports and HDMI grabbers of this computer. Listing them can be slow and
//! never opens one; choosing one is always the pilot's.
use cometa_core::drivers::capture;

pub(crate) type DeviceList = Vec<(String, String)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceKind {
    Serial,
    Video,
}

#[derive(Default)]
pub(crate) enum DeviceScan {
    #[default]
    Idle,
    Searching(std::thread::JoinHandle<DeviceList>),
    Ready(DeviceList),
    Failed,
}

/// Consultar los puertos o ejecutar FFmpeg puede tardar. Conserva también
/// una lista vacía hasta que el usuario solicite otra búsqueda.
#[derive(Default)]
pub struct DevicePicker {
    pub(crate) scan: DeviceScan,
    pub(crate) selected: String,
    pub(crate) video_label: String,
    pub(crate) manual: String,
    pub(crate) refresh: Option<std::thread::JoinHandle<DeviceList>>,
    pub(crate) last_scan: Option<std::time::Instant>,
    pub(crate) lost: bool,
    // Only the discovery already in progress on the explicit BETAFPV click.
    pub(crate) open_after_scan: bool,
}

impl DevicePicker {
    pub(crate) fn cancel_auto_open(&mut self) {
        self.open_after_scan = false;
    }

    pub(crate) fn scanning(&self) -> bool {
        self.refresh.is_some() || matches!(self.scan, DeviceScan::Searching(_))
    }

    pub(crate) fn start(&mut self, probe: fn() -> DeviceList) {
        if self.scanning() {
            return;
        }
        self.last_scan = Some(std::time::Instant::now());
        self.scan = match std::thread::Builder::new()
            .name("cometa-devices".into())
            .spawn(probe)
        {
            Ok(worker) => DeviceScan::Searching(worker),
            Err(_) => DeviceScan::Failed,
        };
    }

    pub(crate) fn poll(&mut self, kind: DeviceKind) {
        if matches!(&self.scan, DeviceScan::Searching(worker) if worker.is_finished()) {
            let DeviceScan::Searching(worker) = std::mem::take(&mut self.scan) else {
                return;
            };
            self.scan = match worker.join() {
                Ok(items) => {
                    self.accept(kind, &items);
                    DeviceScan::Ready(items)
                }
                Err(_) => DeviceScan::Failed,
            };
        }
        if self.refresh.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.refresh.take().unwrap();
            self.scan = match job.join() {
                Ok(items) => {
                    self.accept(kind, &items);
                    DeviceScan::Ready(items)
                }
                Err(_) => DeviceScan::Failed,
            };
        }
    }

    // Neither a recycled index nor two rows with the same key identify the
    // source chosen by the user. Equal labels with distinct keys are valid.
    pub(crate) fn video_name<'a>(items: &'a [(String, String)], key: &str) -> Option<&'a str> {
        let mut matches = items.iter().filter(|(id, _)| id == key);
        let (_, label) = matches.next()?;
        (!key.is_empty() && matches.next().is_none()).then_some(label.as_str())
    }

    pub(crate) fn video_text(index: usize, key: &str, label: &str) -> String {
        let name = if label.trim().is_empty() || label == key {
            crate::i18n::t("Capturadora HDMI")
        } else {
            label
        };
        format!("{} · {name}", index + 1)
    }

    /// The lab and the closed picker share the same public device label.
    pub(crate) fn selected_video_text(&self) -> Option<String> {
        let id = self.selection()?;
        let items = self.devices();
        if items.is_empty() {
            // A manually entered DirectShow name can include private details.
            return Some(crate::i18n::t("Manual").to_owned());
        }
        let (index, (_, label)) = items.iter().enumerate().find(|(_, (key, _))| key == id)?;
        Some(Self::video_text(index, id, label))
    }

    fn accept(&mut self, kind: DeviceKind, items: &DeviceList) {
        if kind == DeviceKind::Video && !items.is_empty() {
            // A hidden DirectShow fallback must never become active again
            // when a later scan loses the enumerated device.
            if !self.manual.trim().is_empty() {
                self.selected.clear();
                self.video_label.clear();
                self.lost = true;
            }
            self.manual.clear();
        }
        let still_present = match kind {
            DeviceKind::Video => {
                Self::video_name(items, &self.selected) == Some(self.video_label.as_str())
            }
            DeviceKind::Serial => items
                .iter()
                .any(|(id, label)| id == &self.selected && !crate::lab::flight_controller(label)),
        };
        if !self.selected.is_empty() && !still_present {
            self.selected.clear();
            self.video_label.clear();
            self.lost = true;
        }
        if !self.selected.is_empty() || self.lost {
            return;
        }
        let suggestion = match kind {
            DeviceKind::Video => {
                let Some(id) = cometa_core::drivers::capture::suggested_device(items) else {
                    return;
                };
                let Some(name) = Self::video_name(items, id) else {
                    return;
                };
                self.video_label = name.into();
                Some(id)
            }
            DeviceKind::Serial => {
                if items.len() == 1 && !crate::lab::flight_controller(&items[0].1) {
                    Some(items[0].0.as_str())
                } else {
                    radio_choice(items)
                }
            }
        };
        self.selected = suggestion.unwrap_or_default().into();
    }

    /// A finished scan no older than `max_age`: the list can be trusted on a
    /// click without enumerating the ports again on the UI thread.
    pub(crate) fn scanned_within(&self, max_age: std::time::Duration) -> bool {
        matches!(self.scan, DeviceScan::Ready(_))
            && self.last_scan.is_some_and(|at| at.elapsed() < max_age)
    }

    pub(crate) fn devices(&self) -> &[(String, String)] {
        if let DeviceScan::Ready(items) = &self.scan {
            items
        } else {
            &[]
        }
    }

    pub(crate) fn discover(&mut self, kind: DeviceKind, enabled: bool, interval_secs: u64) {
        self.poll(kind);
        if !enabled
            || self.scanning()
            || self
                .last_scan
                .is_some_and(|at| at.elapsed().as_secs() < interval_secs)
        {
            return;
        }
        let probe: fn() -> DeviceList = match kind {
            DeviceKind::Video => cometa_core::drivers::capture::candidates,
            DeviceKind::Serial => cometa_core::drivers::crsf::candidates,
        };
        if !matches!(self.scan, DeviceScan::Ready(_)) {
            self.start(probe);
            return;
        }
        self.last_scan = Some(std::time::Instant::now());
        self.refresh = std::thread::Builder::new()
            .name("cometa-rescan".into())
            .spawn(probe)
            .ok();
    }

    pub(crate) fn selection(&self) -> Option<&str> {
        // DirectShow admite el nombre mostrado por Windows si la enumeración
        // del controlador no devuelve entradas. No se admiten opciones de audio.
        if matches!(&self.scan, DeviceScan::Ready(items) if items.is_empty())
            || matches!(self.scan, DeviceScan::Failed)
        {
            let name = self.manual.trim();
            return (!name.is_empty()
                && !name.contains(':')
                && !name.chars().any(char::is_control))
            .then_some(name);
        }
        (matches!(self.scan, DeviceScan::Ready(_)) && !self.selected.is_empty())
            .then_some(self.selected.as_str())
    }
}

/// Oldest port scan a click may rely on (the picker rescans every second).
pub(crate) const PORT_SCAN_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(3);

// The Micro TX used on the Legion enumerates as a generic CP210x. Never
// silently probe it, a remembered COM number, an FC, or an arbitrary UART.
pub(crate) fn radio_choice(ports: &[(String, String)]) -> Option<&str> {
    let mut possible = ports
        .iter()
        .filter(|(_, l)| !crate::lab::flight_controller(l));
    let (port, label) = possible.next()?;
    (!port.trim().is_empty()
        && possible.next().is_none()
        && (crate::lab::radio(label) || label.to_ascii_lowercase().contains("10c4:ea60")))
    .then_some(port.as_str())
}

pub(crate) fn capture_choice(picker: &DevicePicker) -> Option<&str> {
    let items = picker.devices();
    let id = capture::suggested_device(items)?;
    (picker.selection() == Some(id) && DevicePicker::video_name(items, id).is_some()).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_named_radio_or_legion_bridge_can_start_from_the_picker() {
        let tx = ("COM4".into(), "Silicon Labs CP210x (10c4:ea60)".into());
        let fc = ("COM5".into(), "USB 0483:5740".into());
        let other = ("COM6".into(), "USB 1234:5678".into());
        let named = ("COM7".into(), "ExpressLRS".into());
        assert_eq!(radio_choice(&[fc.clone(), tx.clone()]), Some("COM4"));
        assert_eq!(radio_choice(std::slice::from_ref(&named)), Some("COM7"));
        assert_eq!(radio_choice(&[fc]), None);
        assert_eq!(radio_choice(&[tx.clone(), other.clone()]), None);
        assert_eq!(radio_choice(&[tx, named]), None);
        assert_eq!(radio_choice(&[other]), None);
        assert_eq!(radio_choice(&[]), None);
    }

    #[test]
    fn directshow_name_only_applies_when_the_driver_has_no_list() {
        let mut picker = DevicePicker {
            scan: DeviceScan::Ready(vec![]),
            manual: "  USB Video  ".into(),
            ..Default::default()
        };
        assert_eq!(picker.selection(), Some("USB Video"));
        picker.manual = "USB Video:audio=Microphone".into();
        assert_eq!(picker.selection(), None);
        picker.manual = "Cam Link 4K".into();
        picker.scan = DeviceScan::Ready(vec![("dev".into(), "USB Video".into())]);
        assert_eq!(picker.selection(), None);
        picker.selected = "dev".into();
        assert_eq!(picker.selection(), Some("dev"));
    }

    fn finish_video_scan(picker: &mut DevicePicker) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while picker.scanning() {
            picker.poll(DeviceKind::Video);
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(matches!(picker.scan, DeviceScan::Ready(_)));
    }

    #[test]
    fn video_search_and_refresh_never_reuse_a_reassigned_index() {
        let mut picker = DevicePicker::default();
        let hdmi = || vec![("1".into(), "USB Video".into())];
        picker.start(hdmi);
        picker.start(Vec::new); // An in-flight scan cannot be replaced.
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("1"));
        picker.start(hdmi);
        assert_eq!(picker.selection(), None);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("1"));

        picker.refresh = Some(std::thread::spawn(|| vec![("1".into(), "FaceTime".into())]));
        picker.start(hdmi); // Manual search cannot supersede the refresh.
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
        picker.start(hdmi);
        finish_video_scan(&mut picker);
        assert_eq!(
            picker.selection(),
            None,
            "require an explicit choice after loss"
        );
    }

    #[test]
    fn video_fallback_survives_empty_refreshes_but_never_returns_after_discovery() {
        let mut picker = DevicePicker {
            manual: "USB Video".into(),
            ..Default::default()
        };
        picker.start(Vec::new);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("USB Video"));
        assert_eq!(
            picker.selected_video_text().as_deref(),
            Some(crate::i18n::t("Manual"))
        );
        picker.start(|| vec![("adapter".into(), "Cam Link 4K".into())]);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
        picker.start(Vec::new);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
        assert!(picker.manual.is_empty());
    }

    #[test]
    fn lab_and_picker_report_the_chosen_video_even_when_another_is_suggested() {
        let mut picker = DevicePicker {
            selected: "private-selected".into(),
            video_label: "HD Pro".into(),
            ..Default::default()
        };
        picker.start(|| {
            vec![
                ("private-suggested".into(), "USB Video".into()),
                ("private-selected".into(), "HD Pro".into()),
            ]
        });
        finish_video_scan(&mut picker);
        assert_eq!(picker.selected_video_text().as_deref(), Some("2 · HD Pro"));
        picker.start(|| vec![("private-suggested".into(), "USB Video".into())]);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selected_video_text(), None);
    }

    #[test]
    fn duplicate_video_labels_have_private_distinct_choices_but_keys_must_be_unique() {
        let mut picker = DevicePicker::default();
        picker.start(|| vec![("private-a".into(), "USB Video".into())]);
        finish_video_scan(&mut picker);
        picker.start(|| {
            vec![
                ("private-b".into(), "USB Video".into()),
                ("private-a".into(), "USB Video".into()),
            ]
        });
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("private-a"));
        let labels = picker
            .devices()
            .iter()
            .enumerate()
            .map(|(i, (id, name))| DevicePicker::video_text(i, id, name))
            .collect::<Vec<_>>();
        assert_eq!(labels, ["1 · USB Video", "2 · USB Video"]);
        for label in ["", "private-a"] {
            assert!(!DevicePicker::video_text(0, "private-a", label).contains("private-a"));
        }
        picker.start(|| {
            vec![
                ("private-a".into(), "USB Video".into()),
                ("private-a".into(), "Other camera".into()),
            ]
        });
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
    }

    #[test]
    fn never_auto_select_a_flight_controller_or_a_swapped_port() {
        let mut picker = DevicePicker::default();
        picker.accept(
            DeviceKind::Serial,
            &vec![("A".into(), "Betaflight STM32".into())],
        );
        assert!(picker.selected.is_empty());
        // AT32 sin nombre de firmware: la puerta lo reconoce por su VID:PID.
        picker.accept(
            DeviceKind::Serial,
            &vec![("A".into(), "USB 2e3c:5740".into())],
        );
        assert!(picker.selected.is_empty());
        picker.accept(
            DeviceKind::Serial,
            &vec![
                ("A".into(), "Betaflight".into()),
                ("B".into(), "ELRS TX".into()),
            ],
        );
        assert_eq!(picker.selected, "B");
        for _ in 0..2 {
            picker.accept(DeviceKind::Serial, &vec![("C".into(), "ELRS TX".into())]);
        }
        assert!(picker.selected.is_empty());
    }
    #[test]
    fn device_picker_caches_empty_results_and_drops_stale_selections() {
        let mut picker = DevicePicker::default();
        let scan = |picker: &mut DevicePicker, probe| {
            picker.start(probe);
            assert!(picker.selection().is_none());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while matches!(picker.scan, DeviceScan::Searching(_)) {
                picker.poll(DeviceKind::Serial);
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        };
        scan(&mut picker, || {
            vec![
                ("A".into(), "módulo".into()),
                ("B".into(), "sistema".into()),
            ]
        });
        assert_eq!(picker.selection(), None);
        scan(&mut picker, || vec![("A".into(), "módulo".into())]);
        assert_eq!(picker.selection(), Some("A"));
        scan(&mut picker, || vec![("B".into(), "otro".into())]);
        assert_eq!(picker.selection(), None);
        scan(&mut picker, Vec::new);
        picker.poll(DeviceKind::Serial);
        assert!(matches!(picker.scan, DeviceScan::Ready(ref list) if list.is_empty()));
    }

    #[test]
    fn an_integrated_camera_or_ambiguous_capture_never_opens_with_elrs() {
        let usb = ("id1".to_string(), "USB Video".to_string());
        let webcam = ("id2".into(), "Integrated Camera".into());
        let hdmi = ("id3".into(), "HDMI".into());
        let choice = |list: DeviceList| {
            let mut picker = DevicePicker::default();
            picker.accept(DeviceKind::Video, &list);
            picker.scan = DeviceScan::Ready(list);
            capture_choice(&picker).map(str::to_owned)
        };
        assert_eq!(choice(vec![webcam.clone()]), None);
        assert_eq!(choice(vec![webcam, usb.clone()]).as_deref(), Some("id1"));
        assert_eq!(choice(vec![hdmi, usb.clone()]), None);
        assert_eq!(choice(vec![("id1".into(), "Virtual".into()), usb]), None);
    }
}
