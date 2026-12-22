//! Areas live in the clearing of the practice scene. No geographic coordinates.
//! The strips describe a planned traversal, never camera coverage.
use super::{SCAN_OFFSET_M, STRIP_M};

pub type Vertex = [u8; 2];
type Segment = [[f64; 2]; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaError {
    VertexCount,
    Outside,
    Repeated,
    Crossing,
    TooNarrow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Rectangle {
        width: u8,
        rows: u8,
    },
    Polygon {
        points: [Vertex; SearchArea::MAX_VERTICES],
        len: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchArea(Shape);

impl Default for SearchArea {
    fn default() -> Self {
        Self::FULL
    }
}

impl SearchArea {
    pub const MAX_VERTICES: usize = 8;
    pub const GRID: Vertex = [9, 20];
    pub const FULL: Self = Self::rectangle(9, 5);
    pub const ALL: [Self; 3] = [Self::rectangle(6, 3), Self::rectangle(8, 4), Self::FULL];

    const fn rectangle(width: u8, rows: u8) -> Self {
        Self(Shape::Rectangle { width, rows })
    }

    pub fn resized(self, width_m: f64, depth_m: f64) -> Self {
        if !width_m.is_finite() || !depth_m.is_finite() {
            return self;
        }
        Self::rectangle(
            width_m.round().clamp(4., 9.) as u8,
            (depth_m / STRIP_M as f64).round().clamp(2., 5.) as u8,
        )
    }

    /// The caller supplies an open ring. The implicit closing edge is validated too.
    pub fn polygon(vertices: &[Vertex]) -> Result<Self, AreaError> {
        let n = vertices.len();
        if !(3..=Self::MAX_VERTICES).contains(&n) {
            return Err(AreaError::VertexCount);
        }
        for (i, &v) in vertices.iter().enumerate() {
            if v[0] > Self::GRID[0] || v[1] > Self::GRID[1] {
                return Err(AreaError::Outside);
            }
            if vertices[..i].contains(&v) {
                return Err(AreaError::Repeated);
            }
        }
        if Self::crossing(vertices).is_some() {
            return Err(AreaError::Crossing);
        }
        let mut points = [[0, 0]; Self::MAX_VERTICES];
        points[..n].copy_from_slice(vertices);
        let area = Self(Shape::Polygon {
            points,
            len: n as u8,
        });
        // Reject untraversable shapes at edit time. Do not silently substitute
        // a rectangle or omit a narrow band while reporting completion.
        area.plan()?;
        Ok(area)
    }

    /// The first two edges of the closed ring that cross or fold back, each
    /// named by the vertex it starts at, so the editor can point at them.
    pub fn crossing(vertices: &[Vertex]) -> Option<[usize; 2]> {
        let n = vertices.len();
        for i in 0..n {
            let a = vertices[i];
            let b = vertices[(i + 1) % n];
            let c = vertices[(i + 2) % n];
            if side(a, b, c) == 0 && !between(a, c, b) {
                return Some([i, (i + 1) % n]);
            }
            for j in i + 2..n {
                if i == 0 && j + 1 == n {
                    continue;
                }
                if intersects(a, b, vertices[j], vertices[(j + 1) % n]) {
                    return Some([i, j]);
                }
            }
        }
        None
    }

    pub fn vertices(&self) -> Option<&[Vertex]> {
        match &self.0 {
            Shape::Rectangle { .. } => None,
            Shape::Polygon { points, len } => Some(&points[..usize::from(*len)]),
        }
    }

    pub fn local([x, y]: Vertex) -> [f64; 2] {
        [f64::from(x) - 4.5, f64::from(y) + 0.5]
    }

    pub fn dimensions(self) -> (usize, usize) {
        let [[x, y], _, [u, v], _] = self.corners();
        ((u - x) as usize, (v - y) as usize)
    }

    /// Bounding box, including for concave shapes. Use outline for drawing.
    pub fn corners(self) -> [[f64; 2]; 4] {
        let (left, right, bottom, top) = match self.0 {
            Shape::Rectangle { width, rows } => {
                let half = f64::from(width) / 2.;
                (-half, half, 0.5, 0.5 + f64::from(rows) * STRIP_M as f64)
            }
            Shape::Polygon { .. } => {
                let mut bounds = (4.5_f64, -4.5_f64, 20.5_f64, 0.5_f64);
                for &pt in self.vertices().unwrap() {
                    let [x, y] = Self::local(pt);
                    bounds = (
                        bounds.0.min(x),
                        bounds.1.max(x),
                        bounds.2.min(y),
                        bounds.3.max(y),
                    );
                }
                bounds
            }
        };
        [[left, bottom], [right, bottom], [right, top], [left, top]]
    }

    pub fn outline(self) -> Vec<[f64; 2]> {
        match self.vertices() {
            Some(points) => points.iter().copied().map(Self::local).collect(),
            None => self.corners().to_vec(),
        }
    }

    pub fn square_metres(self) -> f64 {
        let ring = self.outline();
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
            .sum::<f64>()
            .abs()
            / 2.
    }

    fn plan(self) -> Result<Vec<Segment>, AreaError> {
        if let Shape::Rectangle { width, rows } = self.0 {
            return Ok((0..rows)
                .map(|row| {
                    let half = f64::from(width) * if row % 2 == 0 { 0.5 } else { -0.5 };
                    let y = SCAN_OFFSET_M + f64::from(row) * STRIP_M as f64;
                    [[-half, y], [half, y]]
                })
                .collect());
        }
        let ring = self.outline();
        let [[_, start], _, [_, end], _] = self.corners();
        let bands = ((end - start) / STRIP_M as f64).ceil() as usize;
        let mut result = Vec::new();
        for row in 0..bands {
            // Prefer the centre of each band. Move toward its wider end for a
            // pointed tip. Avoid vertex heights, which can create tangencies.
            let line = [0.5, 0.25, 0.75]
                .into_iter()
                .find_map(|offset| {
                    let mut y = start + (end - start) * (row as f64 + offset) / bands as f64;
                    if ring.iter().any(|pt| (pt[1] - y).abs() < 1e-8) {
                        y += 0.125;
                    }
                    let mut xs = Vec::new();
                    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                        if (a[1] < y) != (b[1] < y) {
                            let (lo, hi) = if a[1] < b[1] { (a, b) } else { (b, a) };
                            xs.push(lo[0] + (hi[0] - lo[0]) * (y - lo[1]) / (hi[1] - lo[1]));
                        }
                    }
                    xs.sort_by(f64::total_cmp);
                    // Each end has a 0.6 m tolerance in the simulator. The two
                    // acceptance discs must be disjoint.
                    if xs.is_empty()
                        || !xs.len().is_multiple_of(2)
                        || xs.as_chunks::<2>().0.iter().any(|p| p[1] - p[0] < 1.5)
                    {
                        return None;
                    }
                    if row % 2 == 1 {
                        xs.reverse();
                    }
                    Some((y, xs))
                })
                .ok_or(AreaError::TooNarrow)?;
            // A concave notch splits a row. Do not join the two passes or
            // count travel across the excluded part as a searched strip.
            for pair in line.1.as_chunks::<2>().0 {
                result.push([[pair[0], line.0], [pair[1], line.0]]);
            }
        }
        if result.is_empty() {
            return Err(AreaError::TooNarrow);
        }
        Ok(result)
    }

    pub fn strips(self) -> impl ExactSizeIterator<Item = Segment> {
        self.plan()
            .expect("only validated practice areas are constructible")
            .into_iter()
    }

    pub fn rows(self) -> usize {
        self.strips().len()
    }
}

impl std::fmt::Display for SearchArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.vertices().is_some() {
            write!(f, "{} m²", self.square_metres())
        } else {
            let (width, depth) = self.dimensions();
            write!(f, "{width} × {depth} m")
        }
    }
}

fn side(a: Vertex, b: Vertex, p: Vertex) -> i32 {
    let [x, y] = a.map(i32::from);
    (i32::from(b[0]) - x) * (i32::from(p[1]) - y) - (i32::from(b[1]) - y) * (i32::from(p[0]) - x)
}

fn between(a: Vertex, b: Vertex, p: Vertex) -> bool {
    (0..2).all(|i| (a[i].min(b[i])..=a[i].max(b[i])).contains(&p[i]))
}

fn intersects(a: Vertex, b: Vertex, c: Vertex, d: Vertex) -> bool {
    let (u, v, w, z) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
    (u * v < 0 && w * z < 0)
        || (u == 0 && between(a, b, c))
        || (v == 0 && between(a, b, d))
        || (w == 0 && between(c, d, a))
        || (z == 0 && between(c, d, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_validation_includes_the_implicit_closing_edge() {
        use AreaError::*;
        for (ring, error) in [
            (&[[0, 0], [1, 1]][..], VertexCount),
            (&[[0, 0]; 9], VertexCount),
            (&[[0, 0], [10, 0], [8, 20]], Outside),
            (&[[0, 0], [9, 0], [8, 21]], Outside),
            (&[[0, 0], [9, 0], [0, 20], [0, 0]], Repeated),
            (&[[0, 0], [9, 0], [4, 0], [4, 8]], Crossing),
            (&[[0, 0], [3, 3], [6, 0], [9, 4], [0, 4], [3, 3]], Repeated),
            (&[[0, 0], [0, 8], [9, 0], [9, 8]], Crossing),
            (&[[0, 0], [3, 3], [0, 6], [6, 6]], Crossing),
            (&[[0, 0], [1, 0], [1, 20], [0, 20]], TooNarrow),
        ] {
            assert_eq!(SearchArea::polygon(ring), Err(error), "{ring:?}");
        }
        let tie = [[0, 0], [0, 8], [9, 0], [9, 8]];
        assert_eq!(SearchArea::crossing(&tie), Some([1, 3]));
        assert_eq!(SearchArea::crossing(&[[0, 0], [9, 0], [9, 8]]), None);
    }

    #[test]
    fn concavity_splits_strips_and_is_independent_of_vertex_order() {
        let mut ring = [
            [0, 0],
            [9, 0],
            [9, 16],
            [6, 16],
            [6, 7],
            [3, 7],
            [3, 16],
            [0, 16],
        ];
        let area = SearchArea::polygon(&ring).unwrap();
        assert_eq!(area.dimensions(), (9, 16));
        assert_eq!(area.square_metres(), 117.);
        assert_eq!(area.rows(), 6);
        for [[x, y], [u, v]] in area.strips() {
            assert_eq!(y, v);
            assert!((x - u).abs() >= 1.5);
            assert!(y < 7.5 || x.min(u) >= 1.5 || x.max(u) <= -1.5);
        }
        for _ in 0..ring.len() {
            ring.rotate_left(1);
            let mut backwards = ring;
            backwards.reverse();
            for loop_ in [ring, backwards] {
                assert!(area
                    .strips()
                    .eq(SearchArea::polygon(&loop_).unwrap().strips()));
            }
        }
    }

    #[test]
    fn drawing_the_same_rectangle_produces_the_same_route() {
        let area = SearchArea::polygon(&[[0, 0], [9, 0], [9, 20], [0, 20]]).unwrap();
        assert!(area.strips().eq(SearchArea::FULL.strips()));
        assert_eq!(area.outline(), SearchArea::FULL.outline());
    }
}
