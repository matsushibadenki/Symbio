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

const SQUARES: &str =
    "y/4+0.00000001/((x+y-0.085)^2+2*(y-0.032)^2-0.000081)+0.00000001/((x+0.113)^2+(y+0.043)^2)";
const EXPANDED: &str = "y/4+0.00000001/(x^2+2*x*y+3*y^2-0.17*x-0.298*y+0.009192)+0.00000001/(x^2+y^2+0.226*x+0.086*y+0.014618)";

fn pole_mesh(source: &str) -> Mesh {
    let mut graph = Graph::default();
    let root = symbio_core::parser::parse(&mut graph, source).unwrap();
    sample(
        &graph,
        root,
        &BTreeMap::new(),
        [-5., 5.],
        [-5., 5.],
        &BTreeMap::new(),
    )
    .unwrap()
}

#[derive(Debug, Default, PartialEq)]
struct Measurement {
    bridges: [usize; 2],
    retained: [f64; 2],
    covers_center: [bool; 2],
}

fn measure(mesh: &Mesh, rotated: bool) -> Measurement {
    let step = 10. / ((mesh.samples + mesh.omitted).isqrt() - 1) as f64;
    let mut result = Measurement::default();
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
            let [min, max] = if rotated && index == 0 {
                radial_range(
                    p.map(|[x, y]| {
                        [
                            (x - center[0]) + (y - center[1]),
                            std::f64::consts::SQRT_2 * (y - center[1]),
                        ]
                    }),
                    [0., 0.],
                )
            } else {
                radial_range(p, center)
            };
            covers_center |= min == 0.;
            result.bridges[index] += usize::from(min <= radius * radius && radius * radius <= max);
        }
        result.covers_center[index] = covers_center;
        result.retained[index] = area / step.powi(2);
    }
    result
}

fn assert_local_mask(result: &Measurement) {
    assert_eq!(result.bridges, [0, 0]);
    assert_eq!(result.covers_center, [true, false]);
    assert!(result.retained[0] > 0.95 && result.retained[1] > 0.99);
}

#[test]
fn enclosed_poles_preserve_the_regular_part_of_each_cell() {
    let mesh = pole_mesh(SOURCE);
    assert_local_mask(&measure(&mesh, false));
    assert!(mesh.clipped_faces >= 2);
}

#[test]
fn expanded_and_squared_poles_leave_the_same_regular_surface() {
    let squares = pole_mesh(SQUARES);
    let expanded = pole_mesh(EXPANDED);
    let reference = measure(&squares, true);
    let actual = measure(&expanded, true);
    println!(
        "squares {reference:?}, clipped {}; expanded {actual:?}, clipped {}",
        squares.clipped_faces, expanded.clipped_faces
    );
    assert_local_mask(&reference);
    assert_local_mask(&actual);
    assert_eq!(actual, reference);
    assert_eq!(expanded.clipped_faces, squares.clipped_faces);
    assert_eq!((expanded.masked_cells, squares.masked_cells), (0, 0));
    let xy = |v: &Vertex| [v.position[0], v.position[2]];
    assert!(
        expanded
            .triangles
            .iter()
            .map(xy)
            .eq(squares.triangles.iter().map(xy))
    );
    assert!(
        expanded.lines[..expanded.surface_lines]
            .iter()
            .map(xy)
            .eq(squares.lines[..squares.surface_lines].iter().map(xy))
    );
}

#[test]
fn rotated_parameterized_ellipse_clips_wires_and_keeps_a_positive_denominator() {
    let mut graph = Graph::default();
    for denominator in [
        "2*(x-a+y)^2+(x-a-y)^2-k",
        "3*x^2+2*x*y+3*y^2-6*a*x-2*a*y+3*a^2-k",
    ] {
        let root =
            symbio_core::parser::parse(&mut graph, &format!("y/4+0.000000001/({denominator})"))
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
}

const QUARTIC: &str = "y/4+0.000000000001/((x-0.079)^4+(y-0.075)^4-0.045^4)";

// For x⁴+y⁴ the maximum on a triangle occurs at a vertex. The minimum
// occurs at the origin or on an edge, whose directional derivative is monotone.
fn fourth_power_range(p: [[f64; 2]; 3]) -> [f64; 2] {
    let value = |[x, y]: [f64; 2]| x.powi(4) + y.powi(4);
    let max = p.into_iter().map(value).fold(0., f64::max);
    let sides = [cross(p[0], p[1]), cross(p[1], p[2]), cross(p[2], p[0])];
    if sides.iter().all(|s| *s >= 0.) || sides.iter().all(|s| *s <= 0.) {
        return [0., max];
    }
    let mut min = f64::INFINITY;
    for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let at = |t: f64| [a[0] + t * dx, a[1] + t * dy];
        let (mut low, mut high) = (0., 1.);
        for _ in 0..48 {
            let mid = (low + high) / 2.;
            let [x, y] = at(mid);
            if dx * x.powi(3) + dy * y.powi(3) < 0. {
                low = mid;
            } else {
                high = mid;
            }
        }
        min = min.min(value(at((low + high) / 2.)));
    }
    [min, max]
}

#[test]
fn quartic_loop_preserves_both_sides() {
    let mesh = pole_mesh(QUARTIC);
    let step = 10. / 64.;
    assert_eq!(mesh.samples, 65 * 65);
    let radius = 0.045_f64;
    let mut area = [0.; 3]; // entirely inside, entirely outside, bridging
    let mut bridges = 0;
    for face in mesh.triangles.as_chunks::<3>().0 {
        let p = face.map(|v| {
            [
                2.5 * f64::from(v.position[0]),
                2.5 * f64::from(v.position[2]),
            ]
        });
        if !p.iter().flatten().all(|v| (0. ..=step).contains(v)) {
            continue;
        }
        let size = cross(
            [p[1][0] - p[0][0], p[1][1] - p[0][1]],
            [p[2][0] - p[0][0], p[2][1] - p[0][1]],
        )
        .abs()
            / 2.;
        let [min, max] = fourth_power_range(p.map(|[x, y]| [x - 0.079, y - 0.075]));
        let side = if max < radius.powi(4) {
            0
        } else if min > radius.powi(4) {
            1
        } else {
            bridges += 1;
            2
        };
        area[side] += size;
    }
    // Integrate the squared polar radius of the reference curve over a quadrant.
    let angle_step = std::f64::consts::FRAC_PI_2 / 1024.;
    let inside = 2.
        * radius.powi(2)
        * angle_step
        * (0..1024)
            .map(|i| {
                let (s, c) = ((f64::from(i) + 0.5) * angle_step).sin_cos();
                1. / (s.powi(4) + c.powi(4)).sqrt()
            })
            .sum::<f64>();
    println!(
        "bridges={bridges} cell coverage={} unbridged inside={} outside={} clipped={} masked={}",
        area.iter().sum::<f64>() / step.powi(2),
        area[0] / inside,
        area[1] / (step.powi(2) - inside),
        mesh.clipped_faces,
        mesh.masked_cells
    );
    assert_eq!(bridges, 0);
    assert!(area[0] / inside > 0.98 && area[1] / (step.powi(2) - inside) > 0.99);
    assert_eq!(mesh.clipped_faces, 2);
    assert_eq!(mesh.masked_cells, 0);
}

#[test]
fn mixed_quartic_clips_wires_and_leaves_positive_minima_intact() {
    let mut graph = Graph::default();
    let a = 0.043_f64;
    let r = 0.021_f64;
    for denominator in [
        "(x-a+y)^4+(x-a-y)^4-k",
        "2*x^4-8*a*x^3+12*a^2*x^2-8*a^3*x+2*a^4+12*x^2*y^2-24*a*x*y^2+12*a^2*y^2+2*y^4-k",
    ] {
        let root = symbio_core::parser::parse(
            &mut graph,
            &format!("y/4+0.00000000000001/({denominator})"),
        )
        .unwrap();
        for k in [2. * r.powi(4), -2. * r.powi(4)] {
            let params = BTreeMap::from([("a".into(), a), ("k".into(), k)]);
            // Unequal ranges and a translated x viewport also exercise
            // the exact change of coordinates used by the range test.
            let mesh = sample(
                &graph,
                root,
                &BTreeMap::new(),
                [-3., 5.],
                [-2., 2.],
                &params,
            )
            .unwrap();
            assert_eq!(mesh.clipped_faces > 0, k > 0.);
            for x in [a - r, a, a + r] {
                let covered = mesh.lines[..mesh.surface_lines]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .any(|[p, q]| {
                        let [l, h] = [p, q].map(|v| 1. + 2. * f64::from(v.position[0]));
                        p.position[2] == 0.
                            && q.position[2] == 0.
                            && (l.min(h)..=l.max(h)).contains(&x)
                    });
                assert_eq!(
                    covered,
                    k < 0. || x == a,
                    "{denominator} k={k} x={x} samples={} masked={} clipped={}",
                    mesh.samples,
                    mesh.masked_cells,
                    mesh.clipped_faces
                );
            }
        }
    }
}

const RECOVERY: &str = "y/4+0.00001/(x-0.113)+0.001*sqrt((x+0.0390625)^2-0.000004)";

#[test]
fn recovery_keeps_both_sides_of_a_pole_and_a_domain_gap() {
    let mesh = pole_mesh(RECOVERY);
    assert_eq!(mesh.samples, 129 * 129);
    let world = |v: &Vertex| {
        [
            2.5 * f64::from(v.position[0]),
            2.5 * f64::from(v.position[2]),
        ]
    };
    for (start, end, left, right) in [
        (0.078125, 0.15625, 0.113, 0.113),
        (-0.078125, 0., -0.0410625, -0.0370625),
    ] {
        let mut area = [0.; 2];
        let mut bridges = [0; 2];
        let intersects = |min: f64, max: f64| min <= right && max >= left;
        for face in mesh.triangles.as_chunks::<3>().0 {
            let [a, b, c] = face.each_ref().map(world);
            let min = a[0].min(b[0]).min(c[0]);
            let max = a[0].max(b[0]).max(c[0]);
            if intersects(min, max) {
                bridges[0] += 1;
            }
            if min >= start && max <= end && !intersects(min, max) {
                area[usize::from(min > right)] +=
                    cross([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]).abs() / 2.;
            }
        }
        for line in mesh.lines[..mesh.surface_lines].as_chunks::<2>().0 {
            let [a, b] = line.each_ref().map(world);
            bridges[1] += usize::from(intersects(a[0].min(b[0]), a[0].max(b[0])));
        }
        let ratios = [
            area[0] / ((left - start) * 10.),
            area[1] / ((end - right) * 10.),
        ];
        println!(
            "boundary {left}..{right}, retained {ratios:?}, crossing faces/wires {bridges:?}, whole masked {}",
            mesh.masked_cells
        );
        assert_eq!(bridges, [0, 0]);
        assert!(ratios.iter().all(|r| *r > 0.90));
    }
    assert_eq!((mesh.masked_cells, mesh.recovered_cells), (0, 256));
}

// Measure only the lattice columns containing an analytical pole. Counting
// the entire viewport would hide a completely missing strip.
fn periodic_measurement(mesh: &Mesh, poles: &[f64], radius: f64) -> (f64, [usize; 2]) {
    let steps = (mesh.samples + mesh.omitted).isqrt() - 1;
    let width = 2. * radius / steps as f64;
    let mut columns = vec![false; steps];
    for &x in poles {
        columns[((x + radius) / width).floor() as usize] = true;
    }
    let world = |v: &Vertex| [0, 2].map(|i| radius * f64::from(v.position[i]) / 2.);
    let crosses = |lo: f64, hi: f64| poles.iter().any(|&x| lo <= x && x <= hi);
    let mut area = 0.;
    let mut bridges = [0; 2];
    for face in mesh.triangles.as_chunks::<3>().0 {
        let [a, b, c] = face.each_ref().map(world);
        let lo = a[0].min(b[0]).min(c[0]);
        let hi = a[0].max(b[0]).max(c[0]);
        if crosses(lo, hi) {
            bridges[0] += 1;
        } else if columns[(((lo + hi) / 2. + radius) / width).floor() as usize] {
            area += cross([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]).abs() / 2.;
        }
    }
    for wire in mesh.lines[..mesh.surface_lines].as_chunks::<2>().0 {
        let [a, b] = wire.each_ref().map(world);
        bridges[1] += usize::from(crosses(a[0].min(b[0]), a[0].max(b[0])));
    }
    let total = columns.iter().filter(|&&hit| hit).count() as f64 * width * 2. * radius;
    (area / total, bridges)
}

#[test]
fn periodic_poles_follow_frequency_and_phase() {
    use std::f64::consts::PI;
    for (function, shift) in [("sin", 0.), ("cos", 0.5)] {
        let mut graph = Graph::default();
        let source = format!("y/4+0.00000001/{function}(k*(x-a))^2");
        let root = symbio_core::parser::parse(&mut graph, &source).unwrap();
        for (k, a) in [(2., 0.113), (-3., -0.26)] {
            let params = BTreeMap::from([("k".into(), k), ("a".into(), a)]);
            let mesh = sample(
                &graph,
                root,
                &BTreeMap::new(),
                [-5., 5.],
                [-5., 5.],
                &params,
            )
            .unwrap();
            let poles: Vec<_> = (-10..=10)
                .map(|n| a + (f64::from(n) + shift) * PI / k)
                .filter(|x| x.abs() < 5.)
                .collect();
            let (area, bridges) = periodic_measurement(&mesh, &poles, 5.);
            println!(
                "{function} k={k} a={a}: {} poles, area {area}, crossings {bridges:?}, restored {}",
                poles.len(),
                mesh.recovered_cells
            );
            assert_eq!(bridges, [0, 0]);
            assert!(area > 0.70 && area <= 1.);
            assert_eq!(mesh.recovered_cells, poles.len() * 128);
        }
    }
}

#[test]
fn periodic_pair_between_same_sign_corners_is_not_bridged() {
    let mut graph = Graph::default();
    let root = symbio_core::parser::parse(&mut graph, "y/4+0.000000000001/sin((x-0.039)^2-0.0004)")
        .unwrap();
    let mesh = sample_resolution(
        &graph,
        root,
        128,
        &BTreeMap::new(),
        [-5., 5.],
        [-5., 5.],
        &BTreeMap::new(),
    )
    .unwrap();
    let mut poles = vec![0.019, 0.059];
    for i in 1..=8 {
        let d = (f64::from(i) * std::f64::consts::PI + 0.0004).sqrt();
        poles.extend([0.039 - d, 0.039 + d].into_iter().filter(|x| x.abs() < 5.));
    }
    let (area, bridges) = periodic_measurement(&mesh, &poles, 5.);
    println!("quadratic phase: area {area}, crossings {bridges:?}");
    assert_eq!(bridges, [0, 0]);
    assert!(area > 0.65);
}

#[test]
fn periodic_oblique_poles_respect_independent_axis_ranges_and_other_factors() {
    let mut graph = Graph::default();
    let root =
        symbio_core::parser::parse(&mut graph, "y/4+0.0000000001/(cos(x-2*y)*(x-3.21))").unwrap();
    let mesh = sample(
        &graph,
        root,
        &BTreeMap::new(),
        [1., 5.],
        [-1., 2.],
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(mesh.recovered_cells > 0);
    assert!(mesh.surface_lines > 0);
    let check = |vertices: &[Vertex]| {
        let mut sides = vertices.iter().map(|v| {
            let x = 3. + f64::from(v.position[0]);
            let y = 0.5 + 0.75 * f64::from(v.position[2]);
            let phase = x - 2. * y;
            assert!((x - 3.21).abs() > 1e-9 && phase.cos().abs() > 1e-9);
            (x > 3.21, (phase / std::f64::consts::PI + 0.5).floor())
        });
        let first = sides.next().unwrap();
        assert!(sides.all(|side| side == first));
    };
    for face in mesh.triangles.as_chunks::<3>().0 {
        check(face);
    }
    for wire in mesh.lines[..mesh.surface_lines].as_chunks::<2>().0 {
        check(wire);
    }
}

#[test]
fn periodic_unsupported_phase_preserves_the_sampled_gap() {
    let mut graph = Graph::default();
    let root = symbio_core::parser::parse(&mut graph, "y/4+0.00001/sin(exp(x)-1.13)").unwrap();
    let mesh = sample(
        &graph,
        root,
        &BTreeMap::new(),
        [-1., 1.],
        [-1., 1.],
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(mesh.recovered_cells, 0);
    assert!(mesh.masked_cells > 0);
    assert_eq!(
        periodic_measurement(&mesh, &[1.13_f64.ln()], 1.),
        (0., [0, 0])
    );
}
