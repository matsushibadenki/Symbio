//! Re-sample wholly rejected cells. A valid corner plus a zero-free box
//! keeps each continuous domain argument on one side of its boundary.
use super::{
    Graph, Id, Node, Vertex, polynomial,
    quartic::{Bounds, Periodic, Quartic},
};
use crate::surface3d::{
    edges::Edge,
    tessellation::{Geometry, short_edge},
};
use std::collections::{BTreeMap, BTreeSet};
use symbio_core::Assumption;

// Check these factors before emitting any geometry: two poles between
// adjacent samples need not change the sign of the divisor at the corners.
pub(in crate::surface3d) struct PeriodicPoles(BTreeMap<Id, Periodic>);

impl PeriodicPoles {
    pub(in crate::surface3d) fn new(
        graph: &Graph,
        factors: &[Id],
        parameters: &BTreeMap<String, f64>,
        ranges: [[f64; 2]; 2],
    ) -> Self {
        Self(
            factors
                .iter()
                .filter_map(|&id| {
                    let Node::Call(f, arg) = &graph.nodes[id] else {
                        return None;
                    };
                    if !matches!(f.as_str(), "sin" | "cos") {
                        return None;
                    }
                    let p = polynomial::read(graph, *arg, parameters)?;
                    Some((id, Periodic::new(p, ranges, f == "cos")?))
                })
                .collect(),
        )
    }

    pub(in crate::surface3d) fn touches(&self, a: Vertex, b: Vertex) -> bool {
        if self.0.is_empty() {
            return false;
        }
        self.may_vanish(Bounds::of([a, b]))
    }

    fn may_vanish(&self, bounds: Bounds) -> bool {
        self.0.values().any(|phase| phase.may_vanish(bounds))
    }
}

pub(in crate::surface3d) struct DomainGuard {
    boundaries: Vec<Quartic>,
    periodic: PeriodicPoles,
    excluded_axis_zero: [Option<f64>; 2],
}

impl DomainGuard {
    pub(in crate::surface3d) fn new(
        graph: &Graph,
        root: Id,
        factors: &[Id],
        parameters: &BTreeMap<String, f64>,
        ranges: [[f64; 2]; 2],
        assumptions: &BTreeMap<String, Assumption>,
        periodic: PeriodicPoles,
    ) -> Option<Self> {
        let mut boundaries: BTreeSet<Id> = factors.iter().copied().collect();
        let mut seen = BTreeSet::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let node = &graph.nodes[id];
            match node {
                Node::Call(f, arg) if matches!(f.as_str(), "sqrt" | "log") => {
                    boundaries.insert(*arg);
                }
                Node::Call(f, _) if matches!(f.as_str(), "sin" | "cos" | "abs" | "exp") => {}
                Node::Pow(base, exponent) => {
                    let k = graph.numeric(*exponent, parameters).ok()?;
                    if k <= 0. || k.fract() != 0. {
                        boundaries.insert(*base);
                    }
                }
                Node::Number(_)
                | Node::Approximate { .. }
                | Node::Constant(_)
                | Node::Symbol(_)
                | Node::Add(..)
                | Node::Sub(..)
                | Node::Mul(..)
                | Node::Div(..) => {}
                _ => return None,
            }
            pending.extend(node.children());
        }
        let mut guards = Vec::new();
        for id in boundaries {
            if periodic.0.contains_key(&id) {
                continue;
            }
            // A denominator sqrt(p) vanishes only where p vanishes.
            let id = match &graph.nodes[id] {
                Node::Call(f, arg) if f == "sqrt" => *arg,
                _ => id,
            };
            let p = polynomial::read(graph, id, parameters)?;
            guards.push(Quartic::new(p, ranges[0], ranges[1])?);
        }
        let excluded_axis_zero = std::array::from_fn(|i| {
            let [lo, hi] = ranges[i];
            assumptions
                .get(["x", "y"][i])
                .filter(|a| a.nonzero && lo <= 0. && hi >= 0.)
                .map(|_| -2. + 4. * (-lo / (hi - lo)))
        });
        Some(Self {
            boundaries: guards,
            periodic,
            excluded_axis_zero,
        })
    }

    fn clear(&self, a: Vertex, b: Vertex) -> bool {
        for (axis, zero) in [0, 2].into_iter().zip(self.excluded_axis_zero) {
            let (a, b) = (f64::from(a.position[axis]), f64::from(b.position[axis]));
            if zero.is_some_and(|zero| a.min(b) <= zero && zero <= a.max(b)) {
                return false;
            }
        }
        let bounds = Bounds::of([a, b]);
        self.boundaries.iter().all(|q| !q.may_vanish(bounds)) && !self.periodic.may_vanish(bounds)
    }
}

pub(in crate::surface3d) fn subdivisions(cells: usize) -> usize {
    [16, 8, 4, 2]
        .into_iter()
        .find(|s| cells * s * s <= 65536)
        .unwrap_or(2)
}

// Retain accepted heights in float64 until the common vertical scale is known.
#[derive(Default)]
pub(in crate::surface3d) struct PatchMesh {
    triangles: Vec<[f64; 3]>,
    wires: Vec<[[f64; 3]; 2]>,
}

impl PatchMesh {
    pub(in crate::surface3d) fn append(
        self,
        geometry: &mut Geometry,
        vertex: impl Fn([f64; 3]) -> Vertex,
    ) {
        geometry
            .triangles
            .extend(self.triangles.into_iter().map(&vertex));
        for [a, b] in self.wires {
            geometry.wire(vertex(a), vertex(b));
        }
    }
}

pub(in crate::surface3d) struct Cell {
    pub row: usize,
    pub col: usize,
    pub corners: [Option<f64>; 4],
    pub edges: [Edge; 4],
}

impl Cell {
    pub(in crate::surface3d) fn emit(
        &self,
        n: usize,
        domain: &DomainGuard,
        out: &mut PatchMesh,
        heights: &mut [f64; 2],
        evaluate: &mut impl FnMut(f64, f64) -> Option<f64>,
        vertex: impl Fn(f64, f64, f64) -> Vertex,
    ) -> bool {
        let start = out.triangles.len();
        let at = |r: usize, c: usize, z| {
            vertex(
                self.row as f64 + r as f64 / n as f64,
                self.col as f64 + c as f64 / n as f64,
                z,
            )
        };
        // Use the neighboring lattice mesh's boundary polyline on uncut
        // edges. Across a cut both incident recovery grids sample identically.
        // Keep an unexplained failed probe masked. For convex axis assumptions
        // a missing corner can also be a boundary witness.
        if self.corners.iter().all(Option::is_some) && domain.clear(at(0, 0, 0.), at(n, n, 0.)) {
            return false;
        }
        let coords = [(0, 0), (0, n), (n, 0), (n, n)];
        let edges = [(0, 2), (2, 3), (1, 3), (0, 1)].map(|(a, b)| {
            let (r, c) = coords[a];
            let (rr, cc) = coords[b];
            let (za, zb) = (self.corners[a]?, self.corners[b]?);
            let (va, vb) = (at(r, c, za), at(rr, cc, zb));
            domain
                .clear(va, vb)
                .then_some((za, zb, !short_edge(va, vb)))
        });
        let edge_z = |side: usize, k: usize| {
            let (a, b, steep) = edges[side]?;
            let edge = self.edges[side];
            let splits = if edge.ridge {
                4
            } else if steep {
                2
            } else {
                1
            };
            let knots = [
                Some(a),
                edge.probes[0],
                edge.probes[1],
                edge.probes[2],
                Some(b),
            ];
            let segment = (k * splits / n).min(splits - 1);
            let t = k as f64 * splits as f64 / n as f64 - segment as f64;
            let left = knots[4 * segment / splits]?;
            let right = knots[4 * (segment + 1) / splits]?;
            Some(if t == 1. {
                right
            } else {
                left + (right - left) * t
            })
        };
        if n < 4 && self.edges.iter().any(|e| e.ridge) {
            return false;
        }
        let width = n + 1;
        let mut points = vec![None; width * width];
        for r in 0..=n {
            for c in 0..=n {
                let row = self.row as f64 + r as f64 / n as f64;
                let col = self.col as f64 + c as f64 / n as f64;
                let Some(z) = evaluate(row, col) else {
                    continue;
                };
                let adjusted = if r == 0 {
                    edge_z(3, c)
                } else if r == n {
                    edge_z(1, c)
                } else if c == 0 {
                    edge_z(0, r)
                } else if c == n {
                    edge_z(2, r)
                } else {
                    None
                };
                let height = adjusted.unwrap_or(z);
                let v = at(r, c, height);
                if v.position[1].is_finite() {
                    points[r * width + c] = Some((v, [row, col, height]));
                }
            }
        }
        for r in 0..n {
            for c in 0..n {
                let i = r * width + c;
                let [Some(a), Some(b), Some(d), Some(e)] = [
                    points[i],
                    points[i + 1],
                    points[i + width],
                    points[i + width + 1],
                ] else {
                    continue;
                };
                if !domain.clear(a.0, e.0) {
                    continue;
                }
                let mut face = |p: [(Vertex, [f64; 3]); 3]| {
                    let [a, b, c] = p.map(|(v, _)| v);
                    if !(short_edge(a, b) && short_edge(b, c) && short_edge(c, a)) {
                        return false;
                    }
                    for (_, point) in p {
                        out.triangles.push(point);
                        let z = point[2];
                        heights[0] = heights[0].min(z);
                        heights[1] = heights[1].max(z);
                    }
                    true
                };
                let top = face([a, d, b]);
                face([b, d, e]);
                if top {
                    if r == 0 && self.row.is_multiple_of(4) {
                        out.wires.push([a.1, b.1]);
                    }
                    if c == 0 && self.col.is_multiple_of(4) {
                        out.wires.push([a.1, d.1]);
                    }
                }
            }
        }
        out.triangles.len() > start
    }
}
