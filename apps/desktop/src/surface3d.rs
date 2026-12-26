//! Rust-owned surface selection, sampling, camera and native renderer.
mod edges;
mod pole_mask;
mod tessellation;
use super::{
    UiError, error,
    layout::Panel,
    surface_gpu::{Gpu, Material, Vertex},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
#[cfg(test)]
use symbio_core::Domain;
use symbio_core::{
    Assumption,
    graph::{Graph, Id, Node},
};
use tauri::{Emitter, Manager};
const STEPS: usize = 64;
use crate::plot_trace::{Clock, DURATION, SAMPLE_COUNT, index_at};
use std::time::Instant;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphMode {
    Curve,
    #[default]
    Surface,
}

#[derive(Default)]
struct Playback {
    clock: Clock,
    values: Vec<Option<f64>>,
}
#[derive(Clone, Serialize)]
pub struct ViewState {
    pub mode: GraphMode,
    pub epoch: u64,
    pub cell: Option<u64>,
    pub comparisons: Vec<u64>,
    pub layers: Vec<LayerState>,
    pub generation: u64,
    pub revision: u64,
    pub branch: String,
    pub x_range: [f64; 2],
    pub y_range: [f64; 2],
    pub parameters: BTreeMap<String, f64>,
    pub orbit: [f32; 3],
    pub wire: bool,
    pub sampling: bool,
    pub samples: usize,
    pub omitted: usize,
    pub masked_cells: usize,
    pub clipped_faces: usize,
    pub recovered_cells: usize,
    pub heights: Option<[f64; 2]>,
    pub status: String,
}
impl Default for ViewState {
    fn default() -> Self {
        Self {
            mode: GraphMode::Surface,
            epoch: 0,
            cell: None,
            comparisons: vec![],
            layers: vec![],
            generation: 0,
            revision: 0,
            branch: String::new(),
            x_range: [-5., 5.],
            y_range: [-5., 5.],
            parameters: BTreeMap::new(),
            orbit: [0.7, 0.6, 1.],
            wire: true,
            sampling: false,
            samples: 0,
            omitted: 0,
            masked_cells: 0,
            clipped_faces: 0,
            recovered_cells: 0,
            heights: None,
            status: "surface_empty".into(),
        }
    }
}
const COLORS: [[u8; 3]; 4] = [[22, 101, 163], [190, 79, 0], [123, 69, 153], [0, 123, 99]];
#[derive(Clone, Serialize)]
pub struct LayerState {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    pub status: String,
    pub samples: usize,
    pub omitted: usize,
    pub masked_cells: usize,
    pub clipped_faces: usize,
    pub recovered_cells: usize,
    pub heights: Option<[f64; 2]>,
}
#[derive(Default)]
pub struct Surface3d {
    state: Mutex<ViewState>,
    playback: Mutex<Playback>,
    gpu: Mutex<Option<Gpu>>,
    ticket: AtomicU64,
    worker: Mutex<SamplingQueue>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Select {
        mode: Option<GraphMode>,
        id: u64,
    },
    Compare {
        ids: Vec<u64>,
    },
    Parameters {
        cell: u64,
        values: BTreeMap<String, f64>,
    },
    Range {
        x: [f64; 2],
        y: [f64; 2],
    },
    Orbit {
        yaw: f32,
        pitch: f32,
        zoom: f32,
    },
    Wire {
        enabled: bool,
    },
    Reset,
}
pub fn initialize(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    match tauri::async_runtime::block_on(Gpu::prepare(app)) {
        Ok(gpu) => *app.state::<Surface3d>().gpu.lock().unwrap() = Some(gpu),
        Err(e) => {
            eprintln!("Symbio 3D unavailable: {e}");
            app.state::<Surface3d>().state.lock().unwrap().status = "gpu_unavailable".into();
        }
    }
    app.state::<Surface3d>().state.lock().unwrap().cell = app
        .state::<super::Shared>()
        .0
        .lock()
        .unwrap()
        .core
        .project()
        .current()
        .selected;
    refresh(app);
    Ok(())
}
fn publish(app: &tauri::AppHandle) {
    let state = app.state::<Surface3d>();
    let view = state.state.lock().unwrap().clone();
    let _ = app.emit("symbio://surface", view);
    let target = app.clone();
    let _ = app.run_on_main_thread(move || draw(&target));
}
#[tauri::command]
pub fn surface_state(webview: tauri::Webview) -> Result<ViewState, UiError> {
    super::authorize(&webview)?;
    Ok(webview
        .state::<Surface3d>()
        .state
        .lock()
        .map_err(|_| error("internal_error"))?
        .clone())
}
#[tauri::command]
pub async fn surface_command(
    webview: tauri::Webview,
    command: Command,
    generation: u64,
    revision: u64,
) -> Result<ViewState, UiError> {
    super::authorize(&webview)?;
    let app = webview.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || apply_command(&app, command, generation, revision))
        .await
        .map_err(|_| error("internal_error"))?
}
fn apply_command(
    app: &tauri::AppHandle,
    command: Command,
    generation: u64,
    revision: u64,
) -> Result<ViewState, UiError> {
    let state = app.state::<Surface3d>();
    let preview = matches!(command, Command::Parameters { .. });
    let resample = matches!(
        command,
        Command::Parameters { .. }
            | Command::Select { .. }
            | Command::Compare { .. }
            | Command::Range { .. }
    );
    {
        let shared = app.state::<super::Shared>();
        let session = shared.0.lock().map_err(|_| error("internal_error"))?;
        session.check_generation(generation)?;
        if session.core.project().revision != revision {
            return Err(error("revision_conflict"));
        }
    }
    let selected = if let Command::Select { id, .. } = &command {
        let shared = app.state::<super::Shared>();
        let s = shared.0.lock().map_err(|_| error("internal_error"))?;
        if !s.core.project().current().cells.iter().any(|c| c.id == *id) {
            return Err(error("invalid_project"));
        }
        Some(*id)
    } else {
        None
    };
    if selected.is_some() {
        let layout = app.state::<super::workspace::Workspace>().snapshot();
        super::workspace::execute(
            app,
            super::layout::Command::Select {
                panel: Panel::Surface,
            },
            layout.revision,
        )?;
    }
    {
        let shared = app.state::<super::Shared>();
        let session = shared.0.lock().map_err(|_| error("internal_error"))?;
        session.check_generation(generation)?;
        if session.core.project().revision != revision {
            return Err(error("revision_conflict"));
        }
        let mut s = state.state.lock().map_err(|_| error("internal_error"))?;
        match command {
            Command::Select { mode, .. } => {
                if let Some(mode) = mode {
                    s.mode = mode;
                }
                s.cell = selected;
                s.comparisons.retain(|id| Some(*id) != selected);
            }
            Command::Compare { ids } => {
                validate_comparisons(
                    s.cell,
                    &ids,
                    &session
                        .core
                        .project()
                        .current()
                        .cells
                        .iter()
                        .map(|c| c.id)
                        .collect::<Vec<_>>(),
                )?;
                s.comparisons = ids;
            }
            Command::Parameters { cell, values } => {
                if s.cell != Some(cell) || s.generation != generation || s.revision != revision {
                    return Err(error("revision_conflict"));
                }
                if values.is_empty()
                    || values.iter().any(|(name, value)| {
                        !s.parameters.contains_key(name) || !(-5.0..=5.0).contains(value)
                    })
                {
                    return Err(error("surface_variable"));
                }
                s.parameters.extend(values);
            }
            Command::Range { x, y } => set_ranges(&mut s, x, y)?,
            Command::Orbit { yaw, pitch, zoom } => {
                if ![yaw, pitch, zoom].iter().all(|v| v.is_finite())
                    || !(-1.45..=1.45).contains(&pitch)
                    || !(0.35..=3.).contains(&zoom)
                {
                    return Err(error("domain_error"));
                }
                s.orbit = [yaw.rem_euclid(std::f32::consts::TAU), pitch, zoom];
            }
            Command::Wire { enabled } => s.wire = enabled,
            Command::Reset => s.orbit = ViewState::default().orbit,
        }
        if resample {
            state.ticket.fetch_add(1, Ordering::AcqRel);
        }
    }
    if resample {
        schedule_sampling(app, preview)
    } else {
        publish(app)
    }
    Ok(state.state.lock().unwrap().clone())
}
fn validate_comparisons(
    primary: Option<u64>,
    ids: &[u64],
    available: &[u64],
) -> Result<(), UiError> {
    if ids.len() > 3 {
        return Err(error("surface_compare_limit"));
    }
    let mut seen = std::collections::BTreeSet::new();
    if !ids.is_empty() && !primary.is_some_and(|id| available.contains(&id)) {
        return Err(error("invalid_project"));
    }
    for id in ids {
        if Some(*id) == primary || !available.contains(id) || !seen.insert(*id) {
            return Err(error("invalid_project"));
        }
    }
    Ok(())
}
fn set_ranges(state: &mut ViewState, x: [f64; 2], y: [f64; 2]) -> Result<(), UiError> {
    if [x, y]
        .iter()
        .any(|r| !r.iter().all(|v| v.is_finite() && v.abs() <= 1e6) || r[1] - r[0] < 1e-6)
    {
        return Err(error("surface_range"));
    }
    state.x_range = x;
    state.y_range = y;
    Ok(())
}
fn accepts(a: Option<&Assumption>, v: f64) -> bool {
    a.is_none_or(|a| a.accepts_real_sample(v))
}
struct Mesh {
    surface_lines: usize,
    triangles: Vec<Vertex>,
    lines: Vec<Vertex>,
    samples: usize,
    omitted: usize,
    masked_cells: usize,
    clipped_faces: usize,
    recovered_cells: usize,
    heights: [f64; 2],
}
fn surface_root(graph: &Graph, root: Id) -> Result<Id, &'static str> {
    match graph.nodes[root] {
        Node::Equation(_, rhs) if graph.dependent_symbol(root).as_deref() == Some("z") => Ok(rhs),
        Node::Equation(..) => Err("surface_equation"),
        _ => Ok(root),
    }
}

fn sample(
    graph: &Graph,
    root: Id,
    assumptions: &BTreeMap<String, Assumption>,
    x_range: [f64; 2],
    y_range: [f64; 2],
    parameters: &BTreeMap<String, f64>,
) -> Result<Mesh, &'static str> {
    sample_resolution(
        graph,
        root,
        STEPS,
        assumptions,
        x_range,
        y_range,
        parameters,
    )
}
fn sample_resolution(
    graph: &Graph,
    root: Id,
    steps: usize,
    assumptions: &BTreeMap<String, Assumption>,
    x_range: [f64; 2],
    y_range: [f64; 2],
    parameters: &BTreeMap<String, f64>,
) -> Result<Mesh, &'static str> {
    let root = surface_root(graph, root)?;
    for name in graph
        .symbols(root)
        .iter()
        .filter(|s| s.as_str() != "x" && s.as_str() != "y")
    {
        let value = parameters.get(name).ok_or("surface_variable")?;
        if !accepts(assumptions.get(name), *value) {
            return Err("domain_error");
        }
    }
    let mut sampler = graph.numeric_sampler(root).map_err(|_| "domain_error")?;
    let mut bindings = parameters.clone();
    bindings.insert("x".into(), 0.);
    bindings.insert("y".into(), 0.);
    let factors = sampler.divisor_factors().to_vec();
    let words = sampler.divisor_sign_words();
    let mut sample_point = |row: f64, col: f64, signs: Option<&mut [u64]>| {
        let x = x_range[0] + (x_range[1] - x_range[0]) * col / steps as f64;
        let y = y_range[0] + (y_range[1] - y_range[0]) * row / steps as f64;
        if !accepts(assumptions.get("x"), x) || !accepts(assumptions.get("y"), y) {
            return None;
        }
        *bindings.get_mut("x").unwrap() = x;
        *bindings.get_mut("y").unwrap() = y;
        match signs {
            Some(buffer) => sampler.evaluate_with_divisor_signs(&bindings, buffer),
            None => sampler.evaluate(&bindings),
        }
        .ok()
        .filter(|z| z.is_finite() && z.abs() <= 1e12)
    };
    let n = steps + 1;
    let mut values = vec![None; n * n];
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut count = 0;
    // Only two lattice rows are needed to compare every defined corner's
    // divisor signs. Keep distinct factors independent even in long products.
    let mut signs = vec![0u64; 2 * n * words];
    let mut pole_cells = vec![false; steps * steps];
    for i in 0..n {
        for j in 0..n {
            let offset = ((i % 2) * n + j) * words;
            if let Some(z) =
                sample_point(i as f64, j as f64, Some(&mut signs[offset..offset + words]))
            {
                values[i * n + j] = Some(z);
                min = min.min(z);
                max = max.max(z);
                count += 1;
            }
            if words > 0 && i > 0 && j > 0 {
                let mut sides = [(i - 1, j - 1), (i - 1, j), (i, j - 1), (i, j)]
                    .into_iter()
                    .filter(|&(r, c)| values[r * n + c].is_some())
                    .map(|(r, c)| {
                        let start = ((r % 2) * n + c) * words;
                        &signs[start..start + words]
                    });
                if let Some(first) = sides.next() {
                    pole_cells[(i - 1) * steps + j - 1] = sides.any(|side| side != first);
                }
            }
        }
    }
    if count == 0 {
        return Err("domain_error");
    }
    let mut evaluate = |r, c| sample_point(r, c, None);
    let span = max - min;
    // Global curvature heuristic: bound refinement to one extra level. Missing
    // samples do not imply smoothness, and this is not a numerical certificate.
    if steps == STEPS && count == n * n && span > 0. {
        let curved = (1..steps).any(|i| (1..steps).any(|j| {
            let second = |a: Option<f64>, b: Option<f64>, c: Option<f64>| {
                matches!((a,b,c), (Some(a),Some(b),Some(c)) if ((a-b)/span + (c-b)/span).abs() > 0.02)
            };
            second(values[i*n+j-1], values[i*n+j], values[i*n+j+1])
                || second(values[(i-1)*n+j], values[i*n+j], values[(i+1)*n+j])
        }));
        if curved {
            return sample_resolution(
                graph,
                root,
                steps * 2,
                assumptions,
                x_range,
                y_range,
                parameters,
            );
        }
    }
    let vertex = |i: f64, j: f64, z: f64, range: [f64; 2]| {
        let fraction = if range[0] == range[1] {
            0.5
        } else {
            (z - range[0]) / (range[1] - range[0])
        };
        let t = fraction as f32;
        Vertex {
            position: [
                -2. + 4. * j as f32 / steps as f32,
                (t - 0.5) * 2.5,
                -2. + 4. * i as f32 / steps as f32,
            ],
            color: [1.; 3],
        }
    };
    let lattice_range = [min, max];
    let periodic =
        pole_mask::recovery::PeriodicPoles::new(graph, &factors, parameters, [x_range, y_range]);
    let mut heights = lattice_range;
    let mut interior_patches = Vec::new();
    let mut ridge_patches = Vec::new();
    let shared_edges = edges::Edges::sample(steps, &values, span, &mut evaluate);
    // In (column, row) order. The center and edge heights are also patch vertices.
    const MIDPOINTS: [[f64; 2]; 5] = [[0.5, 0.5], [0.5, 0.], [0.5, 1.], [0., 0.5], [1., 0.5]];
    const CENTROIDS: [[f64; 2]; 2] = [[1. / 3., 1. / 3.], [2. / 3., 2. / 3.]];
    let mut geometry = tessellation::Geometry::default();
    let mut masked_cells = 0;
    let mut candidates = Vec::new();
    for i in 0..steps {
        for j in 0..steps {
            let edges = shared_edges.cell(i, j);
            let corners = [
                values[i * n + j],
                values[i * n + j + 1],
                values[(i + 1) * n + j],
                values[(i + 1) * n + j + 1],
            ];
            if pole_cells[i * steps + j]
                || edges.iter().any(|e| e.probes.contains(&None))
                || periodic.touches(
                    vertex(i as f64, j as f64, min, lattice_range),
                    vertex((i + 1) as f64, (j + 1) as f64, min, lattice_range),
                )
            {
                if steps == STEPS && count == n * n {
                    return sample_resolution(
                        graph,
                        root,
                        steps * 2,
                        assumptions,
                        x_range,
                        y_range,
                        parameters,
                    );
                }
                masked_cells += 1;
                if corners.iter().any(Option::is_some) {
                    candidates.push((i, j));
                }
                continue;
            }
            let mut probes = [0.; 7];
            let mut valid = true;
            for (probe, [u, v]) in MIDPOINTS.into_iter().chain(CENTROIDS).enumerate() {
                let z = match probe {
                    1 => edges[3].probes[1],
                    2 => edges[1].probes[1],
                    3 => edges[0].probes[1],
                    4 => edges[2].probes[1],
                    _ => evaluate(i as f64 + v, j as f64 + u),
                };
                if steps == STEPS && count == n * n {
                    let weights = [(1. - u) * (1. - v), u * (1. - v), (1. - u) * v, u * v];
                    let expected = corners
                        .into_iter()
                        .zip(weights)
                        .map(|(z, w)| z.unwrap() * w)
                        .sum::<f64>();
                    let mismatch = z.is_none_or(|z| {
                        let error = (z - expected).abs();
                        let rounding = 128. * f64::EPSILON * z.abs().max(expected.abs()).max(span);
                        error > rounding && error > 0.02 * span
                    });
                    if mismatch {
                        return sample_resolution(
                            graph,
                            root,
                            steps * 2,
                            assumptions,
                            x_range,
                            y_range,
                            parameters,
                        );
                    }
                }
                let Some(z) = z else {
                    valid = false;
                    break;
                };
                probes[probe] = z;
            }
            if !valid {
                if corners.iter().any(Option::is_some) {
                    candidates.push((i, j));
                }
                masked_cells += 1;
                continue;
            }
            let at = |row: f64, col: f64, z: f64| {
                vertex(i as f64 + row, j as f64 + col, z, lattice_range)
            };
            let offsets = [(0., 0.), (0., 1.), (1., 0.), (1., 1.)];
            let points =
                std::array::from_fn(|k| corners[k].map(|z| at(offsets[k].0, offsets[k].1, z)));
            let ridge = edges.iter().any(|edge| edge.ridge);
            let [Some(nw), Some(ne), Some(sw), Some(se)] = points else {
                let start = geometry.triangles.len();
                let wires = geometry.wires.len();
                if !ridge {
                    geometry.regular(points, i, j);
                }
                if start == geometry.triangles.len() && corners.iter().any(Option::is_some) {
                    geometry.wires.truncate(wires);
                    masked_cells += 1;
                    candidates.push((i, j));
                }
                continue;
            };
            let corners = corners.map(Option::unwrap);
            // Use canonical increasing-coordinate order for both incident cells.
            let endpoints = [(0, 2), (2, 3), (1, 3), (0, 1)];
            let steep = [(nw, sw), (sw, se), (ne, se), (nw, ne)]
                .map(|(a, b)| !tessellation::short_edge(a, b));
            if endpoints.iter().enumerate().any(|(side, &(a, b))| {
                steep[side] && !edges[side].ridge && !edges[side].gradual(corners[a], corners[b])
            }) {
                masked_cells += 1;
                continue;
            }
            if ridge {
                if let Some(patch) = edges::RidgePatch::sample(
                    i,
                    j,
                    corners,
                    edges,
                    steep,
                    [probes[0], probes[5], probes[6]],
                    &mut evaluate,
                ) {
                    patch.include_heights(&mut heights);
                    ridge_patches.push(patch);
                } else {
                    candidates.push((i, j));
                    masked_cells += 1;
                }
            } else if tessellation::needs_refinement([nw, ne, sw, se]) {
                let mids = std::array::from_fn(|k| {
                    let [col, row] = MIDPOINTS[k];
                    at(row, col, probes[k])
                });
                if !geometry.steep([nw, ne, sw, se], mids, i, j) {
                    masked_cells += 1;
                }
            } else {
                let patch = tessellation::InteriorPatch {
                    row: i,
                    col: j,
                    corners,
                    interior: [probes[0], probes[5], probes[6]],
                };
                if !patch.needs_refinement(span) {
                    geometry.regular(points, i, j);
                    continue;
                }
                if !patch.valid_faces(|row, col| evaluate(row, col).is_some()) {
                    candidates.push((i, j));
                    masked_cells += 1;
                    continue;
                }
                for z in patch.interior {
                    heights[0] = heights[0].min(z);
                    heights[1] = heights[1].max(z);
                }
                interior_patches.push(patch);
            }
        }
    }
    let recovery_scale = if span > 0. {
        lattice_range
    } else {
        [min - 1., min + 1.]
    };
    let mut recovered = pole_mask::recovery::PatchMesh::default();
    let mut recovered_cells = 0;
    if !candidates.is_empty()
        && let Some(domain) = pole_mask::recovery::DomainGuard::new(
            graph,
            root,
            &factors,
            parameters,
            [x_range, y_range],
            assumptions,
            periodic,
        )
    {
        let subdivisions = pole_mask::recovery::subdivisions(candidates.len());
        for (i, j) in candidates {
            let corners = [
                values[i * n + j],
                values[i * n + j + 1],
                values[(i + 1) * n + j],
                values[(i + 1) * n + j + 1],
            ];
            let cell = pole_mask::recovery::Cell {
                row: i,
                col: j,
                corners,
                edges: shared_edges.cell(i, j),
            };
            if cell.emit(
                subdivisions,
                &domain,
                &mut recovered,
                &mut heights,
                &mut evaluate,
                |r, c, z| vertex(r, c, z, recovery_scale),
            ) {
                recovered_cells += 1;
            }
        }
    }
    masked_cells -= recovered_cells;
    // Keep jump checks in the lattice scale. A newly discovered peak must
    // not cause an unrelated discontinuity to pass the steep-edge guard.
    if heights != lattice_range {
        let new_span = heights[1] - heights[0];
        let rescale = |y: f32| {
            (((min - heights[0]) / new_span + (f64::from(y) / 2.5 + 0.5) * (span / new_span))
                as f32
                - 0.5)
                * 2.5
        };
        for v in &mut geometry.triangles {
            v.position[1] = rescale(v.position[1]);
        }
        for v in &mut geometry.wires {
            v.position[1] = rescale(v.position[1] - 0.004) + 0.004;
        }
    }
    for patch in ridge_patches {
        patch.emit(&mut geometry, |row, col, z| vertex(row, col, z, heights));
    }
    for patch in interior_patches {
        patch.emit(&mut geometry, |row, col, z| vertex(row, col, z, heights));
    }
    let clipped_faces =
        pole_mask::clip(&mut geometry, graph, &factors, parameters, x_range, y_range);
    recovered.append(&mut geometry, |[r, c, z]| vertex(r, c, z, heights));
    let tessellation::Geometry {
        triangles,
        wires: mut lines,
    } = geometry;
    if triangles.is_empty() {
        return Err("domain_error");
    }
    let surface_lines = lines.len();
    // Floor grid plus distinct x / y / z axes; coordinates stay normalized for stable cameras.
    for k in 0..=8 {
        let p = -2. + k as f32 * 0.5;
        let color = [0.64, 0.72, 0.72];
        for (a, b) in [
            ([p, -1.35, -2.], [p, -1.35, 2.]),
            ([-2., -1.35, p], [2., -1.35, p]),
        ] {
            lines.extend([Vertex { position: a, color }, Vertex { position: b, color }]);
        }
    }
    Ok(Mesh {
        surface_lines,
        triangles,
        lines,
        samples: count,
        omitted: n * n - count,
        masked_cells,
        clipped_faces,
        recovered_cells,
        heights,
    })
}

fn linear(color: [u8; 3]) -> [f32; 3] {
    color.map(|c| {
        let c = c as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}
fn sample_group(
    graph: &Graph,
    inputs: &[(u64, String, Option<Id>)],
    assumptions: &BTreeMap<String, Assumption>,
    x: [f64; 2],
    y: [f64; 2],
    parameters: &BTreeMap<String, f64>,
) -> (Option<Mesh>, Vec<LayerState>) {
    let mut meshes = Vec::new();
    let mut layers = Vec::new();
    for (index, (id, name, root)) in inputs.iter().enumerate() {
        let color = COLORS[index % COLORS.len()];
        let result = root
            .ok_or("missing_reference")
            .and_then(|root| sample(graph, root, assumptions, x, y, parameters));
        let mut layer = LayerState {
            id: *id,
            name: name.clone(),
            color,
            status: "ready".into(),
            samples: 0,
            omitted: 0,
            masked_cells: 0,
            clipped_faces: 0,
            recovered_cells: 0,
            heights: None,
        };
        match result {
            Ok(mesh) => {
                layer.samples = mesh.samples;
                layer.omitted = mesh.omitted;
                layer.masked_cells = mesh.masked_cells;
                layer.clipped_faces = mesh.clipped_faces;
                layer.recovered_cells = mesh.recovered_cells;
                layer.heights = Some(mesh.heights);
                meshes.push((index, mesh));
            }
            Err(code) => layer.status = code.into(),
        }
        layers.push(layer);
    }
    if meshes.is_empty() {
        return (None, layers);
    }
    if inputs.len() == 1 {
        return (Some(meshes.remove(0).1), layers);
    }
    let heights = [
        meshes
            .iter()
            .map(|(_, m)| m.heights[0])
            .fold(f64::INFINITY, f64::min),
        meshes
            .iter()
            .map(|(_, m)| m.heights[1])
            .fold(f64::NEG_INFINITY, f64::max),
    ];
    let mut combined = Mesh {
        surface_lines: 0,
        triangles: vec![],
        lines: vec![],
        samples: 0,
        omitted: 0,
        masked_cells: 0,
        clipped_faces: 0,
        recovered_cells: 0,
        heights,
    };
    let floor = meshes[0].1.lines[meshes[0].1.surface_lines..].to_vec();
    for (index, mesh) in meshes {
        let color = linear(COLORS[index % COLORS.len()]);
        let old = mesh.heights;
        let span = heights[1] - heights[0];
        let remap = |mut v: Vertex, wire: bool| {
            let old_y = v.position[1] - if wire { 0.004 } else { 0. };
            let z = if old[1] == old[0] {
                old[0]
            } else {
                old[0] + (old_y as f64 / 2.5 + 0.5) * (old[1] - old[0])
            };
            v.position[1] = if span == 0. {
                0.
            } else {
                ((z - heights[0]) / span - 0.5) as f32 * 2.5
            };
            if wire {
                v.position[1] += 0.004;
                v.color = color.map(|c| c * 0.45)
            } else {
                v.color = color
            }
            v
        };
        combined
            .triangles
            .extend(mesh.triangles.into_iter().map(|v| remap(v, false)));
        combined.lines.extend(
            mesh.lines
                .into_iter()
                .take(mesh.surface_lines)
                .map(|v| remap(v, true)),
        );
        combined.samples += mesh.samples;
        combined.omitted += mesh.omitted;
        combined.masked_cells += mesh.masked_cells;
        combined.clipped_faces += mesh.clipped_faces;
        combined.recovered_cells += mesh.recovered_cells;
    }
    combined.surface_lines = combined.lines.len();
    combined.lines.extend(floor);
    (Some(combined), layers)
}
pub fn document_changed(app: &tauri::AppHandle) {
    let cell = app
        .state::<super::Shared>()
        .0
        .lock()
        .unwrap()
        .core
        .project()
        .current()
        .selected;
    {
        let state = app.state::<Surface3d>();
        let mut view = state.state.lock().unwrap();
        view.parameters.clear();
        view.cell = cell;
        view.comparisons.clear();
        view.layers.clear();
    }
    refresh(app);
}
struct SamplingJob {
    ticket: u64,
    graph: Graph,
    inputs: Vec<(u64, String, Option<Id>)>,
    assumptions: BTreeMap<String, Assumption>,
    view: ViewState,
}

#[derive(Default)]
struct SamplingQueue {
    running: bool,
    latest: Option<SamplingJob>,
}

fn sync_parameters(
    view: &mut ViewState,
    graph: &Graph,
    roots: impl Iterator<Item = Id>,
    assumptions: &BTreeMap<String, Assumption>,
    generation: u64,
    branch: &str,
) {
    let previous = std::mem::take(&mut view.parameters);
    let same_context = view.generation == generation && view.branch == branch;
    for root in roots.filter_map(|root| surface_root(graph, root).ok()) {
        for symbol in graph.symbols(root) {
            if symbol != "x" && symbol != "y" {
                let value = previous
                    .get(&symbol)
                    .copied()
                    .filter(|_| same_context)
                    .unwrap_or_else(|| {
                        // Start on a permitted slider notch if the domain contains one.
                        let condition = assumptions.get(&symbol);
                        [1., -1.]
                            .into_iter()
                            .chain((-500..=500).map(|i| f64::from(i) / 100.))
                            .find(|&value| accepts(condition, value))
                            .unwrap_or(1.)
                    });
                view.parameters.insert(symbol, value);
            }
        }
    }
}

pub fn refresh(app: &tauri::AppHandle) {
    schedule_sampling(app, false);
}

fn schedule_sampling(app: &tauri::AppHandle, preview: bool) {
    let state = app.state::<Surface3d>();
    let launch = {
        let shared = app.state::<super::Shared>();
        let session = shared.0.lock().unwrap();
        let p = session.core.project();
        let mut s = state.state.lock().unwrap();
        if s.generation != session.generation() {
            s.cell = p.current().selected;
            s.comparisons.clear();
        }
        let inputs: Vec<_> = s
            .cell
            .into_iter()
            .chain(
                s.comparisons
                    .iter()
                    .copied()
                    .filter(|_| s.mode == GraphMode::Surface),
            )
            .map(|id| {
                let cell = p.current().cells.iter().find(|cell| cell.id == id);
                (
                    id,
                    cell.map(|c| c.name.clone())
                        .unwrap_or_else(|| format!("#{id}")),
                    cell.map(|c| c.resolved_root.unwrap_or(c.root)),
                )
            })
            .collect();
        sync_parameters(
            &mut s,
            &p.graph,
            inputs.iter().filter_map(|input| input.2),
            &p.current().assumptions,
            session.generation(),
            &p.active,
        );
        if s.mode == GraphMode::Curve {
            s.parameters.clear();
        }
        s.epoch = state.ticket.fetch_add(1, Ordering::AcqRel) + 1;
        *state.playback.lock().unwrap() = Playback::default();
        s.sampling = true;
        if !preview || s.status != "ready" {
            s.status = "working".into();
            s.layers.clear();
            s.samples = 0;
            s.omitted = 0;
            s.masked_cells = 0;
            s.clipped_faces = 0;
            s.recovered_cells = 0;
            s.heights = None;
        }
        s.generation = session.generation();
        s.revision = p.revision;
        s.branch.clone_from(&p.active);
        let mut queue = state.worker.lock().unwrap();
        queue.latest = Some(SamplingJob {
            ticket: s.epoch,
            graph: p.graph.clone(),
            inputs,
            assumptions: p.current().assumptions.clone(),
            view: s.clone(),
        });
        !std::mem::replace(&mut queue.running, true)
    };
    publish(app);
    if launch {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || sample_pending(&app));
    }
}

fn sample_pending(app: &tauri::AppHandle) {
    let state = app.state::<Surface3d>();
    loop {
        let job = {
            let mut queue = state.worker.lock().unwrap();
            let Some(job) = queue.latest.take() else {
                queue.running = false;
                return;
            };
            job
        };
        let view = job.view;
        let mut values = Vec::new();
        let mut curve_error = None;
        let (result, layers) = if view.mode == GraphMode::Curve {
            let curve = job
                .inputs
                .first()
                .and_then(|entry| entry.2)
                .ok_or("surface_empty")
                .and_then(|root| {
                    super::plot::sample(&job.graph, root, &job.assumptions, view.x_range)
                });
            let mesh = match curve {
                Ok(curve) => {
                    values = curve.values;
                    let samples = values.iter().flatten().count();
                    Some(Mesh {
                        triangles: curve.vertices,
                        lines: vec![],
                        surface_lines: 0,
                        samples,
                        omitted: values.len() - samples,
                        masked_cells: 0,
                        clipped_faces: 0,
                        recovered_cells: 0,
                        heights: curve.heights,
                    })
                }
                Err(e) => {
                    curve_error = Some(e);
                    None
                }
            };
            (mesh, vec![])
        } else {
            sample_group(
                &job.graph,
                &job.inputs,
                &job.assumptions,
                view.x_range,
                view.y_range,
                &view.parameters,
            )
        };
        let mut s = state.state.lock().unwrap();
        if state.ticket.load(Ordering::Acquire) != job.ticket {
            continue;
        }
        state.playback.lock().unwrap().values = values;
        s.sampling = false;
        s.layers = layers;
        let mut gpu = state.gpu.lock().unwrap();
        match result {
            Some(mesh) => {
                s.samples = mesh.samples;
                s.omitted = mesh.omitted;
                s.masked_cells = mesh.masked_cells;
                s.clipped_faces = mesh.clipped_faces;
                s.recovered_cells = mesh.recovered_cells;
                s.heights = Some(mesh.heights);
                s.status = if gpu.is_some() {
                    "ready"
                } else {
                    "gpu_unavailable"
                }
                .into();
                if let Some(gpu) = gpu.as_mut() {
                    let material = if view.mode == GraphMode::Curve {
                        Material::Curve
                    } else if view.comparisons.is_empty() {
                        Material::Height
                    } else {
                        Material::Layer
                    };
                    gpu.upload(&mesh.triangles, &mesh.lines, material);
                }
            }
            None => {
                s.samples = 0;
                s.omitted = 0;
                s.masked_cells = 0;
                s.clipped_faces = 0;
                s.recovered_cells = 0;
                s.heights = None;
                s.status = s
                    .layers
                    .first()
                    .map(|l| l.status.clone())
                    .unwrap_or_else(|| curve_error.unwrap_or("surface_empty").into());
                if let Some(gpu) = gpu.as_mut() {
                    gpu.upload(&[], &[], Material::Curve);
                }
            }
        }
        drop(gpu);
        drop(s);
        publish(app);
    }
}
#[derive(Clone, Serialize)]
struct AxisFrame {
    generation: u64,
    comparisons: Vec<u64>,
    labels: Vec<super::axes3d::ScreenLabel>,
    cell: Option<u64>,
    revision: u64,
    x_range: [f64; 2],
    y_range: [f64; 2],
    orbit: [f32; 3],
    heights: Option<[f64; 2]>,
}
impl AxisFrame {
    fn new(view: &ViewState, labels: Vec<super::axes3d::ScreenLabel>) -> Self {
        Self {
            labels,
            generation: view.generation,
            comparisons: view.comparisons.clone(),
            cell: view.cell,
            revision: view.revision,
            x_range: view.x_range,
            y_range: view.y_range,
            orbit: view.orbit,
            heights: view.heights,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceAction {
    Read,
    Play,
    Pause,
    Seek(usize),
}
#[derive(Serialize)]
pub struct Progress {
    playing: bool,
    index: usize,
    elapsed: f64,
    duration: f64,
    last: usize,
    x: f64,
    y: Option<f64>,
}
#[tauri::command]
pub fn graph_playback(
    webview: tauri::Webview,
    epoch: u64,
    action: TraceAction,
) -> Result<Progress, UiError> {
    if webview.label() != "surface" {
        return Err(error("forbidden"));
    }
    let app = webview.app_handle();
    let state = app.state::<Surface3d>();
    let view = state.state.lock().map_err(|_| error("internal_error"))?;
    if epoch != view.epoch || view.sampling || view.status != "ready" {
        return Err(error("revision_conflict"));
    }
    let mut playback = state.playback.lock().map_err(|_| error("internal_error"))?;
    let now = Instant::now();
    match action {
        TraceAction::Read => (),
        TraceAction::Play => playback.clock.play(now),
        TraceAction::Pause => playback.clock.pause(now),
        TraceAction::Seek(i) => playback.clock.seek(i),
    }
    if !app
        .state::<super::workspace::Workspace>()
        .snapshot()
        .selected(Panel::Surface)
    {
        playback.clock.pause(now);
    }
    let elapsed = playback.clock.sample(now);
    let index = index_at(elapsed);
    let result = Progress {
        index,
        playing: playback.clock.playing(),
        elapsed: elapsed.as_secs_f64(),
        duration: DURATION.as_secs_f64(),
        last: SAMPLE_COUNT - 1,
        x: super::plot::abscissa(view.x_range, index),
        y: playback.values.get(index).copied().flatten(),
    };
    drop(playback);
    drop(view);
    draw_frame(app, true);
    Ok(result)
}
pub fn draw(app: &tauri::AppHandle) {
    draw_frame(app, false);
}
fn draw_frame(app: &tauri::AppHandle, playback_only: bool) {
    let workspace = app.state::<super::workspace::Workspace>();
    let layout = workspace.effective();
    let host = layout.host(Panel::Surface);
    let state = app.state::<Surface3d>();
    let s = state.state.lock().unwrap().clone();
    let elapsed = state.playback.lock().unwrap().clock.sample(Instant::now());
    let cutoff = if elapsed == DURATION {
        3.
    } else {
        super::plot::abscissa([-2., 2.], index_at(elapsed)) as f32
    };
    let mut gpu = state.gpu.lock().unwrap();
    let Some(gpu) = gpu.as_mut() else { return };
    for label in std::iter::once("main").chain(Panel::ALL.map(|p| p.window())) {
        if playback_only && label != host {
            continue;
        }
        let Some(window) = app.get_window(label) else {
            continue;
        };
        if !window.is_visible().unwrap_or(false) {
            continue;
        }
        let Ok(size) = workspace.size(&window) else {
            continue;
        };
        let scale = window.scale_factor().unwrap_or(1.);
        let rect = if label == host {
            if let Some(g) = layout.floating_group(Panel::Surface) {
                (g.active == Panel::Surface).then_some([
                    0,
                    workspace.inset(label),
                    size.width,
                    size.height.saturating_sub(workspace.inset(label)),
                ])
            } else {
                layout
                    .geometry([size.width, size.height], scale, workspace.inset(label))
                    .groups
                    .iter()
                    .find(|g| g.active == Panel::Surface)
                    .map(|g| g.rect)
            }
        } else {
            None
        };
        let region = rect.and_then(|[x, y, w, h]| {
            // Both captions overlay the viewport. Reserve the header and range controls.
            let top = ((if s.mode == GraphMode::Curve {
                116.
            } else {
                150.
            }) * scale)
                .round() as u32;
            let bottom = (64. * scale).round() as u32;
            (h > top + bottom && w > 0).then(|| [x, y + top, w, h - top - bottom])
        });
        let region = region.filter(|_| s.status == "ready");
        let aspect = region.map_or(1., |r| r[2] as f32 / r[3].max(1) as f32);
        let curve = s.mode == GraphMode::Curve;
        let matrix = if curve {
            [
                [0.47, 0., 0., 0.],
                [0., 0.92, 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ]
        } else {
            camera(s.orbit, aspect)
        };
        if !playback_only && label == host {
            if curve {
                gpu.upload_axes(&super::plot::axes(s.x_range));
                let _ = app.emit("symbio://surface-axes", AxisFrame::new(&s, vec![]));
            } else {
                let axes = s
                    .heights
                    .filter(|_| s.status == "ready" && s.wire && region.is_some())
                    .map(|z| super::axes3d::Axes::build(s.x_range, s.y_range, z, s.orbit[0]));
                gpu.upload_axes(axes.as_ref().map_or(&[], |a| a.lines.as_slice()));
                let labels = axes.as_ref().map_or_else(Vec::new, |a| a.project(matrix));
                let _ = app.emit("symbio://surface-axes", AxisFrame::new(&s, labels));
            }
        }
        if let Err(e) = gpu.draw(
            label,
            [size.width, size.height],
            region,
            &matrix,
            s.wire || curve,
            cutoff,
        ) {
            eprintln!("Symbio 3D: {e}");
        }
    }
}
fn camera([yaw, pitch, zoom]: [f32; 3], aspect: f32) -> [[f32; 4]; 4] {
    // Orbit basis targets the origin independently of Euler rotation order.
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let view = [
        [cy, -sp * sy, cp * sy, 0.],
        [0., cp, sp, 0.],
        [-sy, -sp * cy, cp * cy, 0.],
        [0., 0., -8., 1.],
    ];
    let projection = threex_core::Perspective {
        fov: 45.,
        aspect,
        near: 0.1,
        far: 100.,
        zoom: zoom * aspect.min(1.) * 0.88,
    }
    .matrix()
    .unwrap_or_else(|_| threex_core::identity());
    threex_core::multiply(projection, view)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surface_sampling_masks_domains_and_retains_exact_extents() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "x^2-y^2").unwrap();
        let m = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-2., 2.],
            [-2., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(m.samples, 4225);
        assert_eq!(m.heights, [-4., 4.]);
        assert!(!m.triangles.is_empty());
        assert!(
            m.triangles
                .iter()
                .flat_map(|v| v.position)
                .all(f32::is_finite)
        );
    }
    #[test]
    fn holes_are_not_bridged_and_unsupported_symbols_reject() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "1/x").unwrap();
        let m = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-2., 2.],
            [-2., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(m.omitted, 65);
        let root = symbio_core::parser::parse(&mut g, "t+x").unwrap();
        assert_eq!(
            sample(
                &g,
                root,
                &BTreeMap::new(),
                [-2., 2.],
                [-2., 2.],
                &BTreeMap::new()
            )
            .err(),
            Some("surface_variable")
        );
    }
    #[test]
    fn cameras_are_finite_for_extreme_allowed_orbits() {
        for pitch in [-1.45, 0., 1.45] {
            for aspect in [0.1, 1., 10.] {
                assert!(
                    camera([1., pitch, 3.], aspect)
                        .iter()
                        .flatten()
                        .all(|n| n.is_finite())
                );
            }
        }
    }
}

#[cfg(test)]
mod semantic_tests {
    use super::*;
    #[test]
    fn explicit_equations_and_assumption_domains_use_the_same_sampling_path() {
        let mut g = Graph::default();
        let root = symbio_core::latex::parse(&mut g, "z=x^2-y^2").unwrap();
        let a = BTreeMap::from([(
            "x".into(),
            Assumption {
                domain: Domain::Nonnegative,
                ..Default::default()
            },
        )]);
        let m = sample(&g, root, &a, [-2., 2.], [-2., 2.], &BTreeMap::new()).unwrap();
        assert_eq!(m.samples, 33 * 65);
        assert_eq!(m.omitted, 32 * 65);
        let bad = symbio_core::latex::parse(&mut g, "x^2+y^2=1").unwrap();
        assert_eq!(
            sample(&g, bad, &a, [-2., 2.], [-2., 2.], &BTreeMap::new()).err(),
            Some("surface_equation")
        );
    }
    #[test]
    fn orbit_keeps_the_origin_centered() {
        for yaw in [0., 0.7, 3.] {
            for pitch in [-1., 0.6, 1.] {
                let m = camera([yaw, pitch, 1.], 0.7);
                assert_eq!(m[3][0], 0.);
                assert_eq!(m[3][1], 0.);
                assert!(m[3][3] > 0.);
            }
        }
    }
}

#[cfg(test)]
mod range_tests {
    use super::*;
    #[test]
    fn separate_domains_change_numeric_bounds_independently() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "x+10*y").unwrap();
        let mesh = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-2., 2.],
            [10., 30.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.heights, [98., 302.]);
        assert_eq!(mesh.samples, 4225);
        let changed = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-1., 1.],
            [10., 30.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(changed.heights, [99., 301.]);
    }
    #[test]
    fn invalid_second_axis_never_changes_the_first_axis() {
        let mut view = ViewState::default();
        let before = (view.x_range, view.y_range);
        for bad in [[2., 2.], [3., -3.], [0., f64::NAN], [-1e7, 1.], [0., 1e-8]] {
            assert!(set_ranges(&mut view, [-2., 2.], bad).is_err());
            assert_eq!((view.x_range, view.y_range), before);
        }
        set_ranges(&mut view, [-2., 2.], [10., 30.]).unwrap();
        assert_eq!(view.x_range, [-2., 2.]);
        assert_eq!(view.y_range, [10., 30.]);
    }
}

#[cfg(test)]
mod transport_tests {
    #[test]
    fn frame_and_view_camera_stamps_have_identical_json_precision() {
        let view = super::ViewState::default();
        let frame = super::AxisFrame::new(&view, vec![]);
        let view: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&view).unwrap()).unwrap();
        let frame: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&frame).unwrap()).unwrap();
        assert_eq!(view["orbit"], frame["orbit"]);
    }
}

#[cfg(test)]
mod comparison_tests {
    use super::*;
    fn input(g: &mut Graph, id: u64, source: &str) -> (u64, String, Option<Id>) {
        (
            id,
            format!("s{id}"),
            Some(symbio_core::parser::parse(g, source).unwrap()),
        )
    }
    #[test]
    fn comparison_selection_is_bounded_unique_and_branch_local() {
        assert!(validate_comparisons(Some(1), &[2, 3, 4], &[1, 2, 3, 4]).is_ok());
        assert_eq!(
            validate_comparisons(Some(1), &[2, 3, 4, 5], &[1, 2, 3, 4, 5])
                .unwrap_err()
                .code,
            "surface_compare_limit"
        );
        for ids in [vec![1], vec![2, 2], vec![99]] {
            assert!(validate_comparisons(Some(1), &ids, &[1, 2]).is_err());
        }
        assert!(validate_comparisons(None, &[2], &[1, 2]).is_err());
        assert!(validate_comparisons(None, &[], &[]).is_ok());
        assert!(
            serde_json::from_str::<Command>(r#"{"kind":"compare","ids":[2],"extra":true}"#)
                .is_err()
        );
    }
    #[test]
    fn flat_planes_keep_their_absolute_height_separation() {
        let mut g = Graph::default();
        let inputs = [input(&mut g, 1, "0"), input(&mut g, 2, "10")];
        let (mesh, layers) = sample_group(
            &g,
            &inputs,
            &BTreeMap::new(),
            [-2., 2.],
            [-2., 2.],
            &BTreeMap::new(),
        );
        let mesh = mesh.unwrap();
        assert_eq!(mesh.heights, [0., 10.]);
        assert_eq!(mesh.samples, 8450);
        assert_eq!(layers.len(), 2);
        let n = sample(
            &g,
            inputs[0].2.unwrap(),
            &BTreeMap::new(),
            [-2., 2.],
            [-2., 2.],
            &BTreeMap::new(),
        )
        .unwrap()
        .triangles
        .len();
        assert!(
            mesh.triangles[..n]
                .iter()
                .all(|v| (v.position[1] + 1.25).abs() < 1e-6)
        );
        assert!(
            mesh.triangles[n..]
                .iter()
                .all(|v| (v.position[1] - 1.25).abs() < 1e-6)
        );
        assert_ne!(mesh.triangles[0].color, mesh.triangles[n].color);
        assert!(
            mesh.lines[mesh.surface_lines..]
                .iter()
                .all(|v| v.position[1] == -1.35)
        );
        assert_eq!(mesh.lines.len() - mesh.surface_lines, 36);
    }
    #[test]
    fn curves_share_one_height_scale_and_small_values_are_not_flattened() {
        let mut g = Graph::default();
        let inputs = [input(&mut g, 1, "x"), input(&mut g, 2, "2*x")];
        let (mesh, _) = sample_group(
            &g,
            &inputs,
            &BTreeMap::new(),
            [-1., 1.],
            [2., 3.],
            &BTreeMap::new(),
        );
        let mesh = mesh.unwrap();
        assert_eq!(mesh.heights, [-2., 2.]);
        let count = sample(
            &g,
            inputs[0].2.unwrap(),
            &BTreeMap::new(),
            [-1., 1.],
            [2., 3.],
            &BTreeMap::new(),
        )
        .unwrap()
        .triangles
        .len();
        assert!(
            mesh.triangles[..count]
                .iter()
                .all(|v| v.position[1].abs() <= 0.625001)
        );
        let tiny = [input(&mut g, 3, "0"), input(&mut g, 4, "1/1000000000000")];
        let (mesh, _) = sample_group(
            &g,
            &tiny,
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        );
        let mesh = mesh.unwrap();
        assert!(mesh.triangles.iter().any(|v| v.position[1] > 1.2));
        assert!(mesh.triangles.iter().any(|v| v.position[1] < -1.2));
        let root = symbio_core::parser::parse(&mut g, "x/1000000000000").unwrap();
        let m = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(m.triangles.iter().any(|v| v.position[1].abs() > 1.2));
    }
    #[test]
    fn failures_are_per_layer_and_no_valid_geometry_is_fabricated() {
        let mut g = Graph::default();
        let inputs = [
            input(&mut g, 1, "t+x"),
            input(&mut g, 2, "x+y"),
            (3, "deleted".into(), None),
        ];
        let (mesh, layers) = sample_group(
            &g,
            &inputs,
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        );
        assert!(mesh.is_some());
        assert_eq!(layers[0].status, "surface_variable");
        assert_eq!(layers[1].status, "ready");
        assert_eq!(layers[2].status, "missing_reference");
        assert_eq!(mesh.unwrap().samples, 4225);
        let (mesh, layers) = sample_group(
            &g,
            &[inputs[0].clone(), inputs[2].clone()],
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        );
        assert!(mesh.is_none());
        assert!(layers.iter().all(|l| l.heights.is_none()));
        assert!(
            sample_group(
                &g,
                &[],
                &BTreeMap::new(),
                [-1., 1.],
                [-1., 1.],
                &BTreeMap::new()
            )
            .0
            .is_none()
        );
    }
    #[test]
    fn assumptions_holes_ranges_and_geometry_recompute_together() {
        let mut g = Graph::default();
        let inputs = [input(&mut g, 1, "1/x"), input(&mut g, 2, "x+y")];
        let assumptions = BTreeMap::from([(
            "x".into(),
            Assumption {
                domain: Domain::Positive,
                ..Default::default()
            },
        )]);
        let (mesh, layers) = sample_group(
            &g,
            &inputs,
            &assumptions,
            [-1., 1.],
            [10., 30.],
            &BTreeMap::new(),
        );
        let mesh = mesh.unwrap();
        assert_eq!(mesh.samples, 2 * 32 * 65);
        assert!(layers.iter().all(|l| l.omitted == 33 * 65));
        assert!(
            mesh.triangles
                .iter()
                .flat_map(|v| v.position)
                .all(f32::is_finite)
        );
        let first = mesh.heights;
        let (changed, _) = sample_group(
            &g,
            &inputs,
            &assumptions,
            [1., 2.],
            [-1., 1.],
            &BTreeMap::new(),
        );
        assert_ne!(first, changed.unwrap().heights);
    }
    #[test]
    fn single_surface_retains_original_geometry_and_palette() {
        let mut g = Graph::default();
        let inputs = [input(&mut g, 1, "x^2-y^2")];
        let reference = sample(
            &g,
            inputs[0].2.unwrap(),
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        )
        .unwrap();
        let (mesh, _) = sample_group(
            &g,
            &inputs,
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        );
        let mesh = mesh.unwrap();
        assert_eq!(mesh.heights, reference.heights);
        assert_eq!(mesh.triangles.len(), reference.triangles.len());
        assert_eq!(mesh.lines.len(), reference.lines.len());
        assert_eq!(mesh.triangles[0].color, reference.triangles[0].color);
    }
    #[test]
    fn axis_stamps_include_document_generation_and_comparison_identity() {
        let view = ViewState {
            cell: Some(1),
            comparisons: vec![2, 3],
            generation: 9,
            ..Default::default()
        };
        let v = serde_json::to_value(AxisFrame::new(&view, vec![])).unwrap();
        assert_eq!(v["generation"], 9);
        assert_eq!(v["comparisons"], serde_json::json!([2, 3]));
        let bytes = serde_json::to_vec(&view).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("triangles"));
        assert!(!text.contains("vertices"));
    }
}

#[cfg(test)]
mod adaptive_sampling_tests {
    use super::*;
    #[test]
    fn curved_surfaces_refine_once_while_planes_keep_the_base_grid() {
        let mut g = Graph::default();
        let plane = symbio_core::parser::parse(&mut g, "x+y").unwrap();
        let wave = symbio_core::parser::parse(&mut g, "sin(40*x)*cos(30*y)").unwrap();
        let a = BTreeMap::new();
        assert_eq!(
            sample(&g, plane, &a, [-2., 2.], [-2., 2.], &BTreeMap::new())
                .unwrap()
                .samples,
            65 * 65
        );
        let m = sample(&g, wave, &a, [-2., 2.], [-2., 2.], &BTreeMap::new()).unwrap();
        assert_eq!(m.samples, 129 * 129);
        assert_eq!(m.omitted, 0);
        assert!(
            m.triangles
                .iter()
                .all(|v| v.position.iter().all(|x| x.is_finite()))
        );
    }
}

#[cfg(test)]
mod midpoint_sampling_tests {
    use super::*;
    #[test]
    fn lattice_aligned_oscillations_are_not_treated_as_flat() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "cos(201.06192982974676*x)+y").unwrap();
        let m = sample(
            &g,
            root,
            &BTreeMap::new(),
            [0., 2.],
            [0., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(m.samples, 129 * 129);
        assert!(m.heights[0] < -0.99 && m.heights[1] > 0.99);
        let flat = symbio_core::parser::parse(&mut g, "3").unwrap();
        assert_eq!(
            sample(
                &g,
                flat,
                &BTreeMap::new(),
                [0., 2.],
                [0., 2.],
                &BTreeMap::new()
            )
            .unwrap()
            .samples,
            65 * 65
        );
    }
}

#[cfg(test)]
mod interior_domain_tests {
    use super::*;
    #[test]
    fn valid_corners_do_not_bridge_an_undefined_cell_center() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "sqrt((x-0.00390625)^2-0.000001)").unwrap();
        let m = sample_resolution(
            &g,
            root,
            128,
            &BTreeMap::new(),
            [0., 1.],
            [0., 1.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(m.omitted, 0); // All grid points are valid, unlike the interior.
        let hole = -2. + 4. * 0.00390625;
        for triangle in m.triangles.as_chunks::<3>().0 {
            let min = triangle
                .iter()
                .map(|v| v.position[0])
                .fold(f32::INFINITY, f32::min);
            let max = triangle
                .iter()
                .map(|v| v.position[0])
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(!(min < hole && max > hole));
        }
    }
}

#[cfg(test)]
mod parameter_tests {
    use super::*;
    use symbio_core::latex;

    #[test]
    fn saddle_and_comparison_share_a_parameter_and_respect_its_domain() {
        let mut graph = Graph::default();
        let saddle = latex::parse(&mut graph, "z=a(x^2-y^2)").unwrap();
        let plane = latex::parse(&mut graph, "a+x").unwrap();
        let other = latex::parse(&mut graph, "y").unwrap();
        let inputs = [
            (1, "s".into(), Some(saddle)),
            (2, "p".into(), Some(plane)),
            (3, "y".into(), Some(other)),
        ];
        let mut view = ViewState::default();
        sync_parameters(
            &mut view,
            &graph,
            inputs.iter().filter_map(|v| v.2),
            &BTreeMap::new(),
            1,
            "main",
        );
        assert_eq!(view.parameters, BTreeMap::from([("a".into(), 1.)]));
        let assumptions = BTreeMap::from([(
            "a".into(),
            Assumption {
                domain: Domain::Positive,
                ..Default::default()
            },
        )]);
        for coefficient in [0.5, 2., -1.] {
            view.parameters.insert("a".into(), coefficient);
            let (_, layers) = sample_group(
                &graph,
                &inputs,
                &assumptions,
                [-2., 2.],
                [-2., 2.],
                &view.parameters,
            );
            if coefficient > 0. {
                assert_eq!(
                    layers[0].heights,
                    Some([-4. * coefficient, 4. * coefficient])
                );
                assert_eq!(
                    layers[1].heights,
                    Some([coefficient - 2., coefficient + 2.])
                );
            } else {
                assert!(
                    layers[..2]
                        .iter()
                        .all(|layer| layer.status == "domain_error")
                );
            }
            assert_eq!(layers[2].heights, Some([-2., 2.]));
        }
    }

    #[test]
    fn negative_parameter_starts_in_domain_and_masks_excluded_axis_samples() {
        let mut graph = Graph::default();
        let root = latex::parse(&mut graph, "a+x").unwrap();
        let mut view = ViewState::default();
        let negative = Assumption {
            domain: Domain::Negative,
            ..Default::default()
        };
        let assumptions = BTreeMap::from([("a".into(), negative.clone()), ("x".into(), negative)]);
        sync_parameters(
            &mut view,
            &graph,
            [root].into_iter(),
            &assumptions,
            1,
            "main",
        );
        assert_eq!(view.parameters["a"], -1.);
        let mesh = sample(
            &graph,
            root,
            &assumptions,
            [-2., 2.],
            [-2., 2.],
            &view.parameters,
        )
        .unwrap();
        assert_eq!(mesh.samples, 32 * 65);
        assert_eq!(mesh.heights, [-3., -1.00390625]);
    }

    #[test]
    fn moving_the_parameter_moves_the_hole_and_new_contexts_start_fresh() {
        let mut graph = Graph::default();
        let root = latex::parse(&mut graph, "1/(x-a)").unwrap();
        let implicit = latex::parse(&mut graph, "z=z+x").unwrap();
        assert_eq!(surface_root(&graph, implicit), Err("surface_equation"));
        let mut view = ViewState {
            generation: 7,
            branch: "main".into(),
            parameters: BTreeMap::from([("a".into(), 0.5), ("unused".into(), 2.)]),
            ..Default::default()
        };
        sync_parameters(
            &mut view,
            &graph,
            [root].into_iter(),
            &BTreeMap::new(),
            7,
            "main",
        );
        assert_eq!(view.parameters, BTreeMap::from([("a".into(), 0.5)]));
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [-2., 2.],
            [-2., 2.],
            &view.parameters,
        )
        .unwrap();
        assert_eq!(mesh.omitted, 65);
        assert!(mesh.triangles.as_chunks::<3>().0.iter().all(|t| {
            t.iter().all(|v| v.position[0] < 0.5) || t.iter().all(|v| v.position[0] > 0.5)
        }));
        for (generation, branch) in [(7, "other"), (8, "main")] {
            view.parameters.insert("a".into(), 3.);
            sync_parameters(
                &mut view,
                &graph,
                [root].into_iter(),
                &BTreeMap::new(),
                generation,
                branch,
            );
            assert_eq!(view.parameters["a"], 1.);
        }
    }
}

#[cfg(test)]
mod off_center_domain_tests {
    use super::*;

    #[test]
    fn edge_and_triangle_interior_holes_are_left_open() {
        for (x, y, source) in [
            (
                0.5 / 128.,
                8. / 128.,
                "sqrt((x-1/256)^2+(y-1/16)^2-1/4000000)",
            ),
            (
                1. / 384.,
                1. / 384.,
                "sqrt((x-1/384)^2+(y-1/384)^2-1/4000000)",
            ),
            (0.5 / 128., 8. / 128., "1/((x-1/256)^2+(y-1/16)^2)"),
        ] {
            let mut graph = Graph::default();
            let root = symbio_core::parser::parse(&mut graph, source).unwrap();
            let mesh = sample_resolution(
                &graph,
                root,
                128,
                &BTreeMap::new(),
                [0., 1.],
                [0., 1.],
                &BTreeMap::new(),
            )
            .unwrap();
            assert_eq!(mesh.omitted, 0);
            assert!(mesh.recovered_cells > 0);
            let target = [-2. + 4. * x as f32, -2. + 4. * y as f32];
            for triangle in mesh.triangles.as_chunks::<3>().0 {
                let crosses = (0..3)
                    .map(|i| {
                        let a = triangle[i].position;
                        let b = triangle[(i + 1) % 3].position;
                        (b[0] - a[0]) * (target[1] - a[2]) - (b[2] - a[2]) * (target[0] - a[0])
                    })
                    .collect::<Vec<_>>();
                assert!(
                    !(crosses.iter().all(|v| *v >= 0.) || crosses.iter().all(|v| *v <= 0.)),
                    "triangle bridges a detected hole in {source}"
                );
            }
            for line in mesh.lines[..mesh.surface_lines].as_chunks::<2>().0 {
                let a = line[0].position;
                let b = line[1].position;
                assert!(
                    !(a[2] == target[1]
                        && b[2] == target[1]
                        && a[0].min(b[0]) < target[0]
                        && target[0] < a[0].max(b[0]))
                );
            }
        }
    }

    #[test]
    fn crossed_waves_that_agree_at_corners_and_centers_refine() {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(
            &mut graph,
            "cos(201.06192982974676*x)*cos(201.06192982974676*y)+10*y",
        )
        .unwrap();
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [0., 2.],
            [0., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.samples, 129 * 129);
        assert!(mesh.heights[0] < -0.99 && mesh.heights[1] > 20.99);
    }
    #[test]
    fn steep_crossed_waves_cover_the_domain_without_bridging_jumps() {
        let mut graph = Graph::default();
        let wave = symbio_core::parser::parse(
            &mut graph,
            "cos(201.06192982974676*x)*cos(201.06192982974676*y)",
        )
        .unwrap();
        let mesh = sample(
            &graph,
            wave,
            &BTreeMap::new(),
            [0., 2.],
            [0., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.samples, 129 * 129);
        assert_eq!(mesh.masked_cells, 0);
        let mut area = 0.;
        for triangle in mesh.triangles.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|v| v.position);
            area += ((b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2])) as f64 * 0.5;
            for v in triangle {
                let [x, z, y] = v.position;
                let wave =
                    |coord: f32| (32. * std::f64::consts::PI * (f64::from(coord) + 2.)).cos();
                assert!((f64::from(z) - 1.25 * wave(x) * wave(y)).abs() < 1e-5);
            }
        }
        assert_eq!(area, 16.);
        assert!(mesh.surface_lines > 0);
        let jump = symbio_core::parser::parse(&mut graph, "(x-0.123)/abs(x-0.123)").unwrap();
        let mesh = sample(
            &graph,
            jump,
            &BTreeMap::new(),
            [0., 2.],
            [0., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        let cut = -2. + 2. * 0.123;
        let on_one_side = |vertices: &[Vertex]| {
            vertices.iter().all(|v| v.position[0] < cut)
                || vertices.iter().all(|v| v.position[0] > cut)
        };
        assert!(
            mesh.triangles
                .as_chunks::<3>()
                .0
                .iter()
                .all(|face| on_one_side(face))
        );
        assert!(
            mesh.lines[..mesh.surface_lines]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|line| on_one_side(line))
        );
    }

    #[test]
    fn local_quarter_probes_respect_narrow_domain_holes() {
        let mut graph = Graph::default();
        // On the final grid, x = 1/256 is a quarter of the way across the first cell.
        let root = symbio_core::parser::parse(
            &mut graph,
            "cos(201.06192982974676*x)+0.00001*sqrt((x-1/256)^2-1/10000000000)",
        )
        .unwrap();
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [0., 2.],
            [0., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.omitted, 0);
        assert_eq!((mesh.masked_cells, mesh.recovered_cells), (0, 128));
        let cut = -2. + 2. / 256.;
        let avoids_cut = |primitive: &[Vertex]| {
            primitive.iter().all(|v| v.position[0] < cut - 0.00002)
                || primitive.iter().all(|v| v.position[0] > cut + 0.00002)
        };
        assert!(
            mesh.triangles
                .as_chunks::<3>()
                .0
                .iter()
                .all(|v| avoids_cut(v))
        );
        assert!(
            mesh.lines[..mesh.surface_lines]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|v| avoids_cut(v))
        );
        assert!(mesh.triangles.iter().any(|v| v.position[0] < cut));
    }

    #[test]
    fn comparisons_report_masked_cells_and_respect_parameter_domains() {
        let mut graph = Graph::default();
        let hole =
            symbio_core::parser::parse(&mut graph, "sqrt((x-a)^2+(y-1/16)^2-1/4000000)+sin(40*x)")
                .unwrap();
        let plane = symbio_core::parser::parse(&mut graph, "x+y").unwrap();
        let inputs = [
            (1, "hole".into(), Some(hole)),
            (2, "plane".into(), Some(plane)),
        ];
        let assumptions = BTreeMap::from([(
            "a".into(),
            Assumption {
                domain: Domain::Positive,
                ..Default::default()
            },
        )]);
        for value in [1. / 256., -1.] {
            let parameters = BTreeMap::from([("a".into(), value)]);
            let (mesh, layers) = sample_group(
                &graph,
                &inputs,
                &assumptions,
                [0., 1.],
                [0., 1.],
                &parameters,
            );
            let mesh = mesh.unwrap();
            assert_eq!(layers[1].masked_cells, 0);
            assert_eq!(mesh.masked_cells, layers[0].masked_cells);
            if value > 0. {
                assert!(layers[0].recovered_cells > 0);
                assert_eq!(mesh.recovered_cells, layers[0].recovered_cells);
                assert_eq!(layers[0].omitted, 0);
                assert_eq!(layers[0].status, "ready");
            } else {
                assert_eq!(layers[0].status, "domain_error");
                assert_eq!(mesh.masked_cells, 0);
            }
            let json = serde_json::to_value(&layers).unwrap();
            assert_eq!(json[0]["masked_cells"], mesh.masked_cells);
            assert_eq!(json[0]["recovered_cells"], mesh.recovered_cells);
        }
    }
}

#[cfg(test)]
mod interior_curvature_tests {
    use super::*;

    fn height_at(mesh: &Mesh, target: [f64; 2]) -> Option<f64> {
        let cross = |x: f64, y: f64, u: f64, v: f64| x * v - y * u;
        for face in mesh.triangles.as_chunks::<3>().0 {
            if [0, 2].into_iter().zip(target).any(|(axis, value)| {
                face.iter().all(|v| f64::from(v.position[axis]) < value)
                    || face.iter().all(|v| f64::from(v.position[axis]) > value)
            }) {
                continue;
            }
            let [a, b, c] = face.map(|v| v.position.map(f64::from));
            let det = cross(b[0] - a[0], b[2] - a[2], c[0] - a[0], c[2] - a[2]);
            let u = cross(target[0] - a[0], target[1] - a[2], c[0] - a[0], c[2] - a[2]) / det;
            let v = cross(b[0] - a[0], b[2] - a[2], target[0] - a[0], target[1] - a[2]) / det;
            if u >= 0. && v >= 0. && u + v <= 1. {
                let z = a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]);
                return Some(
                    mesh.heights[0] + (z / 2.5 + 0.5) * (mesh.heights[1] - mesh.heights[0]),
                );
            }
        }
        None
    }

    #[test]
    fn a_transverse_ridge_survives_without_a_sloping_background() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "exp(-2400*(y+1.07421875)^2)").unwrap();
        let mesh = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-5., 5.],
            [-5., 5.],
            &BTreeMap::new(),
        )
        .unwrap();
        for x in [-1.5, 0., 1.25] {
            assert!((height_at(&mesh, [x, -1.07421875 / 2.5]).unwrap() - 1.).abs() < 1e-6);
        }
    }

    #[test]
    fn lattice_pole_recovers_finite_heights_beyond_the_old_scale() {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(&mut graph, "1/x").unwrap();
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [-2., 2.],
            [-2., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.recovered_cells, 128);
        assert!(mesh.heights[0] < -16. && mesh.heights[1] > 16.);
        for x in [-0.046875, 0.046875] {
            assert!((height_at(&mesh, [x, 0.]).unwrap() - 1. / x).abs() < 0.0001);
        }
        assert!(height_at(&mesh, [0., 0.]).is_none());
    }

    #[test]
    fn sine_pole_recovers_both_sides_without_filling_the_gap() {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(&mut graph, "y/4+0.00001/sin(x-0.113)").unwrap();
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [-1., 1.],
            [-1., 1.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!((mesh.recovered_cells, mesh.masked_cells), (128, 0));
        for x in [0.111, 0.115] {
            assert!(height_at(&mesh, [2. * x, 0.]).is_some());
        }
        assert!(height_at(&mesh, [2. * 0.113, 0.]).is_none());
    }

    #[test]
    fn positive_denominator_with_an_even_order_pole_is_not_bridged() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "y+0.0000001/(x-0.123)^2").unwrap();
        let mesh = sample_resolution(
            &g,
            root,
            8,
            &BTreeMap::new(),
            [0., 1.],
            [0., 1.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!((mesh.masked_cells, mesh.recovered_cells), (0, 8));
        assert!(height_at(&mesh, [-2. + 4. * 0.123, 0.]).is_none());
    }

    #[test]
    fn a_quarter_cell_ridge_is_continuous_and_an_oblique_pole_stays_open() {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(
            &mut graph,
            "exp(-2400*(x+1.07421875)^2)+y/4+0.0005/(x-y/4-1.713)",
        )
        .unwrap();
        let mesh = sample(
            &graph,
            root,
            &BTreeMap::new(),
            [-5., 5.],
            [-5., 5.],
            &BTreeMap::new(),
        )
        .unwrap();
        let x = -1.07421875;
        let mut max_error: f64 = 0.;
        for k in 0..=256 {
            let y = -5. + 10. * f64::from(k) / 256.;
            let plotted = height_at(&mesh, [x / 2.5, y / 2.5]).unwrap();
            let exact = 1. + y / 4. + 0.0005 / (x - y / 4. - 1.713);
            max_error = max_error.max((plotted - exact).abs());
        }
        let crosses = |face: &[Vertex]| {
            let side = |v: &Vertex| {
                2.5 * (f64::from(v.position[0]) - f64::from(v.position[2]) / 4.) - 1.713
            };
            face.iter().any(|v| side(v) > 0.) && face.iter().any(|v| side(v) < 0.)
        };
        let faces = mesh
            .triangles
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| crosses(t.as_slice()))
            .count();
        let wires = mesh.lines[..mesh.surface_lines]
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|l| crosses(l.as_slice()))
            .count();
        eprintln!(
            "ridge max error={max_error:.9}, crossing triangles={faces}, crossing wires={wires}, masked={}, samples={}",
            mesh.masked_cells, mesh.samples
        );
        // Inspect both sides of every internal seam in the ridge's lattice
        // column. Compare the full xyz endpoints submitted to the GPU.
        let mut segments = BTreeMap::new();
        for face in mesh.triangles.as_chunks::<3>().0 {
            for k in 0..3 {
                let a = face[k].position;
                let b = face[(k + 1) % 3].position;
                let row = (a[2] + 2.) * 32.;
                if a[2] == b[2]
                    && row.fract() == 0.
                    && (1.0..=127.0).contains(&row)
                    && a[0].min(b[0]) >= -0.4375
                    && a[0].max(b[0]) <= -0.40625
                {
                    let pair = if a[0] < b[0] { [a, b] } else { [b, a] };
                    *segments
                        .entry(pair.map(|p| p.map(f32::to_bits)))
                        .or_insert(0) += 1;
                }
            }
        }
        assert_eq!(segments.len(), 127 * 4);
        assert!(segments.values().all(|&incident| incident == 2));
        assert!(max_error < 1e-6);
        assert_eq!((faces, wires), (0, 0));
    }

    #[test]
    fn interior_trough_sets_the_scale_even_if_every_corner_is_zero() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(&mut g, "-x*(1-x)*y*(1-y)/1000000000").unwrap();
        let mesh = sample_resolution(
            &g,
            root,
            1,
            &BTreeMap::new(),
            [0., 1.],
            [0., 1.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.heights, [-0.0625e-9, 0.]);
        assert_eq!(height_at(&mesh, [0., 0.]), Some(mesh.heights[0]));
        assert_eq!(mesh.triangles.len() / 3, 8);
    }

    #[test]
    fn a_hole_at_a_new_triangle_centroid_recovers_only_its_regular_region() {
        let mut g = Graph::default();
        // In the first cell, the first new face center is at column 1/9, row 4/9.
        let root = symbio_core::parser::parse(
            &mut g,
            "x*(1-x)*(2-x)*y*(1-y)*(2-y)+(x+y)/100+0.0001*sqrt((x-1/9)^2+(y-4/9)^2-0.000001)",
        )
        .unwrap();
        let mesh = sample_resolution(
            &g,
            root,
            2,
            &BTreeMap::new(),
            [0., 2.],
            [0., 2.],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(mesh.omitted, 0);
        assert_eq!((mesh.masked_cells, mesh.recovered_cells), (0, 1));
        assert!(height_at(&mesh, [-1., -1.]).is_some());
        assert!(height_at(&mesh, [-2. + 2. / 9., -2. + 8. / 9.]).is_none());
        assert!(!mesh.triangles.is_empty());
    }

    #[test]
    fn narrow_peak_between_flat_corners_keeps_its_height() {
        let mut g = Graph::default();
        let root = symbio_core::parser::parse(
            &mut g,
            "exp(-((x+2)^2+y^2))/2000+exp(-800*((x-2.0703125)^2+(y-0.0390625)^2))/1000",
        )
        .unwrap();
        let mesh = sample(
            &g,
            root,
            &BTreeMap::new(),
            [-5., 5.],
            [-5., 5.],
            &BTreeMap::new(),
        )
        .unwrap();
        // The old mesh interpolated across this cell's diagonal. Evaluate the
        // submitted triangles at the same physical point for either topology.
        let peak = height_at(&mesh, [0.828125, 0.015625]).unwrap();
        let expected =
            0.001 + (-((2.0703125_f64 + 2.).powi(2) + 0.0390625_f64.powi(2))).exp() / 2000.;
        eprintln!(
            "peak={peak:.12}, expected={expected:.12}, max={:.12}, triangles={}, masked={}",
            mesh.heights[1],
            mesh.triangles.len() / 3,
            mesh.masked_cells
        );
        assert!((peak - expected).abs() < 1e-10);
        assert!((mesh.heights[1] - expected).abs() < 1e-10);
        assert_eq!(mesh.masked_cells, 0);
        assert!(mesh.triangles.len() / 3 < 3 * 128 * 128);
    }
}

#[cfg(test)]
mod enclosed_pole_tests;
