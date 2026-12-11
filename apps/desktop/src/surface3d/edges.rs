//! Edge probes live on the lattice, so the two incident cells share both
//! sampled heights and the decision to insert boundary vertices.
use super::Vertex;
use super::tessellation::Geometry;

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub probes: [Option<f64>; 3],
    pub ridge: bool,
}
impl Edge {
    /// A steep monotone side can be joined if the rise is distributed over its four intervals.
    pub fn gradual(&self, start: f64, end: f64) -> bool {
        let [Some(first), Some(mid), Some(last)] = self.probes else {
            return false;
        };
        [start, first, mid, last, end]
            .windows(2)
            .all(|pair| (0.0..=0.45).contains(&((pair[1] - pair[0]) / (end - start))))
    }
}

pub(super) struct Edges {
    horizontal: Vec<Edge>,
    vertical: Vec<Edge>,
    steps: usize,
}
impl Edges {
    pub fn sample(
        steps: usize,
        corners: &[Option<f64>],
        span: f64,
        mut evaluate: impl FnMut(f64, f64) -> Option<f64>,
    ) -> Self {
        let n = steps + 1;
        let mut sample = |row: usize, col: usize, dr: usize, dc: usize| {
            let probes = [0.25, 0.5, 0.75]
                .map(|t| evaluate(row as f64 + t * dr as f64, col as f64 + t * dc as f64));
            let ridge = match (corners[row * n + col], corners[(row + dr) * n + col + dc]) {
                (Some(a), Some(b)) => probes.iter().flatten().any(|&z| {
                    let tolerance = (0.1 * (a - b).abs())
                        .max(1e-5 * span)
                        .max(128. * f64::EPSILON * a.abs().max(b.abs()).max(z.abs()));
                    z - a.max(b) > tolerance || a.min(b) - z > tolerance
                }),
                _ => false,
            };
            Edge { probes, ridge }
        };
        let mut horizontal = Vec::with_capacity(n * steps);
        let mut vertical = Vec::with_capacity(n * steps);
        for row in 0..n {
            for col in 0..n {
                if col < steps {
                    horizontal.push(sample(row, col, 0, 1));
                }
                if row < steps {
                    vertical.push(sample(row, col, 1, 0));
                }
            }
        }
        Self {
            horizontal,
            vertical,
            steps,
        }
    }

    /// Left, bottom, right, top. Samples on each edge run in increasing
    /// coordinate order, independently of a triangle's winding.
    pub fn cell(&self, row: usize, col: usize) -> [Edge; 4] {
        let n = self.steps + 1;
        [
            self.vertical[row * n + col],
            self.horizontal[(row + 1) * self.steps + col],
            self.vertical[row * n + col + 1],
            self.horizontal[row * self.steps + col],
        ]
    }
}

const OUTER: [[usize; 5]; 4] = [
    [0, 5, 10, 15, 20],
    [20, 21, 22, 23, 24],
    [24, 19, 14, 9, 4],
    [4, 3, 2, 1, 0],
];
const INNER: [[usize; 3]; 4] = [[6, 11, 16], [16, 17, 18], [18, 13, 8], [8, 7, 6]];

fn local_position(id: usize) -> [f64; 2] {
    match id {
        25 => [1. / 3.; 2],
        26 => [2. / 3.; 2],
        _ => [(id / 5) as f64 / 4., (id % 5) as f64 / 4.],
    }
}

pub(super) struct RidgePatch {
    row: usize,
    col: usize,
    heights: [f64; 27],
    splits: [usize; 4],
}

impl RidgePatch {
    pub fn sample(
        row: usize,
        col: usize,
        corners: [f64; 4],
        edges: [Edge; 4],
        steep: [bool; 4],
        interior: [f64; 3],
        mut eval: impl FnMut(f64, f64) -> Option<f64>,
    ) -> Option<Self> {
        let mut heights = [0.; 27];
        heights[25..].copy_from_slice(&interior[1..]);
        for (index, height) in [0, 4, 20, 24].into_iter().zip(corners) {
            heights[index] = height;
        }
        for (side, edge) in edges.iter().enumerate() {
            for (p, z) in edge.probes.iter().enumerate() {
                let k = if side < 2 { p + 1 } else { 3 - p };
                heights[OUTER[side][k]] = (*z)?;
            }
        }
        for r in 1..4 {
            for c in 1..4 {
                heights[r * 5 + c] = if (r, c) == (2, 2) {
                    interior[0]
                } else {
                    eval(row as f64 + r as f64 / 4., col as f64 + c as f64 / 4.)?
                };
            }
        }
        let splits = std::array::from_fn(|i| {
            if edges[i].ridge {
                4
            } else if steep[i] {
                2
            } else {
                1
            }
        });
        let patch = Self {
            row,
            col,
            heights,
            splits,
        };
        let mut valid = true;
        patch.faces(|face| {
            if valid {
                let [a, b, c] = face.map(local_position);
                valid = eval(
                    row as f64 + (a[0] + b[0] + c[0]) / 3.,
                    col as f64 + (a[1] + b[1] + c[1]) / 3.,
                )
                .is_some();
            }
        });
        valid.then_some(patch)
    }

    /// Tile the center with quads. Four trapezoids connect it to the actual
    /// boundary split on each side without hanging vertices.
    fn faces(&self, mut visit: impl FnMut([usize; 3])) {
        for r in 1..3 {
            for c in 1..3 {
                let p = 5 * r + c;
                for face in [[p, p + 5, p + 1], [p + 1, p + 5, p + 6]] {
                    // Retain the two original triangle centroids when adding quarter knots.
                    let center = match face {
                        [6, 11, 7] => 25,
                        [13, 17, 18] => 26,
                        _ => {
                            visit(face);
                            continue;
                        }
                    };
                    let [a, b, c] = face;
                    for child in [[a, b, center], [b, c, center], [c, a, center]] {
                        visit(child);
                    }
                }
            }
        }
        for side in 0..4 {
            let [a, b, c, d, e] = OUTER[side];
            let [i, j, k] = INNER[side];
            match self.splits[side] {
                4 => {
                    for face in [
                        [a, b, i],
                        [b, c, j],
                        [b, j, i],
                        [c, d, k],
                        [c, k, j],
                        [d, e, k],
                    ] {
                        visit(face);
                    }
                }
                2 => {
                    for face in [[a, c, i], [c, j, i], [c, e, k], [c, k, j]] {
                        visit(face);
                    }
                }
                _ => {
                    for face in [[a, e, j], [e, k, j], [a, j, i]] {
                        visit(face);
                    }
                }
            }
        }
    }

    pub fn include_heights(&self, range: &mut [f64; 2]) {
        self.faces(|face| {
            for id in face {
                range[0] = range[0].min(self.heights[id]);
                range[1] = range[1].max(self.heights[id]);
            }
        });
    }

    pub fn emit(self, geometry: &mut Geometry, vertex: impl Fn(f64, f64, f64) -> Vertex) {
        let points: [Vertex; 27] = std::array::from_fn(|id| {
            let [r, c] = local_position(id);
            vertex(self.row as f64 + r, self.col as f64 + c, self.heights[id])
        });
        self.faces(|face| geometry.triangles.extend(face.map(|id| points[id])));
        for (side, draw) in [
            (0, self.col.is_multiple_of(4)),
            (3, self.row.is_multiple_of(4)),
        ] {
            if draw {
                let stride = 4 / self.splits[side];
                for start in (0..4).step_by(stride) {
                    geometry.wire(
                        points[OUTER[side][start]],
                        points[OUTER[side][start + stride]],
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn every_boundary_split_combination_tiles_the_cell_and_pairs_internal_edges() {
        for pattern in 0..81 {
            let splits =
                std::array::from_fn(|side| [1, 2, 4][pattern / 3usize.pow(side as u32) % 3]);
            let patch = RidgePatch {
                row: 0,
                col: 0,
                heights: [0.; 27],
                splits,
            };
            let mut area = 0.;
            let mut counts = BTreeMap::new();
            patch.faces(|face| {
                let [a, b, c] = face.map(local_position);
                let twice = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                assert!(twice > 0.);
                area += twice / 2.;
                for k in 0..3 {
                    let (i, j) = (face[k], face[(k + 1) % 3]);
                    *counts.entry((i.min(j), i.max(j))).or_insert(0) += 1;
                }
            });
            assert!((area - 1.).abs() < 1e-12);
            for (side, n) in splits.into_iter().enumerate() {
                let stride = 4 / n;
                for start in (0..4).step_by(stride) {
                    let (a, b) = (OUTER[side][start], OUTER[side][start + stride]);
                    assert_eq!(counts.remove(&(a.min(b), a.max(b))), Some(1));
                }
            }
            assert!(counts.values().all(|&count| count == 2));
        }
    }
}
