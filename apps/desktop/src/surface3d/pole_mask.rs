//! Clip the existing height interpolation around denominator zeros. Quadratic
//! factors use completed squares; cubic and quartic factors use interval bounds.
use super::{Graph, Id, Node, Vertex, tessellation::Geometry};
use std::collections::BTreeMap;

type Affine = [f64; 3]; // x coefficient, y coefficient, constant

mod polynomial;
mod quartic;
pub(super) mod recovery;

struct Conic {
    axes: [(f64, Affine); 2],
    level: f64,
}
impl Conic {
    fn touches<const N: usize>(&self, points: [[f64; 2]; N]) -> bool {
        let mut lower = 0.;
        let mut upper = 0.;
        for (w, [a, b, c]) in self.axes {
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            for [x, y] in points {
                let (ax, by) = (a * x, b * y);
                let v = ax + by + c;
                let roundoff = 8. * f64::EPSILON * (ax.abs() + by.abs() + c.abs());
                min = min.min(v - roundoff);
                max = max.max(v + roundoff);
            }
            lower += w * min.max(-max).max(0.).powi(2);
            upper += w * min.abs().max(max.abs()).powi(2);
        }
        lower * (1. - 8. * f64::EPSILON) <= self.level
            && upper * (1. + 8. * f64::EPSILON) >= self.level
    }
}

struct Mask {
    conics: Vec<Conic>,
    quartics: Vec<quartic::Quartic>,
    x: [f64; 2],
    y: [f64; 2],
}

fn midpoint(a: Vertex, b: Vertex) -> Vertex {
    Vertex {
        position: std::array::from_fn(|k| (a.position[k] + b.position[k]) * 0.5),
        color: a.color,
    }
}

impl Mask {
    fn touches<const N: usize>(&self, vertices: [Vertex; N]) -> bool {
        if !self.quartics.is_empty() {
            let bounds = quartic::Bounds::of(vertices);
            if self.quartics.iter().any(|q| q.may_vanish(bounds)) {
                return true;
            }
        }
        let points = vertices.map(|v| {
            let world = |axis: usize, r: [f64; 2]| {
                r[0] + (r[1] - r[0]) * ((f64::from(v.position[axis]) + 2.) / 4.)
            };
            [world(0, self.x), world(2, self.y)]
        });
        self.conics.iter().any(|curve| curve.touches(points))
    }

    fn face(
        &self,
        face: [Vertex; 3],
        depth: u8,
        budget: &mut usize,
        out: &mut Vec<Vertex>,
    ) -> bool {
        if !self.touches(face) {
            out.extend(face);
            return false;
        }
        if depth == 0 || *budget == 0 {
            return true;
        }
        *budget -= 1;
        let [a, b, c] = face;
        let [ab, bc, ca] = [midpoint(a, b), midpoint(b, c), midpoint(c, a)];
        let mut clipped = false;
        for child in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
            clipped |= self.face(child, depth - 1, budget, out);
        }
        clipped
    }

    fn wire(&self, line: [Vertex; 2], depth: u8, out: &mut Vec<Vertex>) {
        if !self.touches(line) {
            out.extend(line);
            return;
        }
        if depth == 0 {
            return;
        }
        let [a, b] = line;
        let mid = midpoint(a, b);
        self.wire([a, mid], depth - 1, out);
        self.wire([mid, b], depth - 1, out);
    }
}

pub(super) fn clip(
    geometry: &mut Geometry,
    graph: &Graph,
    factors: &[Id],
    params: &BTreeMap<String, f64>,
    x: [f64; 2],
    y: [f64; 2],
) -> usize {
    let mut conics = Vec::new();
    let mut quartics = Vec::new();
    for &id in factors {
        let Some(poly) = polynomial::read(graph, id, params) else {
            continue;
        };
        if poly.degree() >= 3 {
            if let Some(q) = quartic::Quartic::new(poly, x, y) {
                quartics.push(q);
            }
        } else if let Some(q) = poly.conic() {
            conics.push(q);
        }
    }
    if conics.is_empty() && quartics.is_empty() {
        return 0;
    }
    // Keep the narrow interior of subcell loops while bounding extra geometry.
    let depth = if quartics.is_empty() { 6 } else { 8 };
    let mask = Mask {
        conics,
        quartics,
        x,
        y,
    };
    let faces = std::mem::take(&mut geometry.triangles);
    geometry.triangles.reserve(faces.len());
    // Cap extra mesh storage for many poles or ill-conditioned coefficients.
    // Once exhausted, discard unresolved faces and keep processing safe ones.
    let mut budget = 64 * 1024;
    let mut clipped = 0;
    for &face in faces.as_chunks::<3>().0 {
        clipped += usize::from(mask.face(face, depth, &mut budget, &mut geometry.triangles));
    }
    let lines = std::mem::take(&mut geometry.wires);
    for &line in lines.as_chunks::<2>().0 {
        mask.wire(line, depth, &mut geometry.wires);
    }
    clipped
}
