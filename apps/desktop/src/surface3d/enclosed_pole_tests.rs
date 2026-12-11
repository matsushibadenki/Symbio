use super::*;

const SOURCE: &str =
    "y/4+0.00000001/((x-0.053)^2+(y-0.032)^2-0.000081)+0.00000001/((x+0.113)^2+(y+0.043)^2)";

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

// Independent geometric oracle: exact extrema of squared radius on a triangle.
fn radial_range(vertices: [[f64; 2]; 3], center: [f64; 2]) -> [f64; 2] {
    let p = vertices.map(|[x, y]| [x - center[0], y - center[1]]);
    let max = p.iter().map(|[x, y]| x * x + y * y).fold(0., f64::max);
    let sides = [cross(p[0], p[1]), cross(p[1], p[2]), cross(p[2], p[0])];
    if sides.iter().all(|s| *s >= 0.) || sides.iter().all(|s| *s <= 0.) {
        return [0., max];
    }
    let mut min = f64::INFINITY;
    for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let t = (-(dx * a[0] + dy * a[1]) / (dx * dx + dy * dy)).clamp(0., 1.);
        min = min.min((a[0] + t * dx).powi(2) + (a[1] + t * dy).powi(2));
    }
    [min, max]
}

#[test]
fn enclosed_poles_preserve_the_regular_part_of_each_cell() {
    let mut graph = Graph::default();
    let root = symbio_core::parser::parse(&mut graph, SOURCE).unwrap();
    let mesh = sample(
        &graph,
        root,
        &BTreeMap::new(),
        [-5., 5.],
        [-5., 5.],
        &BTreeMap::new(),
    )
    .unwrap();
    let step = 10. / ((mesh.samples + mesh.omitted).isqrt() - 1) as f64;
    let mut bridges = [0; 2];
    for (index, (center, radius)) in [([0.053, 0.032], 0.009), ([-0.113, -0.043], 0.)]
        .into_iter()
        .enumerate()
    {
        let low = center.map(|x: f64| (x / step).floor() * step);
        let mut area = 0.;
        let mut covers_center = false;
        for face in mesh.triangles.as_chunks::<3>().0 {
            let p = face.map(|v| {
                [
                    2.5 * f64::from(v.position[0]),
                    2.5 * f64::from(v.position[2]),
                ]
            });
            let centroid = std::array::from_fn::<_, 2, _>(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.);
            if !(0..2).all(|k| (low[k]..low[k] + step).contains(&centroid[k])) {
                continue;
            }
            area += 0.5
                * cross(
                    [p[1][0] - p[0][0], p[1][1] - p[0][1]],
                    [p[2][0] - p[0][0], p[2][1] - p[0][1]],
                )
                .abs();
            let [min, max] = radial_range(p, center);
            covers_center |= min == 0.;
            bridges[index] += usize::from(min <= radius * radius && radius * radius <= max);
        }
        assert_eq!(
            covers_center,
            radius > 0.,
            "regular disk interior must survive"
        );
        let kept = area / step.powi(2);
        println!(
            "radius {radius}, bridging faces {}, retained {:.5}%, cell width {step}",
            bridges[index],
            100. * kept
        );
        assert!(kept > if index == 0 { 0.95 } else { 0.99 });
    }
    assert_eq!(bridges, [0, 0]);
    assert!(mesh.clipped_faces >= 2);
}

#[test]
fn rotated_parameterized_ellipse_clips_wires_and_keeps_a_positive_denominator() {
    let mut graph = Graph::default();
    let root = symbio_core::parser::parse(&mut graph, "y/4+0.000000001/(2*(x-a+y)^2+(x-a-y)^2-k)")
        .unwrap();
    for k in [0.000012, -0.000012] {
        let a = 0.043;
        let parameters = BTreeMap::from([("a".into(), a), ("k".into(), k)]);
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [-5., 5.],
            [-5., 5.],
            &parameters,
        )
        .unwrap();
        assert_eq!(mesh.clipped_faces > 0, k > 0.);
        // Along the grid wire y=0 the denominator vanishes at a ± sqrt(k/3).
        for x in [a - (k.abs() / 3.).sqrt(), a + (k.abs() / 3.).sqrt()] {
            let covered = mesh.lines[..mesh.surface_lines]
                .as_chunks::<2>()
                .0
                .iter()
                .any(|[p, q]| {
                    let [left, right] = [p, q].map(|v| 2.5 * f64::from(v.position[0]));
                    p.position[2] == 0.
                        && q.position[2] == 0.
                        && (left.min(right)..=left.max(right)).contains(&x)
                });
            assert_eq!(covered, k < 0.);
        }
    }
}
