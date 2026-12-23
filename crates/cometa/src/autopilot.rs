//! What a practice exercise can start from. Nothing here reaches a flight
//! driver: an exercise only ever moves the simulator.
use cometa_core::demo_guide::{orient, End, Guide, SearchArea, Task, Vertex};
use cometa_core::demo_sim::{Pose, Sim, SimConfig, START_YAW};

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
    Simulator,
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
    /// The manual exercise is chosen instead of a guided task.
    pub(crate) drill: bool,
    /// A shape being drawn. The area keeps its own until it is used.
    pub(crate) draft: Option<Draft>,
    pub(crate) last_drill: Option<u32>,
    /// The last dry run, and what it was run for.
    pub(crate) rehearsed: Option<(Key, Run)>,
}

/// Where the grid of the clearing falls in the scene, turned as the drone is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    origin: [f64; 2],
    /// Radians, clockwise from north.
    pub(crate) heading: f64,
    home: [f64; 2],
}

impl Frame {
    pub(crate) fn new(pose: &Pose) -> Self {
        Self {
            origin: [pose.e, pose.n],
            heading: (pose.yaw - START_YAW).to_radians(),
            home: pose.home,
        }
    }

    /// Scene metres of a point given relative to the start, as the drone faces.
    pub(crate) fn scene(&self, local: [f64; 2]) -> [f64; 2] {
        let [e, n] = orient(local, self.heading);
        [self.origin[0] + e, self.origin[1] + n]
    }

    /// `[lon, lat]` of a scene point, for the map.
    pub(crate) fn place(&self, [e, n]: [f64; 2]) -> [f64; 2] {
        let [lat, lon] = self.home;
        let metres = 111_320.;
        let round = |v: f64| (v * 1e7).round() / 1e7;
        [
            round(lon + e / (metres * lat.to_radians().cos())),
            round(lat + n / metres),
        ]
    }

    /// The other way round: a place of the map in the grid's own metres.
    pub(crate) fn local(&self, [lon, lat]: [f64; 2]) -> [f64; 2] {
        let metres = 111_320.;
        let east = (lon - self.home[1]) * metres * self.home[0].to_radians().cos();
        let north = (lat - self.home[0]) * metres;
        orient(
            [east - self.origin[0], north - self.origin[1]],
            -self.heading,
        )
    }

    pub(crate) fn key(&self) -> [i64; 3] {
        [
            (self.origin[0] * 2.).round() as i64,
            (self.origin[1] * 2.).round() as i64,
            self.heading.to_degrees().round() as i64,
        ]
    }
}

pub(crate) type Key = (Task, SearchArea, [i64; 3]);

/// What a manoeuvre would do if it started now: the simulator, run ahead.
#[derive(Clone)]
pub(crate) struct Run {
    pub(crate) path: Vec<[f64; 2]>,
    pub(crate) reference: Vec<[f64; 2]>,
    pub(crate) seconds: f64,
    /// The highest the drone gets above the ground.
    pub(crate) height: f64,
    pub(crate) end: Option<End>,
    pub(crate) passes: Option<(usize, usize)>,
}

impl Run {
    pub(crate) fn new(task: Task, area: SearchArea, mut sim: Sim, cfg: &SimConfig) -> Self {
        const STEP: f64 = 1. / 20.;
        let mut guide = Guide::with_area(task, &sim, area);
        while guide.end().is_none() {
            let input = guide.step(&sim, STEP);
            sim.step(STEP, &input, cfg);
            guide.after_step(&sim);
        }
        let samples = guide.samples();
        Self {
            path: samples.iter().map(|s| s.drone).collect(),
            reference: samples.iter().map(|s| s.target).collect(),
            seconds: guide.elapsed(),
            height: samples.iter().map(|s| s.height).fold(0., f64::max),
            end: guide.end(),
            passes: guide.coverage(),
        }
    }
}

/// Why the last touch on the grid did nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Refused {
    Outside,
    Taken(usize),
    Full,
}

/// A polygon being drawn on the grid of the clearing. Mouse, keys and gamepad
/// all end here.
pub(crate) struct Draft {
    pub(crate) points: Vec<Vertex>,
    pub(crate) cursor: Vertex,
    pub(crate) refused: Option<Refused>,
}

impl Draft {
    pub(crate) fn new(area: SearchArea) -> Self {
        Self {
            points: area.vertices().map(<[_]>::to_vec).unwrap_or_default(),
            cursor: [4, 10],
            refused: None,
        }
    }

    /// The crossing point of the grid closest to a place in the clearing.
    fn snap([x, y]: [f64; 2]) -> Option<Vertex> {
        let [wide, deep] = SearchArea::GRID.map(f64::from);
        let (x, y) = (x + 4.5, y - 0.5);
        // A finger that misses the edge by a metre still means the edge.
        ((-1. ..=wide + 1.).contains(&x) && (-1. ..=deep + 1.).contains(&y)).then(|| {
            [
                x.round().clamp(0., wide) as u8,
                y.round().clamp(0., deep) as u8,
            ]
        })
    }

    pub(crate) fn tap(&mut self, local: [f64; 2]) {
        match Self::snap(local) {
            Some(vertex) => {
                self.cursor = vertex;
                self.add();
            }
            None => self.refused = Some(Refused::Outside),
        }
    }

    pub(crate) fn add(&mut self) {
        self.refused = if let Some(at) = self.points.iter().position(|&p| p == self.cursor) {
            Some(Refused::Taken(at))
        } else if self.points.len() == SearchArea::MAX_VERTICES {
            Some(Refused::Full)
        } else {
            self.points.push(self.cursor);
            None
        };
    }

    pub(crate) fn drag(&mut self, at: usize, local: [f64; 2]) {
        let moved = Self::snap(local);
        match (moved, self.points.get_mut(at)) {
            (Some(vertex), Some(point)) => {
                *point = vertex;
                self.cursor = vertex;
                self.refused = None;
            }
            _ => self.refused = Some(Refused::Outside),
        }
    }

    pub(crate) fn step(&mut self, dx: i32, dy: i32) {
        let along =
            |at: u8, by: i32, most: u8| by.saturating_add(at.into()).clamp(0, most.into()) as u8;
        self.cursor = [
            along(self.cursor[0], dx, SearchArea::GRID[0]),
            along(self.cursor[1], dy, SearchArea::GRID[1]),
        ];
        self.refused = None;
    }

    pub(crate) fn undo(&mut self) {
        self.points.pop();
        self.refused = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::demo_sim::Sim;

    fn frame(heading: f64) -> Frame {
        let mut pose = Sim::new(&cometa_core::demo::demo_snapshot()).pose();
        pose.yaw = START_YAW + heading.to_degrees();
        Frame::new(&pose)
    }

    #[test]
    fn the_same_touches_draw_the_same_area_at_any_heading() {
        for heading in [0., std::f64::consts::FRAC_PI_2, -0.77] {
            let frame = frame(heading);
            let mut draft = Draft::new(SearchArea::FULL);
            for vertex in [[0, 0], [9, 0], [9, 8], [0, 8]] {
                let place = frame.place(frame.scene(SearchArea::local(vertex)));
                draft.tap(frame.local(place));
            }
            assert_eq!(draft.points, [[0, 0], [9, 0], [9, 8], [0, 8]]);
            assert_eq!(
                SearchArea::polygon(&draft.points).unwrap().square_metres(),
                72.
            );
        }
    }

    #[test]
    fn keys_stay_in_the_grid_and_refusals_say_why() {
        let mut draft = Draft::new(SearchArea::FULL);
        assert!(draft.points.is_empty() && draft.cursor == [4, 10]);
        draft.step(-20, i32::MAX);
        assert_eq!(draft.cursor, [0, 20]);
        draft.add();
        draft.add();
        assert_eq!(draft.refused, Some(Refused::Taken(0)));
        draft.tap([20., 3.]);
        assert_eq!(draft.refused, Some(Refused::Outside));
        for x in 1..8 {
            draft.tap(SearchArea::local([x, 1]));
        }
        assert_eq!(draft.points.len(), SearchArea::MAX_VERTICES);
        draft.tap(SearchArea::local([9, 9]));
        assert_eq!(draft.refused, Some(Refused::Full));
        draft.undo();
        assert_eq!((draft.points.len(), draft.refused), (7, None));
        draft.drag(0, SearchArea::local([2, 6]));
        assert_eq!(draft.points[0], [2, 6]);
    }

    #[test]
    fn the_dry_run_says_whether_the_whole_area_can_be_searched() {
        let start = Sim::new(&cometa_core::demo::demo_snapshot());
        let cfg = SimConfig {
            gain: 1.,
            batt_land_soc: 10,
            geofence_alt_m: 120.,
            geofence_dist_m: 500.,
            geofence_land: false,
        };
        let run = Run::new(Task::Search, SearchArea::FULL, start.clone(), &cfg);
        assert_eq!((run.end, run.passes), (Some(End::Complete), Some((5, 5))));
        assert!(run.seconds > 10. && run.seconds < 45. && run.height > 9.);
        let follow = Run::new(Task::Follow, SearchArea::FULL, start, &cfg);
        assert_eq!(follow.end, Some(End::Complete));
    }
}
