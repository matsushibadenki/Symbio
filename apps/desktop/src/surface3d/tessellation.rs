//! Local refinement in normalized plot coordinates. Shared boundary decisions
//! depend only on the samples along that edge, so neighboring patches fit.
use super::Vertex;

const MAX_RISE: f32 = 1.5;

fn short_edge(a: Vertex, b: Vertex) -> bool {
    (a.position[1] - b.position[1]).abs() < MAX_RISE
}

#[derive(Default)]
pub(super) struct Geometry {
    pub(super) triangles: Vec<Vertex>,
    pub(super) wires: Vec<Vertex>,
}

impl Geometry {
    fn wire(&mut self, a: Vertex, b: Vertex) {
        self.wires.extend([a, b].map(|mut v| {
            v.position[1] += 0.004;
            v.color = [0.14, 0.28, 0.32];
            v
        }));
    }

    pub(super) fn regular(&mut self, corners: [Option<Vertex>; 4], row: usize, col: usize) {
        for indices in [[0, 2, 1], [1, 2, 3]] {
            if let [Some(a), Some(b), Some(c)] = indices.map(|k| corners[k])
                && short_edge(a, b)
                && short_edge(b, c)
                && short_edge(c, a)
            {
                self.triangles.extend([a, b, c]);
            }
        }
        for (end, draw) in [(1, row.is_multiple_of(4)), (2, col.is_multiple_of(4))] {
            if draw
                && let (Some(a), Some(b)) = (corners[0], corners[end])
                && short_edge(a, b)
            {
                self.wire(a, b);
            }
        }
    }

    /// Fill a steep cell around its sampled center. Validate the entire patch
    /// before emitting either triangles or wires.
    pub(super) fn steep(
        &mut self,
        corners: [Vertex; 4],
        midpoints: [Vertex; 5],
        row: usize,
        col: usize,
        mut sample: impl FnMut(f64, f64) -> Option<Vertex>,
    ) -> bool {
        let [center, top, bottom, left, right] = midpoints;
        let [nw, ne, sw, se] = corners;
        let edges = [
            (nw, sw, left, [0., 0.], [1., 0.], col.is_multiple_of(4)),
            (sw, se, bottom, [1., 0.], [1., 1.], false),
            (se, ne, right, [1., 1.], [0., 1.], false),
            (ne, nw, top, [0., 1.], [0., 0.], row.is_multiple_of(4)),
        ];
        if center.position[1].abs() > 1.25 || corners.into_iter().any(|v| !short_edge(v, center)) {
            return false;
        }
        for (a, b, mid, start, end, _) in edges {
            if short_edge(a, b) {
                continue;
            }
            let mut height_at = |t: f64| {
                sample(
                    start[0] + t * (end[0] - start[0]),
                    start[1] + t * (end[1] - start[1]),
                )
                .map(|v| v.position[1])
            };
            let (Some(first), Some(last)) = (height_at(0.25), height_at(0.75)) else {
                return false;
            };
            let rise = b.position[1] - a.position[1];
            let heights = [a.position[1], first, mid.position[1], last, b.position[1]];
            // A gradual climb distributes its rise across the four intervals.
            // A reversal or a jump concentrated in one interval leaves a gap.
            if !short_edge(mid, center)
                || heights.windows(2).any(|pair| {
                    let fraction = (pair[1] - pair[0]) / rise;
                    !(0.0..=0.45).contains(&fraction)
                })
            {
                return false;
            }
        }
        for (a, b, mid, _, _, wire) in edges {
            if short_edge(a, b) {
                self.triangles.extend([a, b, center]);
                if wire {
                    self.wire(a, b);
                }
            } else {
                self.triangles.extend([a, mid, center, mid, b, center]);
                if wire {
                    self.wire(a, mid);
                    self.wire(mid, b);
                }
            }
        }
        true
    }
}

pub(super) fn needs_refinement(corners: [Vertex; 4]) -> bool {
    let [a, b, c, d] = corners;
    [(a, b), (a, c), (b, c), (b, d), (c, d)]
        .into_iter()
        .any(|(p, q)| !short_edge(p, q))
}

/// The outer four edges are identical to the regular mesh. Both halves share
/// node 4 on the diagonal, and each half surrounds its own measured centroid.
const PATCH_POINTS: [[f64; 2]; 7] = [
    [0., 0.],
    [0., 1.],
    [1., 0.],
    [1., 1.],
    [0.5, 0.5],
    [1. / 3., 1. / 3.],
    [2. / 3., 2. / 3.],
];
const PATCH_FACES: [[usize; 3]; 8] = [
    [0, 2, 5],
    [2, 4, 5],
    [4, 1, 5],
    [1, 0, 5],
    [1, 4, 6],
    [4, 2, 6],
    [2, 3, 6],
    [3, 1, 6],
];

pub(super) struct InteriorPatch {
    pub row: usize,
    pub col: usize,
    pub corners: [f64; 4],
    /// The diagonal midpoint followed by the two triangle centroids.
    pub interior: [f64; 3],
}

impl InteriorPatch {
    pub fn needs_refinement(&self, global_span: f64) -> bool {
        let [nw, ne, sw, se] = self.corners;
        // Compare against the two planes actually drawn by the GPU.
        let predicted = [(ne + sw) / 2., (nw + ne + sw) / 3., (ne + sw + se) / 3.];
        let low = self.corners.into_iter().fold(f64::INFINITY, f64::min);
        let high = self.corners.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let tolerance = (0.1 * (high - low)).max(1e-5 * global_span);
        self.interior
            .into_iter()
            .zip(predicted)
            .any(|(observed, plane)| {
                let rounding = 128. * f64::EPSILON * low.abs().max(high.abs()).max(observed.abs());
                (observed - plane).abs() > tolerance.max(rounding)
            })
    }

    pub fn valid_faces(&self, mut valid: impl FnMut(f64, f64) -> bool) -> bool {
        PATCH_FACES.iter().all(|face| {
            let [a, b, c] = face.map(|k| PATCH_POINTS[k]);
            valid(
                self.row as f64 + (a[0] + b[0] + c[0]) / 3.,
                self.col as f64 + (a[1] + b[1] + c[1]) / 3.,
            )
        })
    }

    pub fn emit(self, geometry: &mut Geometry, vertex: impl Fn(f64, f64, f64) -> Vertex) {
        let [a, b, c, d] = self.corners;
        let [mid, first, second] = self.interior;
        let heights = [a, b, c, d, mid, first, second];
        let points: [Vertex; 7] = std::array::from_fn(|k| {
            let [r, c] = PATCH_POINTS[k];
            vertex(self.row as f64 + r, self.col as f64 + c, heights[k])
        });
        for face in PATCH_FACES {
            geometry.triangles.extend(face.map(|k| points[k]));
        }
        if self.row.is_multiple_of(4) {
            geometry.wire(points[0], points[1]);
        }
        if self.col.is_multiple_of(4) {
            geometry.wire(points[0], points[2]);
        }
    }
}
