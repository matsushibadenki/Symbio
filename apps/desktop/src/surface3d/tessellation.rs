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
