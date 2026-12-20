//! Seguidor de encuentros con fauna (port de `ally_neo/encounters.py`, Cometa 1.7.2).
//!
//! Puro y sin UI: recibe cajas por inferencia y devuelve eventos (`new`/`merge`) y los
//! índices de cajas confirmadas en la misma llamada. El servicio de detección lo posee
//! y lo reinicia al desactivar la detección. El worker lo llama fuera del hilo de la UI.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

/// x1, y1, x2, y2, conf (coordenadas del frame).
/// Caja detectada: `[x1, y1, x2, y2, conf, class]` en píxeles del frame.
/// La clase va pegado a la caja porque el modo (Vigilancia/Censo/Incendio)
/// filtra por ella y el overlay colorea por clase, no por modelo.
pub type Box = [f64; 6];

/// How this observation can contribute to tracking. Smoke has diffuse
/// boundaries, so two boxes on one plume can differ more than on an animal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vote {
    Standard,
    Smoke,
    Provisional,
}

/// Ventana de confirmación: 3 de las últimas 5 inferencias.
pub const CONFIRM_WINDOW: u64 = 5;
pub const CONFIRM_HITS: usize = 3;

/// Measurements of one image, fixed before running any detector.
#[derive(Debug, Clone, Copy)]
pub struct FrameMetadata {
    pub pos: Option<(f64, f64)>,
    pub height_m: Option<f64>,
    pub captured_at: std::time::Instant,
    pub received_at: SystemTime,
}

#[derive(Debug, Clone)]
pub struct EncounterEvent {
    /// "new" | "merge".
    pub kind: &'static str,
    pub encounter_id: u64,
    pub seq: u64,
    pub boxes: Vec<Box>,
    pub best_conf: f64,
    pub pos: Option<(f64, f64)>,
    pub height_m: Option<f64>,
    pub captured_at: std::time::Instant,
    pub received_at: SystemTime,
    pub ts: f64,
    /// El frame que confirmó el avistamiento (RGB24, w×h×3).
    pub rgb: Arc<Vec<u8>>,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug)]
struct Track {
    id: u64,
    last_box: Box,
    seqs: Vec<u64>,
    confirmed: bool,
    last_ts: f64,
    pos: Option<(f64, f64)>,
}

#[derive(Debug)]
struct Closed {
    id: u64,
    last_box: Box,
    pos: Option<(f64, f64)>,
    ts: f64,
}

/// Distancia en metros entre dos (lat, lon) en grados.
pub fn haversine_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat1, lon1) = (a.0.to_radians(), a.1.to_radians());
    let (lat2, lon2) = (b.0.to_radians(), b.1.to_radians());
    let (dlat, dlon) = (lat2 - lat1, lon2 - lon1);
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().min(1.0).asin()
}

fn iou(a: Box, b: Box) -> f64 {
    overlap(a, b).0
}

/// Intersection over union, then intersection over the smaller area.
fn overlap(a: Box, b: Box) -> (f64, f64) {
    let (ax1, ay1, ax2, ay2) = (a[0], a[1], a[2], a[3]);
    let (bx1, by1, bx2, by2) = (b[0], b[1], b[2], b[3]);
    let (ix1, iy1) = (ax1.max(bx1), ay1.max(by1));
    let (ix2, iy2) = (ax2.min(bx2), ay2.min(by2));
    if ix2 <= ix1 || iy2 <= iy1 {
        return (0., 0.);
    }
    let inter = (ix2 - ix1) * (iy2 - iy1);
    let area_a = (ax2 - ax1) * (ay2 - ay1);
    let area_b = (bx2 - bx1) * (by2 - by1);
    let union = area_a + area_b - inter;
    if union > 0.0 && area_a.min(area_b) > 0. {
        (inter / union, inter / area_a.min(area_b))
    } else {
        (0., 0.)
    }
}

fn duplicate(a: Box, b: Box, smoke: bool) -> bool {
    if a[5] != b[5] {
        return false;
    }
    let (iou, inside) = overlap(a, b);
    if smoke {
        return iou >= 0.40 || (iou >= 0.30 && inside >= 0.85);
    }
    if iou < 0.50 {
        return false;
    }
    // A detector can return both a partial and a full box as a subject moves.
    // Allow a little more edge drift only for a substantially smaller part.
    // Similar-sized neighbours still need the stricter containment threshold.
    let area = |b: Box| (b[2] - b[0]) * (b[3] - b[1]);
    let (a, b) = (area(a), area(b));
    let partial = a.min(b) <= 0.75 * a.max(b);
    inside >= 0.85 || (partial && inside >= 0.82)
}

fn center(box_: Box) -> (f64, f64) {
    ((box_[0] + box_[2]) / 2.0, (box_[1] + box_[3]) / 2.0)
}

fn center_dist(a: Box, b: Box) -> f64 {
    let (ax, ay) = center(a);
    let (bx, by) = center(b);
    (ax - bx).hypot(ay - by)
}

fn diag(box_: Box) -> f64 {
    (box_[2] - box_[0]).hypot(box_[3] - box_[1])
}

/// 3 de 5 por `seq`, gracia 8 s y fusión a ≤ 15 m y ≤ 90 s de un encuentro cerrado.
#[derive(Debug)]
pub struct EncounterTracker {
    pub grace_s: f64,
    pub merge_m: f64,
    pub merge_s: f64,
    tracks: Vec<Track>,
    closed: Vec<Closed>,
    next_id: u64,
    last_seq: Option<u64>,
}

impl Default for EncounterTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl EncounterTracker {
    pub fn new() -> Self {
        Self {
            grace_s: 8.0,
            merge_m: 15.0,
            merge_s: 90.0,
            tracks: Vec::new(),
            closed: Vec::new(),
            next_id: 1,
            last_seq: None,
        }
    }

    /// Una inferencia: cajas detectadas, posición (lat, lon) opcional y el frame RGB.
    /// `now`: segundos monotónicos. Devuelve eventos nuevos y cajas confirmadas.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        seq: u64,
        boxes: &[Box],
        pos: Option<(f64, f64)>,
        rgb: Arc<Vec<u8>>,
        w: u32,
        h: u32,
        now: f64,
    ) -> (Vec<EncounterEvent>, BTreeSet<usize>) {
        let metadata = FrameMetadata {
            pos,
            height_m: None,
            captured_at: std::time::Instant::now(),
            received_at: SystemTime::now(),
        };
        self.update_frame(seq, boxes, &[], metadata, rgb, w, h, now)
    }

    /// Votes share the original HUD indices. An empty slice means standard
    /// detections. Provisional boxes can display an existing track but never
    /// start, revive or extend one.
    #[allow(clippy::too_many_arguments)]
    pub fn update_frame(
        &mut self,
        seq: u64,
        boxes: &[Box],
        votes: &[Vote],
        metadata: FrameMetadata,
        rgb: Arc<Vec<u8>>,
        w: u32,
        h: u32,
        now: f64,
    ) -> (Vec<EncounterEvent>, BTreeSet<usize>) {
        if self.last_seq.is_some_and(|last| seq <= last) || !now.is_finite() {
            return (vec![], BTreeSet::new());
        }
        if !votes.is_empty() && votes.len() != boxes.len() {
            return (vec![], BTreeSet::new());
        }
        let vote = |i: usize| votes.get(i).copied().unwrap_or(Vote::Standard);
        self.last_seq = Some(seq);
        // A camera outage can have no intervening empty frames. Expire
        // tracks before association so a new subject cannot revive one.
        let mut alive: Vec<Track> = Vec::new();
        for track in self.tracks.drain(..) {
            if now - track.last_ts > self.grace_s {
                if track.confirmed {
                    self.closed.push(Closed {
                        id: track.id,
                        last_box: track.last_box,
                        pos: track.pos,
                        // The merge window starts when the track actually
                        // expires, not at its last box (grace period drift).
                        ts: track.last_ts + self.grace_s,
                    });
                }
            } else {
                alive.push(track);
            }
        }
        self.tracks = alive;
        let merge_s = self.merge_s;
        self.closed.retain(|c| now - c.ts <= merge_s);
        let pos = metadata.pos;
        let mut used: Vec<u64> = Vec::new();
        let mut matched: Vec<(usize, usize)> = Vec::new();
        // Preserve the caller's indices. An eligible observation takes priority
        // over a provisional duplicate, even if the models score differently.
        let mut order: Vec<_> = (0..boxes.len()).collect();
        order.sort_by(|&a, &b| {
            (vote(a) == Vote::Provisional)
                .cmp(&(vote(b) == Vote::Provisional))
                .then_with(|| boxes[b][4].total_cmp(&boxes[a][4]))
        });
        for bi in order {
            let box_ = boxes[bi];
            if !box_.iter().all(|v| v.is_finite())
                || box_[0] >= box_[2]
                || box_[1] >= box_[3]
                || !(0.0..=1.0).contains(&box_[4])
                || box_[5] < 0.0
                || box_[5].fract() != 0.0
            {
                continue;
            }
            // The strongest eligible observation owns this region for this frame.
            if matched.iter().any(|&(idx, _)| {
                duplicate(
                    boxes[idx],
                    box_,
                    vote(bi) == Vote::Smoke && vote(idx) == Vote::Smoke,
                )
            }) {
                continue;
            }
            if vote(bi) == Vote::Provisional {
                if let Some(ti) = self.associate(box_, &used) {
                    let track = &self.tracks[ti];
                    if track.confirmed && iou(box_, track.last_box) >= 0.3 {
                        used.push(track.id);
                        matched.push((bi, ti));
                    }
                }
                continue;
            }
            let ti = match self.associate(box_, &used) {
                Some(ti) => {
                    let track = &mut self.tracks[ti];
                    track.last_box = box_;
                    track.seqs.push(seq);
                    if track.seqs.len() > CONFIRM_WINDOW as usize {
                        track.seqs.remove(0);
                    }
                    track.last_ts = now;
                    if pos.is_some() {
                        track.pos = pos;
                    }
                    ti
                }
                None => {
                    self.tracks.push(Track {
                        id: self.next_id,
                        last_box: box_,
                        seqs: vec![seq],
                        confirmed: false,
                        last_ts: now,
                        pos,
                    });
                    self.next_id += 1;
                    self.tracks.len() - 1
                }
            };
            used.push(self.tracks[ti].id);
            matched.push((bi, ti));
        }

        let reopened = self.reopen(&matched, seq, pos);
        let mut events: Vec<EncounterEvent> = Vec::new();
        let mut confirmed_idx: BTreeSet<usize> = BTreeSet::new();
        for (bi, ti) in matched {
            let track = &mut self.tracks[ti];
            if !track.confirmed && hits(track, seq) >= CONFIRM_HITS {
                track.confirmed = true;
                events.push(EncounterEvent {
                    kind: if reopened.contains(&track.id) {
                        "merge"
                    } else {
                        "new"
                    },
                    encounter_id: track.id,
                    seq,
                    boxes: vec![boxes[bi]],
                    best_conf: boxes[bi][4],
                    pos,
                    height_m: metadata.height_m,
                    captured_at: metadata.captured_at,
                    received_at: metadata.received_at,
                    ts: now,
                    rgb: rgb.clone(),
                    w,
                    h,
                });
            }
            if track.confirmed {
                confirmed_idx.insert(bi);
            }
        }

        (events, confirmed_idx)
    }

    /// ¿Hay algún encuentro vivo? (solo diagnóstico/estado)
    pub fn confirmed_tracks(&self) -> usize {
        self.tracks.iter().filter(|track| track.confirmed).count()
    }

    pub fn live_tracks(&self) -> usize {
        self.tracks.len()
    }
}

fn hits(track: &Track, seq: u64) -> usize {
    track
        .seqs
        .iter()
        .filter(|&&s| seq.saturating_sub(s) < CONFIRM_WINDOW)
        .count()
}

impl EncounterTracker {
    // The GPS fix belongs to the camera and is common to every box in this
    // frame. Match each closed encounter at most once and return its ID to
    // the live track until that track closes again.
    fn reopen(
        &mut self,
        matched: &[(usize, usize)],
        seq: u64,
        pos: Option<(f64, f64)>,
    ) -> BTreeSet<u64> {
        let mut reopened = BTreeSet::new();
        let Some(p) = pos else { return reopened };
        if self.closed.is_empty() {
            return reopened;
        }
        let mut pending = matched
            .iter()
            .map(|&(_, ti)| ti)
            .filter(|&ti| {
                let t = &self.tracks[ti];
                !t.confirmed && hits(t, seq) >= CONFIRM_HITS
            })
            .collect::<Vec<_>>();
        if pending.is_empty() {
            return reopened;
        }
        // Prefer the closest available fix. Break ties using box proximity
        // rather than the order in which the detector returned the boxes.
        let closest = |old: &Closed, tracks: &[Track], pending: &[usize]| {
            pending
                .iter()
                .enumerate()
                .filter_map(|(i, &ti)| {
                    let b = tracks[ti].last_box;
                    (b[5] == old.last_box[5]).then(|| (i, center_dist(b, old.last_box)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
        };
        let mut candidates = self
            .closed
            .iter()
            .filter_map(|old| {
                let distance = haversine_m(p, old.pos?);
                if distance > self.merge_m || !distance.is_finite() {
                    return None;
                }
                Some((old, distance, closest(old, &self.tracks, &pending)?.1))
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| b.0.ts.total_cmp(&a.0.ts))
        });
        for (old, _, _) in candidates {
            if let Some((i, _)) = closest(old, &self.tracks, &pending) {
                self.tracks[pending.swap_remove(i)].id = old.id;
                reopened.insert(old.id);
                if pending.is_empty() {
                    break;
                }
            }
        }
        self.closed.retain(|old| !reopened.contains(&old.id));
        reopened
    }

    fn associate(&mut self, box_: Box, used: &[u64]) -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut best_iou = 0.3;
        for (ti, track) in self.tracks.iter().enumerate() {
            if track.last_box[5] != box_[5] || used.contains(&track.id) {
                continue;
            }
            let v = iou(box_, track.last_box);
            if v >= best_iou {
                best = Some(ti);
                best_iou = v;
            }
        }
        if best.is_some() {
            return best;
        }
        let mut best_dist = f64::INFINITY;
        for (ti, track) in self.tracks.iter().enumerate() {
            if track.last_box[5] != box_[5] || used.contains(&track.id) {
                continue;
            }
            // After a cut, an unrelated detection can share the previous
            // center. A large change of scale needs its own confirmation.
            let (old, new) = (diag(track.last_box), diag(box_));
            let smaller = old.min(new);
            if smaller * 2. < old.max(new) {
                continue;
            }
            let dist = center_dist(box_, track.last_box);
            if dist <= 0.75 * smaller && dist < best_dist {
                best = Some(ti);
                best_dist = dist;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_(x: f64, y: f64, conf: f64, size: f64) -> Box {
        [x, y, x + size, y + size, conf, 0.0]
    }
    fn b100() -> Box {
        box_(100.0, 100.0, 0.9, 20.0)
    }
    fn feed(
        t: &mut EncounterTracker,
        seq: u64,
        boxes: &[Box],
        pos: Option<(f64, f64)>,
        now: f64,
    ) -> (Vec<EncounterEvent>, BTreeSet<usize>) {
        t.update(seq, boxes, pos, Arc::new(vec![b'A']), 100, 100, now)
    }

    #[test]
    fn provisional_smoke_cannot_confirm_steal_a_vote_or_keep_a_track_alive() {
        let mut tracker = EncounterTracker::new();
        let mut step = |seq: u64, now: f64, boxes: &[Box]| {
            tracker.update_frame(
                seq,
                boxes,
                &[Vote::Provisional, Vote::Smoke][..boxes.len()],
                FrameMetadata {
                    pos: Some((41., 2.)),
                    height_m: None,
                    captured_at: std::time::Instant::now(),
                    received_at: SystemTime::now(),
                },
                Arc::new(vec![]),
                320,
                240,
                now,
            )
        };
        // A second model has a higher score but also a higher threshold.
        let uncertain = box_(10., 10., 0.61, 40.);
        let valid = box_(10., 10., 0.55, 40.);
        for seq in 1..=4 {
            let (events, indices) = step(seq, seq as f64 / 12., &[uncertain]);
            assert!(events.is_empty() && indices.is_empty());
        }
        for seq in 5..=7 {
            let (events, indices) = step(seq, seq as f64 / 12., &[uncertain, valid]);
            if seq < 7 {
                assert!(events.is_empty() && indices.is_empty());
            } else {
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].boxes, [valid]);
                assert_eq!(indices, BTreeSet::from([1]));
            }
        }
        assert_eq!(step(8, 1., &[uncertain]).1, BTreeSet::from([0]));
        for seq in 9..=12 {
            let (events, indices) = step(seq, seq as f64, &[uncertain]);
            assert!(events.is_empty() && indices.is_empty());
        }
        assert_eq!(tracker.live_tracks(), 0);
    }

    #[test]
    fn overlapping_smoke_votes_share_a_sighting_but_a_separate_plume_still_counts() {
        let mut tracker = EncounterTracker::new();
        let boxes = [
            box_(0., 0., 0.81, 100.),
            box_(35., 0., 0.89, 100.),
            box_(169., 0., 0.75, 100.),
        ];
        for seq in 1..=3 {
            let (events, indices) = tracker.update_frame(
                seq,
                &boxes,
                &[Vote::Smoke; 3],
                FrameMetadata {
                    pos: None,
                    height_m: None,
                    captured_at: std::time::Instant::now(),
                    received_at: SystemTime::now(),
                },
                Arc::new(vec![]),
                320,
                240,
                seq as f64 / 12.,
            );
            if seq < 3 {
                assert!(events.is_empty() && indices.is_empty());
            } else {
                assert_eq!(events.len(), 2);
                assert_eq!(indices, BTreeSet::from([1, 2]));
            }
        }
        assert_eq!(tracker.live_tracks(), 2);
    }

    #[test]
    fn nested_and_nearly_identical_boxes_keep_the_strongest_vote_and_original_index() {
        for duplicate in [[32., 1., 99., 100., 0.6, 0.], [2., 2., 102., 102., 0.6, 0.]] {
            let mut tracker = EncounterTracker::new();
            for seq in 1..=3 {
                let whole = box_(0., 0., 0.9, 100.);
                let (events, indices) = feed(
                    &mut tracker,
                    seq,
                    &[duplicate, whole],
                    None,
                    seq as f64 / 12.,
                );
                if seq == 3 {
                    assert_eq!(events.len(), 1);
                    assert_eq!(events[0].boxes, [whole]);
                    assert_eq!(indices, BTreeSet::from([1]));
                }
            }
        }
    }

    #[test]
    fn split_boxes_rejoining_the_whole_subject_do_not_confirm_a_second_sighting() {
        // Rounded DirectML detections from the field clip. A single animal
        // briefly splits in two, then the whole box returns alongside a part.
        let whole = [8., 13., 712., 478., 0.81, 2.];
        let mut tracker = EncounterTracker::new();
        for seq in 1..=3 {
            feed(&mut tracker, seq, &[whole], None, seq as f64 / 12.);
        }
        let frames = [
            [
                [309., 17., 719., 481., 0.51, 2.],
                [11., 13., 708., 478., 0.43, 2.],
            ],
            [
                [298., 12., 788., 475., 0.57, 2.],
                [1., 15., 347., 420., 0.36, 2.],
            ],
            [
                [285., 13., 722., 472., 0.56, 2.],
                [0., 15., 345., 416., 0.34, 2.],
            ],
            [
                [268., 13., 741., 473., 0.56, 2.],
                [0., 11., 671., 461., 0.27, 2.],
            ],
        ];
        for (seq, boxes) in (4..).zip(frames) {
            let (events, indices) = feed(&mut tracker, seq, &boxes, None, seq as f64 / 12.);
            assert!(events.is_empty());
            assert_eq!(indices, BTreeSet::from([0]));
        }
        assert_eq!(tracker.confirmed_tracks(), 1);
    }

    #[test]
    fn overlapping_neighbors_and_different_classes_still_confirm_separately() {
        let mut tracker = EncounterTracker::new();
        let a = box_(0., 0., 0.9, 100.);
        let b = box_(17., 0., 0.7, 100.);
        let mut c = a;
        c[5] = 1.;
        for seq in 1..=3 {
            let (events, indices) = feed(&mut tracker, seq, &[a, b, c], None, seq as f64 / 12.);
            if seq == 3 {
                assert_eq!(events.len(), 3);
                assert_eq!(indices, BTreeSet::from([0, 1, 2]));
            }
        }
    }

    #[test]
    fn a_new_scale_after_a_gap_cannot_inherit_a_previous_confirmation() {
        let mut tracker = EncounterTracker::new();
        for seq in 1..=3 {
            feed(
                &mut tracker,
                seq,
                &[box_(35., 35., 0.6, 30.)],
                None,
                seq as f64 / 12.,
            );
        }
        for seq in 4..=8 {
            feed(&mut tracker, seq, &[], None, seq as f64 / 12.);
        }
        for seq in 9..=11 {
            let (events, idx) = feed(
                &mut tracker,
                seq,
                &[box_(0., 0., 0.85, 100.)],
                None,
                seq as f64 / 12.,
            );
            if seq < 11 {
                assert!(events.is_empty() && idx.is_empty());
            } else {
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].kind, "new");
            }
        }
    }

    #[test]
    fn one_picture_is_not_three_sightings_and_classes_stay_separate() {
        let mut t = EncounterTracker::new();
        let a = b100();
        let mut b = a;
        b[5] = 1.;
        for _ in 0..3 {
            assert!(feed(&mut t, 1, &[a, a, a], None, 0.1).0.is_empty());
        }
        assert!(feed(&mut t, 2, &[b], None, 0.2).0.is_empty());
        assert!(feed(&mut t, 3, &[a], None, 0.3).0.is_empty());
        assert!(feed(&mut t, 4, &[b], None, 0.4).0.is_empty());
        assert_eq!(feed(&mut t, 5, &[b], None, 0.5).0[0].boxes, [b]);
    }

    #[test]
    fn camera_gap_without_empty_frames_cannot_complete_a_detection() {
        let mut t = EncounterTracker::new();
        for (i, at) in [0., 0.1, 10., 10.1].into_iter().enumerate() {
            assert!(feed(&mut t, i as u64 + 1, &[b100()], None, at).0.is_empty());
        }
        assert_eq!(feed(&mut t, 5, &[b100()], None, 10.2).0.len(), 1);
    }

    #[test]
    fn same_location_does_not_merge_different_classes() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        let p = Some((40., -3.));
        for n in 1..=7 {
            let mut a = b100();
            if n == 4 {
                feed(&mut t, n, &[], p, 10.);
                continue;
            }
            if n > 4 {
                a[5] = 1.;
            }
            events.extend(
                feed(
                    &mut t,
                    n,
                    &[a],
                    p,
                    (n as f64) * 0.1 + if n > 4 { 10. } else { 0. },
                )
                .0,
            );
        }
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.kind == "new"));
    }

    #[test]
    fn two_of_five_does_not_confirm() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        let mut conf = BTreeSet::new();
        for (i, has) in [true, false, true, false, false].into_iter().enumerate() {
            let boxes: &[Box] = if has { &[b100()] } else { &[] };
            let (out, c) = feed(&mut t, (i + 1) as u64, boxes, None, (i + 1) as f64 * 0.1);
            events.extend(out);
            conf = c;
        }
        assert!(events.is_empty());
        assert!(conf.is_empty());
    }

    #[test]
    fn three_of_five_confirms_once() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        let mut confirmed_by_seq = vec![];
        for (i, has) in [true, false, true, true, false].into_iter().enumerate() {
            let boxes: &[Box] = if has { &[b100()] } else { &[] };
            let (out, c) = feed(&mut t, (i + 1) as u64, boxes, None, (i + 1) as f64 * 0.1);
            events.extend(out);
            confirmed_by_seq.push(c);
        }
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "new");
        assert!(confirmed_by_seq[2].is_empty()); // seq 3: 2 de 5
        assert_eq!(confirmed_by_seq[3], BTreeSet::from([0])); // seq 4: 3 de 5
    }

    #[test]
    fn confirming_frame_without_a_fix_does_not_inherit_the_previous_position() {
        let mut t = EncounterTracker::new();
        feed(&mut t, 1, &[b100()], Some((3., -1.)), 0.1);
        feed(&mut t, 2, &[b100()], Some((3., -1.)), 0.2);
        let (events, _) = feed(&mut t, 3, &[b100()], None, 0.3);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].pos, None);
    }

    #[test]
    fn continuous_detection_never_repeats() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        let mut confirmed = BTreeSet::new();
        for i in 1..=10u64 {
            let (out, c) = feed(&mut t, i, &[b100()], None, i as f64 * 0.1);
            events.extend(out);
            confirmed = c;
        }
        assert_eq!(events.len(), 1);
        assert_eq!(confirmed, BTreeSet::from([0]));
        assert!(t.tracks[0].confirmed);
    }

    #[test]
    fn reappearing_within_8s_does_not_alert() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(feed(&mut t, i, &[b100()], None, i as f64 * 0.1).0);
        }
        events.extend(feed(&mut t, 4, &[b100()], None, 7.0).0); // dentro de la gracia
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn reappearing_after_8s_beyond_15m_is_new() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(feed(&mut t, i, &[b100()], Some((40.0, -3.0)), i as f64 * 0.1).0);
        }
        feed(&mut t, 4, &[], Some((40.0, -3.0)), 9.0); // cierra el track
        for i in 5..8u64 {
            events.extend(
                feed(
                    &mut t,
                    i,
                    &[b100()],
                    Some((40.001, -3.0)),
                    9.0 + i as f64 * 0.1,
                )
                .0,
            );
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, "new");
        assert_eq!(events[1].kind, "new");
        assert_ne!(events[0].encounter_id, events[1].encounter_id);
    }

    #[test]
    fn reappearing_after_8s_within_15m_and_90s_merges() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(feed(&mut t, i, &[b100()], Some((40.0, -3.0)), i as f64 * 0.1).0);
        }
        feed(&mut t, 4, &[], Some((40.0, -3.0)), 9.0);
        for i in 5..8u64 {
            events.extend(
                feed(
                    &mut t,
                    i,
                    &[b100()],
                    Some((40.00005, -3.0)),
                    9.0 + i as f64 * 0.1,
                )
                .0,
            );
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].kind, "merge");
        assert_eq!(events[1].encounter_id, events[0].encounter_id);
    }

    #[test]
    fn beyond_90s_within_15m_is_new() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(feed(&mut t, i, &[b100()], Some((40.0, -3.0)), i as f64 * 0.1).0);
        }
        feed(&mut t, 4, &[], Some((40.0, -3.0)), 9.0);
        for i in 5..8u64 {
            events.extend(
                feed(
                    &mut t,
                    i,
                    &[b100()],
                    Some((40.00005, -3.0)),
                    100.0 + i as f64 * 0.1,
                )
                .0,
            );
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].kind, "new");
    }

    #[test]
    fn two_simultaneous_tracks_come_out_together() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(
                feed(
                    &mut t,
                    i,
                    &[b100(), box_(500.0, 500.0, 0.9, 20.0)],
                    None,
                    i as f64 * 0.1,
                )
                .0,
            );
        }
        assert_eq!(events.len(), 2);
        assert_ne!(events[0].encounter_id, events[1].encounter_id);
    }

    fn confirm_at(
        t: &mut EncounterTracker,
        boxes: &[Box],
        lat: f64,
        start: f64,
    ) -> Vec<EncounterEvent> {
        let seq = t.last_seq.unwrap_or(0);
        let mut events = Vec::new();
        for i in 1..=3 {
            events.extend(feed(t, seq + i, boxes, Some((lat, -3.0)), start + i as f64 * 0.1).0);
        }
        events
    }

    #[test]
    fn one_closed_encounter_can_only_reopen_once_for_simultaneous_subjects() {
        let a = b100();
        let b = box_(500., 100., 0.8, 20.);
        for pair in [[a, b], [b, a]] {
            let mut t = EncounterTracker::new();
            let original = confirm_at(&mut t, &[a], 40., 0.)[0].encounter_id;
            let events = confirm_at(&mut t, &pair, 40., 10.);
            assert_eq!(events.len(), 2);
            assert_ne!(events[0].encounter_id, events[1].encounter_id);
            for event in &events {
                if event.boxes == [a] {
                    assert_eq!((event.kind, event.encounter_id), ("merge", original));
                } else {
                    assert_eq!(event.kind, "new");
                }
            }
            assert!(confirm_at(&mut t, &pair, 40., 11.).is_empty());
            let again = confirm_at(&mut t, &[pair[1], pair[0]], 40., 21.);
            assert_eq!(again.len(), 2);
            for event in again {
                let prev = events.iter().find(|e| e.boxes == event.boxes).unwrap();
                assert_eq!(
                    (event.kind, event.encounter_id),
                    ("merge", prev.encounter_id)
                );
            }
        }
    }

    #[test]
    fn reopened_track_keeps_its_id_after_long_continuation_and_another_gap() {
        let mut t = EncounterTracker::new();
        let original = confirm_at(&mut t, &[b100()], 40., 0.)[0].encounter_id;
        let reopened = confirm_at(&mut t, &[b100()], 40., 10.);
        assert_eq!(reopened[0].encounter_id, original);
        for n in 1..=13 {
            assert!(confirm_at(&mut t, &[b100()], 40., 10. + n as f64 * 7.).is_empty());
        }
        let again = confirm_at(&mut t, &[b100()], 40., 111.);
        assert_eq!((again[0].kind, again[0].encounter_id), ("merge", original));
        // The merge window runs from actual closure (last box + grace_s).
        let expired = confirm_at(&mut t, &[b100()], 40., 215.);
        assert_eq!(expired[0].kind, "new");
        assert_ne!(expired[0].encounter_id, original);
    }

    #[test]
    fn a_later_confirmation_cannot_reuse_an_active_encounter_id() {
        let mut t = EncounterTracker::new();
        let a = b100();
        let b = box_(500., 100., 0.8, 20.);
        let original = confirm_at(&mut t, &[a], 40., 0.)[0].encounter_id;
        assert_eq!(confirm_at(&mut t, &[a], 40., 10.)[0].encounter_id, original);
        let additional = confirm_at(&mut t, &[a, b], 40., 12.);
        assert_eq!(additional.len(), 1);
        assert_eq!(additional[0].kind, "new");
        assert_ne!(additional[0].encounter_id, original);
    }

    #[test]
    fn nearby_reappearances_use_the_closest_free_id_then_leave_the_zone() {
        let mut t = EncounterTracker::new();
        let a = b100();
        let b = box_(500., 100., 0.8, 20.);
        // A and B started 22 m apart. Both fixes are within 15 m of the
        // third fix, which is closer to B even though A closed first.
        let first = confirm_at(&mut t, &[a], 40., 0.)[0].encounter_id;
        let second = confirm_at(&mut t, &[b], 40.00020, 10.)[0].encounter_id;
        assert_ne!(first, second);
        let back = confirm_at(&mut t, &[b], 40.00012, 20.);
        assert_eq!((back[0].kind, back[0].encounter_id), ("merge", second));
        let other = confirm_at(&mut t, &[a, b], 40.00012, 22.);
        assert_eq!((other[0].kind, other[0].encounter_id), ("merge", first));
        let away = confirm_at(&mut t, &[a], 40.001, 32.);
        assert_eq!(away[0].kind, "new");
        assert!(![first, second].contains(&away[0].encounter_id));
    }

    #[test]
    fn no_position_never_merges_by_distance() {
        let mut t = EncounterTracker::new();
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(feed(&mut t, i, &[b100()], None, i as f64 * 0.1).0);
        }
        feed(&mut t, 4, &[], None, 9.0);
        for i in 5..8u64 {
            events.extend(
                feed(
                    &mut t,
                    i,
                    &[b100()],
                    Some((40.0, -3.0)),
                    9.0 + i as f64 * 0.1,
                )
                .0,
            );
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].kind, "new");
    }

    #[test]
    fn haversine_known_distance() {
        let d = haversine_m((0.0, 0.0), (0.001, 0.0));
        assert!((d - 111.19).abs() < 1.0, "d={d}");
    }

    #[test]
    fn event_keeps_the_confirming_frame() {
        let mut t = EncounterTracker::new();
        let frame_a = Arc::new(vec![1, 2, 3]);
        let frame_b = Arc::new(vec![4, 5, 6]);
        let mut events = vec![];
        for i in 1..=3u64 {
            events.extend(
                t.update(
                    i,
                    &[b100()],
                    None,
                    frame_a.clone(),
                    100,
                    100,
                    i as f64 * 0.1,
                )
                .0,
            );
        }
        t.update(4, &[b100()], None, frame_b, 100, 100, 0.4);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].rgb, frame_a);
    }

    #[test]
    fn update_returns_confirmed_indices() {
        let mut t = EncounterTracker::new();
        for i in 1..=3u64 {
            feed(&mut t, i, &[b100()], None, i as f64 * 0.1);
        }
        let (_, confirmed) = feed(
            &mut t,
            4,
            &[b100(), box_(500.0, 500.0, 0.9, 20.0)],
            None,
            0.4,
        );
        assert_eq!(confirmed, BTreeSet::from([0])); // la segunda caja acaba de nacer
    }
}
