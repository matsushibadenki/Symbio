//! Planar curve samples for the shared native graph viewport.
use super::surface_gpu::Vertex;
use crate::plot_trace::SAMPLE_COUNT;
use std::collections::BTreeMap;
use symbio_core::{
    Assumption,
    graph::{Graph, Id, Node},
};

pub(crate) struct Curve {
    pub values: Vec<Option<f64>>,
    pub heights: [f64; 2],
    pub vertices: Vec<Vertex>,
}
pub(crate) fn abscissa(range: [f64; 2], index: usize) -> f64 {
    range[0] + (range[1] - range[0]) * index as f64 / (SAMPLE_COUNT - 1) as f64
}
pub(crate) fn sample(
    graph: &Graph,
    root: Id,
    assumptions: &BTreeMap<String, Assumption>,
    range: [f64; 2],
) -> Result<Curve, &'static str> {
    let root = match graph.nodes[root] {
        Node::Equation(_, rhs) if graph.dependent_symbol(root).as_deref() == Some("y") => rhs,
        _ => root,
    };
    if graph.symbols(root).iter().any(|s| s != "x") {
        return Err("plot_variable");
    }
    let mut sampler = graph.numeric_sampler(root).map_err(|_| "domain_error")?;
    let mut bindings = BTreeMap::from([("x".to_owned(), 0.)]);
    let values: Vec<_> = (0..SAMPLE_COUNT)
        .map(|i| {
            let x = abscissa(range, i);
            if assumptions
                .get("x")
                .is_some_and(|a| !a.accepts_real_sample(x))
            {
                return None;
            }
            *bindings.get_mut("x").unwrap() = x;
            sampler.evaluate(&bindings).ok().filter(|y| y.abs() < 1e12)
        })
        .collect();
    let extent = values
        .iter()
        .flatten()
        .map(|y| y.abs())
        .reduce(f64::max)
        .ok_or("domain_error")?
        .max(1.)
        * 1.1;
    let mut vertices = Vec::new();
    for (i, y) in values.iter().enumerate() {
        let Some(y) = y else { continue };
        let x = abscissa([-2., 2.], i) as f32;
        let y = (y / extent) as f32;
        // Each sample is independent, so no line bridges missing or singular values.
        for (dx, dy) in [
            (-0.003, -0.004),
            (0.003, -0.004),
            (0.003, 0.004),
            (-0.003, -0.004),
            (0.003, 0.004),
            (-0.003, 0.004),
        ] {
            vertices.push(Vertex {
                position: [x + dx, y + dy, 0.4],
                color: [0.015, 0.25, 0.28],
            });
        }
    }
    Ok(Curve {
        values,
        heights: [-extent, extent],
        vertices,
    })
}
pub(crate) fn axes(range: [f64; 2]) -> Vec<Vertex> {
    let vertex = |x, y| Vertex {
        position: [x, y, 0.6],
        color: [0.27, 0.36, 0.37],
    };
    let mut axes = vec![vertex(-2., 0.), vertex(2., 0.)];
    if range[0] <= 0. && range[1] >= 0. {
        let x = (-2. - 4. * range[0] / (range[1] - range[0])) as f32;
        axes.extend([vertex(x, -1.), vertex(x, 1.)]);
    }
    axes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docked_curve_accepts_y_equations_and_keeps_undefined_samples() {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(&mut graph, "y=dilog(x)").unwrap();
        let curve = sample(&graph, root, &BTreeMap::new(), [-5., 5.]).unwrap();
        assert_eq!(curve.values.len(), SAMPLE_COUNT);
        assert_eq!(curve.values.iter().flatten().count(), 614);
        assert_eq!(curve.vertices.len(), 6 * 614);
        assert!(curve.values.last().unwrap().is_none());
        assert_eq!(abscissa([-5., 5.], 0), -5.);
        assert_eq!(abscissa([-5., 5.], SAMPLE_COUNT - 1), 5.);
    }
}
