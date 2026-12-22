//! What is computed about a plan away from the app's thread: the terrain under
//! it, the official zones it touches and what the upload seal needs.
use super::*;
use cometa_core::atlas::dem::ZoneGround;
use cometa_core::enaire::{self, UploadSeal, ZoneState};
use cometa_core::mission_plan::Waypoint;
use std::sync::Arc;

/// Columns of the profile the page draws.
const COLUMNS: usize = 600;

/// Everything a survey depends on. A result for another key is never shown.
#[derive(Clone, PartialEq)]
pub(crate) struct Key {
    plan: u64,
    terrain: u64,
    home: Option<[u64; 2]>,
    margin: u64,
    layer: Option<(String, u64, usize)>,
    day: chrono::NaiveDate,
}

/// One column of the profile.
#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub dist: f64,
    pub ground: Option<f64>,
    pub route: Option<f64>,
    /// Closer to the ground than the margin.
    pub low: bool,
    pub at: [f64; 2],
}

/// A point whose leg passes under the margin, and by how much it clears.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Low {
    pub point: usize,
    pub clearance: f64,
}

pub(crate) struct Survey {
    key: Key,
    pub columns: Vec<Column>,
    /// The terrain of the simulator: drawn, never checked against.
    pub example: bool,
    /// No installed heights reach any point of the plan.
    pub no_terrain: bool,
    pub low: Vec<Low>,
    legs: Vec<enaire::LegDem>,
    ground: Option<ZoneGround>,
    pub zones: Vec<String>,
}

/// What the pilot was shown before sending the plan to the aircraft.
pub(crate) struct Review {
    pub id: u64,
    seal: UploadSeal,
    pub state: ZoneState,
}

#[derive(Default)]
pub(crate) struct Desk {
    pub done: Option<Survey>,
    job: Option<(Key, JoinHandle<(Survey, TerrainProfile)>)>,
    /// Goes up with every new result, so the page fetches the profile again.
    pub rev: u64,
    pub review: Option<Review>,
    reviews: u64,
}

impl Desk {
    #[cfg(test)]
    pub(crate) fn computing(&self) -> bool {
        self.job.is_some()
    }
}

type Layer = Option<Arc<enaire::Dataset>>;

fn key(studio: &MapStudio, home: Option<Point>, data: &Layer) -> Key {
    Key {
        plan: studio.plan_rev,
        terrain: studio.dem_generation,
        home: home.map(|p| p.map(f64::to_bits)),
        margin: studio.clearance_margin_m.to_bits(),
        layer: data
            .as_ref()
            .map(|d| (d.downloaded.clone(), d.discarded, d.zones.len())),
        day: chrono::Utc::now().date_naive(),
    }
}

impl MapStudio {
    /// Starts a survey when anything it depends on changed and collects it.
    /// True on the turn a result arrives.
    pub(crate) fn poll_survey(&mut self, home: Option<Point>, data: Layer) -> bool {
        let stale = |s: &Survey| s.key != key(self, home, &data);
        if self.survey.done.as_ref().is_some_and(stale) {
            self.forget_survey();
        }
        let now = key(self, home, &data);
        let mut landed = false;
        if self
            .survey
            .job
            .as_ref()
            .is_some_and(|(_, j)| j.is_finished())
        {
            let (asked, job) = self.survey.job.take().unwrap();
            match job.join() {
                Ok((survey, profile)) if asked == now => {
                    self.profile = profile;
                    self.survey.done = Some(survey);
                    self.survey.rev += 1;
                    landed = true;
                }
                // Outdated: the next turn asks again.
                Ok(_) => {}
                Err(_) => self.error = "No se pudo calcular el perfil".into(),
            }
        }
        // One survey in flight: edits made while it reads tiles wait for it.
        if self.survey.done.is_some() || self.survey.job.is_some() {
            return landed;
        }
        // Choosing may move to other heights: the key is taken after.
        self.choose_dem();
        let now = key(self, home, &data);
        let plan = self.active_plan.clone();
        let pack = self.dem_store.as_ref().map(|s| s.path().to_owned());
        let margin = self.clearance_margin_m;
        let asked = now.clone();
        let job = std::thread::Builder::new()
            .name("cometa-terrain".into())
            .spawn(move || run(asked, &plan, pack.as_deref(), home, data, margin));
        match job {
            Ok(job) => self.survey.job = Some((now, job)),
            Err(_) => self.error = "No se pudo calcular el perfil".into(),
        }
        landed
    }

    /// The points changed: whatever was computed no longer describes them.
    pub(crate) fn touched(&mut self) {
        self.plan_rev += 1;
        self.forget_survey();
    }

    fn forget_survey(&mut self) {
        self.profile = TerrainProfile::default();
        self.survey.done = None;
        self.survey.review = None;
    }

    /// The survey of exactly what is on screen now, if it is already there.
    pub(crate) fn current_survey(&self, home: Option<Point>, data: &Layer) -> Option<&Survey> {
        let now = key(self, home, data);
        self.survey.done.as_ref().filter(|s| s.key == now)
    }

    /// Seals the plan as it is now. The zones are assessed again each time:
    /// schedules change by the hour.
    fn seal(&self, home: Option<Point>, data: &Layer) -> Option<(UploadSeal, ZoneState)> {
        let survey = self.current_survey(home, data)?;
        let points = seal_points(&self.active_plan.waypoints);
        let state =
            assess(data, &points, home, survey.ground).map_or(ZoneState::Unchecked, |a| a.state);
        let fingerprint = data
            .as_ref()
            .map(|d| d.layer_fingerprint())
            .unwrap_or([0; 32]);
        let seal = enaire::mission_seal(
            &points,
            enaire::LayerSeal {
                downloaded: data.as_ref().map_or("", |d| d.downloaded.as_str()),
                fingerprint: &fingerprint,
                discarded: data.as_ref().map_or(0, |d| d.discarded),
            },
            &survey.legs,
            state,
            home,
        );
        Some((seal, state))
    }

    /// First step of the upload: remembers what the pilot is about to read.
    pub(crate) fn review(&mut self, home: Option<Point>, data: &Layer) -> bool {
        let Some((seal, state)) = self.seal(home, data) else {
            return false;
        };
        self.survey.reviews += 1;
        self.survey.review = Some(Review {
            id: self.survey.reviews,
            seal,
            state,
        });
        true
    }

    /// Second step, at the last moment: the reviewed plan, layer and terrain
    /// are still the ones about to be sent. A review is good for one try.
    pub(crate) fn still_reviewed(&mut self, id: u64, home: Option<Point>, data: &Layer) -> bool {
        let Some(review) = self.survey.review.take().filter(|r| r.id == id) else {
            return false;
        };
        self.seal(home, data)
            .is_some_and(|(seal, _)| seal == review.seal)
    }
}

fn seal_points(waypoints: &[Waypoint]) -> Vec<enaire::SealPoint> {
    waypoints
        .iter()
        .map(|wp| enaire::SealPoint {
            lat: wp.lat,
            lon: wp.lon,
            alt_m: wp.alt_m,
            hold_s: wp.hold_s,
            photo: wp.photo,
        })
        .collect()
}

// shortcut: runs on the app's thread when the pilot reviews and when they send,
// on the ground and disarmed. Move it to a thread if thousands of points against
// the whole national layer are ever felt there.
fn assess(
    data: &Layer,
    points: &[enaire::SealPoint],
    home: Option<Point>,
    ground: Option<ZoneGround>,
) -> Option<enaire::Assessment> {
    let data = data.as_ref().filter(|_| !points.is_empty())?;
    let mut samples: Vec<enaire::FixSample> = points
        .iter()
        .map(|p| enaire::FixSample {
            lat: p.lat,
            lon: p.lon,
            height_m: Some(p.alt_m),
            datum: enaire::CraftDatum::Agl,
            role: enaire::SampleRole::Craft,
        })
        .collect();
    if let Some([lat, lon]) = home {
        samples.push(enaire::FixSample {
            lat,
            lon,
            height_m: None,
            datum: enaire::CraftDatum::Unknown,
            role: enaire::SampleRole::Home,
        });
    }
    let now = chrono::Utc::now();
    Some(enaire::assess(
        data,
        &samples,
        enaire::AssessQuery {
            now,
            today: now.date_naive(),
            ground,
            from_ip: false,
        },
    ))
}

fn midpoints(waypoints: &[Waypoint]) -> Vec<Point> {
    match waypoints {
        [only] => vec![[only.lat, only.lon]],
        _ => waypoints
            .windows(2)
            .map(|w| [(w[0].lat + w[1].lat) * 0.5, (w[0].lon + w[1].lon) * 0.5])
            .collect(),
    }
}

fn quantize_px(metres: f64) -> u32 {
    if !metres.is_finite() || metres <= 0.0 {
        return 0;
    }
    (metres * 100.0).round().min(u32::MAX as f64) as u32
}

fn run(
    key: Key,
    plan: &MissionPlan,
    pack: Option<&Path>,
    home: Option<Point>,
    data: Layer,
    margin: f64,
) -> (Survey, TerrainProfile) {
    let mut store = pack.and_then(|path| DemStore::open(path).ok());
    let points = &plan.waypoints;
    let mut profile = TerrainProfile::default();
    let mut columns = Vec::new();
    let mut example = false;
    if let (Some(store), Some(first)) = (store.as_mut(), points.first()) {
        let origin = home.unwrap_or([first.lat, first.lon]);
        profile = plan.terrain_profile(store, origin, margin);
        let route: Vec<Point> = points.iter().map(|w| [w.lat, w.lon]).collect();
        let places = store.profile(&route, 25.);
        columns = thin(
            profile
                .points
                .iter()
                .zip(&places)
                .map(|(p, at)| Column {
                    dist: p.dist_m,
                    ground: p.ground_m,
                    route: p.planned_m,
                    low: p
                        .planned_m
                        .zip(p.ground_m)
                        .is_some_and(|(alt, ground)| alt - ground < margin),
                    at: [at.lon, at.lat],
                })
                .collect(),
        );
    } else {
        // Display only: no origin, no clearances.
        for [dist, ground] in plans::example_profile(points) {
            example = true;
            columns.push(Column {
                dist,
                ground: Some(ground),
                route: None,
                low: false,
                at: at_distance(points, dist),
            });
        }
        columns = thin(columns);
    }
    let legs = midpoints(points)
        .into_iter()
        .map(|[lat, lon]| {
            let ground = store
                .as_mut()
                .filter(|_| lat.is_finite() && lon.is_finite())
                .map(|s| s.zone_ground(lat, lon));
            enaire::LegDem {
                craft: enaire::CraftDatum::Agl,
                dem_datum: ground.map_or("", |_| cometa_core::atlas::dem::VERTICAL_DATUM),
                metres_per_px_q: ground.map_or(0, |g| quantize_px(g.metres_per_px)),
                missing: ground.is_none_or(|g| g.missing_tile),
            }
        })
        .collect();
    let ground = store
        .as_mut()
        .zip(midpoints(points).first().copied())
        .map(|(s, [lat, lon])| s.zone_ground(lat, lon));
    let assessment = assess(&data, &seal_points(points), home, ground);
    let zones = assessment
        .iter()
        .flat_map(|a| &a.hits)
        .map(|hit| hit.title.clone())
        .collect();
    let survey = Survey {
        key,
        columns,
        example,
        no_terrain: store.is_none() && !points.is_empty(),
        low: profile
            .warnings
            .iter()
            .map(|w| Low {
                point: w.index,
                clearance: w.clearance_m,
            })
            .collect(),
        legs,
        ground,
        zones,
    };
    (survey, profile)
}

/// Where the route is after so many metres: longitude, latitude.
fn at_distance(points: &[Waypoint], dist: f64) -> [f64; 2] {
    let along = plans::distances(points);
    let i = along
        .partition_point(|d| *d < dist)
        .clamp(1, points.len() - 1);
    let (a, b) = (&points[i - 1], &points[i]);
    let leg = along[i] - along[i - 1];
    let t = if leg > 0. {
        (dist - along[i - 1]) / leg
    } else {
        0.
    };
    [a.lon + (b.lon - a.lon) * t, a.lat + (b.lat - a.lat) * t]
}

/// At most `COLUMNS` columns along the route. Each keeps its closest approach
/// to the ground, and a gap in the data stays a gap.
fn thin(columns: Vec<Column>) -> Vec<Column> {
    if columns.len() <= COLUMNS {
        return columns;
    }
    let total = columns.last().map_or(0., |c| c.dist).max(1.);
    let slot = |c: &Column| ((c.dist / total) * (COLUMNS - 1) as f64) as usize;
    let clearance = |c: &Column| match c.route.zip(c.ground) {
        Some((route, ground)) => route - ground,
        None => f64::NEG_INFINITY,
    };
    let mut out: Vec<Column> = Vec::with_capacity(COLUMNS);
    let mut last = usize::MAX;
    for column in columns {
        let here = slot(&column);
        if here != last {
            last = here;
            out.push(column);
        } else if let Some(kept) = out.last_mut() {
            if clearance(&column) < clearance(kept) {
                let low = kept.low || column.low;
                *kept = column;
                kept.low = low;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_profile_keeps_its_closest_approach_and_its_gaps() {
        let columns: Vec<Column> = (0..5_000)
            .map(|i| Column {
                dist: f64::from(i),
                ground: (i != 4_000).then_some(if i == 1_234 { 45. } else { 0. }),
                route: Some(50.),
                low: i == 1_234,
                at: [0.; 2],
            })
            .collect();
        let out = thin(columns);
        assert!(out.len() <= COLUMNS && out.windows(2).all(|w| w[0].dist < w[1].dist));
        assert!(out.iter().any(|c| c.low && c.ground == Some(45.)));
        assert!(out.iter().any(|c| c.ground.is_none()));
    }
}
