//! Misiones → Historial: maestro-detalle de misiones guardadas, galería de
//! avistamientos y acciones del informe. El estado vive en `atlas_ui::Center`
//! y el mapa en su `Map`; aquí solo se ordena la presentación.
pub(crate) mod charts;

use crate::mission::{self, Mission};
use std::path::Path;

/// Ancho a partir del cual hay columna maestra a la izquierda.
const MASTER_BREAK: f32 = 674.0;
const ROW_HEIGHT: f32 = 64.;

#[derive(Default)]
pub(crate) struct LibraryView {
    index: Vec<Entry>,
    filter: Filter,
    visible: Vec<usize>,
    applied: Option<(Filter, String)>,
    reset_scroll: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Video,
    Sightings,
    Gps,
}

struct Entry {
    source: std::sync::Weak<Mission>,
    text: String,
    title: String,
    video: bool,
    sightings: bool,
    gps: bool,
}

impl Entry {
    fn new(m: &std::sync::Arc<Mission>) -> Self {
        let folder = m
            .csv_path
            .as_deref()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy();
        Self {
            source: std::sync::Arc::downgrade(m),
            title: String::new(),
            text: crate::menu::fold(&format!(
                "{} {} {} {folder}",
                m.title(),
                mission::display(m.first()),
                m.source
            )),
            video: m.standalone.is_some() || !m.videos.is_empty(),
            sightings: m.photos.iter().any(|photo| photo.confidence.is_some()),
            gps: m.points().next().is_some(),
        }
    }

    fn matches(&self, filter: Filter, query: &str) -> bool {
        let keep = match filter {
            Filter::All => true,
            Filter::Video => self.video,
            Filter::Sightings => self.sightings,
            Filter::Gps => self.gps,
        };
        keep && query
            .split_whitespace()
            .all(|word| self.text.contains(word))
    }
}

impl LibraryView {
    fn sync(&mut self, history: &[std::sync::Arc<Mission>]) {
        // History replaces immutable records on reload. Weak keys cannot
        // prolong the life of a flight or confuse a reused allocation.
        let mut changed = self.index.len() != history.len();
        self.index.truncate(history.len());
        for (i, flight) in history.iter().enumerate() {
            if let Some(entry) = self.index.get_mut(i) {
                if !std::ptr::eq(entry.source.as_ptr(), std::sync::Arc::as_ptr(flight)) {
                    changed = true;
                    *entry = Entry::new(flight);
                }
            } else {
                self.index.push(Entry::new(flight));
            }
        }
        if !changed {
            return;
        }
        self.applied = None;
        self.visible.clear();
        // Keep duplicate labels stable when a filter hides the other copy.
        let mut copies = std::collections::HashMap::<_, Vec<_>>::new();
        for m in history {
            if let Some(folder) = m.csv_path.as_deref().and_then(Path::parent) {
                copies.entry(m.id.as_str()).or_default().push(folder);
            }
        }
        for folders in copies.values_mut() {
            folders.sort_unstable();
        }
        for (m, entry) in history.iter().zip(&mut self.index) {
            let folders = copies.get(m.id.as_str()).map_or(&[][..], Vec::as_slice);
            entry.title = row_title(m, folders);
        }
    }

    fn apply(&mut self, input: &str) {
        let input = input.trim();
        if self
            .applied
            .as_ref()
            .is_some_and(|(filter, q)| *filter == self.filter && q == input)
        {
            return;
        }
        let query = crate::menu::fold(input);
        self.visible.clear();
        let filter = self.filter;
        self.visible.extend(
            self.index
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| entry.matches(filter, &query).then_some(i)),
        );
        self.applied = Some((filter, input.to_owned()));
    }
}

fn row_title(m: &Mission, folders: &[&Path]) -> String {
    let name = m.title();
    let Some(parent) = m
        .csv_path
        .as_deref()
        .and_then(Path::parent)
        .filter(|_| folders.len() > 1)
    else {
        return name;
    };
    let label = match parent.file_name() {
        Some(folder) => format!("{} · {name}", folder.to_string_lossy()),
        None => name,
    };
    // Two cards can both have a "cometa" folder. Use a stable ordinal,
    // independent of History's most-recent-first order.
    if folders
        .iter()
        .any(|&p| p != parent && p.file_name() == parent.file_name())
    {
        let ordinal = folders.partition_point(|&p| p < parent) + 1;
        return format!("{ordinal} · {label}");
    }
    label
}

// The journal completes asynchronously, possibly after the user has selected
// a different flight or started following live telemetry. Keep this check
// entirely in memory. An existing directory alone cannot identify a report.
fn selected_report(center: &crate::atlas_ui::Center) -> Option<&Path> {
    if center.following || center.is_loading() {
        return None;
    }
    let id = crate::report::report_id(center.chosen.as_ref()?);
    let dir = center.report.as_deref()?;
    (dir.file_name() == Some(id.as_ref())).then_some(dir)
}

fn photo_matches(filter: &str, p: &mission::Photo) -> bool {
    let model = p.model.to_lowercase();
    let is_manual = model == "manual";
    let is_fire = model.contains("fire") || model.contains("smoke");
    let is_tree = model.contains("tree") || model.contains("forest");
    match filter {
        "Fauna" => p.confidence.is_some() && !is_fire && !is_tree && !is_manual,
        "Incendio" => is_fire,
        "Copas" => is_tree,
        "Manual" => is_manual || p.confidence.is_none(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn history_index_tracks_replaced_flights_without_keeping_them_alive() {
        let flight = Arc::new(Mission {
            source: "Vídeo exterior".into(),
            csv_path: Some("Alba/Órbita.csv".into()),
            ..Default::default()
        });
        let mut view = LibraryView::default();
        view.sync(std::slice::from_ref(&flight));
        view.apply("Órbita ALBA");
        assert_eq!(view.visible, [0]);
        let entry = &view.index[0];
        assert!(entry.matches(Filter::All, "orbita video alba"));
        assert!(!entry.matches(Filter::All, "alba tarde"));
        assert!(!entry.matches(Filter::Video, "video"));
        assert!(!entry.matches(Filter::Sightings, ""));
        assert!(!entry.matches(Filter::Gps, ""));
        drop(flight);
        assert!(entry.source.upgrade().is_none());

        view.sync(&[Arc::new(Mission {
            source: "Tarde".into(),
            ..Default::default()
        })]);
        view.apply("Órbita ALBA");
        assert!(view.visible.is_empty());
        view.apply("");
        assert_eq!(view.visible, [0]);
        view.filter = Filter::Video;
        view.apply("");
        assert!(view.visible.is_empty());
        assert!(view.index[0].matches(Filter::All, "tarde"));
        assert!(!view.index[0].matches(Filter::All, "alba"));
        view.sync(&[]);
        assert!(view.index.is_empty());
    }

    #[test]
    fn manual_photos_are_not_classified_as_fauna() {
        let manual = crate::mission::Photo {
            path: std::path::PathBuf::new(),
            gps: None,
            model: "Manual".into(),
            confidence: Some(1.0),
            time: 0.,
        };
        assert!(photo_matches("Manual", &manual));
        assert!(!photo_matches("Fauna", &manual));
        let fauna = crate::mission::Photo {
            model: "animal".into(),
            confidence: Some(0.8),
            ..manual
        };
        assert!(photo_matches("Fauna", &fauna));
        assert!(!photo_matches("Manual", &fauna));
    }

    #[test]
    fn identical_csv_rows_distinguish_the_folder_and_only_link_their_own_report() {
        let copy = |folder: &str| {
            Arc::new(Mission {
                id: "csv-same-content".into(),
                csv_path: Some(Path::new("hidden").join(folder).join("vuelo.csv")),
                ..Default::default()
            })
        };
        let local = copy("Vuelos");
        let external = copy("Tarjeta");
        let folders = [Path::new("hidden/Tarjeta"), Path::new("hidden/Vuelos")];
        assert_eq!(row_title(&local, &[]), "vuelo.csv");
        assert_eq!(row_title(&local, &folders), "Vuelos · vuelo.csv");
        assert_eq!(row_title(&external, &folders), "Tarjeta · vuelo.csv");
        let cards = [Path::new("hidden/A/cometa"), Path::new("hidden/B/cometa")];
        assert_eq!(
            row_title(&copy("A/cometa"), &cards),
            "1 · cometa · vuelo.csv"
        );
        assert_eq!(
            row_title(&copy("B/cometa"), &cards),
            "2 · cometa · vuelo.csv"
        );
        let mut center = crate::atlas_ui::Center::default();
        let report = Path::new("reports").join(crate::report::report_id(&local));
        center.report = Some(report.clone());
        center.chosen = Some(local);
        assert_eq!(selected_report(&center), Some(report.as_path()));
        center.chosen = Some(external);
        assert!(selected_report(&center).is_none());
    }

    #[test]
    fn only_the_selected_archived_flight_can_show_its_completed_report() {
        let mut center = crate::atlas_ui::Center::default();
        let flight = |id: &str| {
            Arc::new(Mission {
                id: id.into(),
                ..Default::default()
            })
        };
        let report = Path::new("reports/flight-A");
        center.chosen = Some(flight("flight-A"));
        assert!(selected_report(&center).is_none());
        center.report = Some(report.to_owned());
        assert_eq!(selected_report(&center), Some(report));
        center.clear_selection();
        center.following = true;
        assert!(selected_report(&center).is_none());
        center.chosen = Some(flight("flight-A"));
        assert!(selected_report(&center).is_none());
        center.clear_selection();
        center.chosen = Some(flight("flight-B"));
        // A background export can finish after the selection has changed.
        center.report = Some(report.to_owned());
        assert!(selected_report(&center).is_none());
    }
}
