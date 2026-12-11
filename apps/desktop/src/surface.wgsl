struct Camera {
    vp: mat4x4<f32>,
    cutoff: f32,
    material: u32,
    wire: u32,
}
@group(0) @binding(0) var<uniform> camera: Camera;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec3<f32>,
}

@vertex fn vs(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>) -> Out {
    var out: Out;
    out.clip = camera.vp * vec4(position, 1.);
    out.world = position;
    out.color = color;
    return out;
}

// Cubic color ramp in linear light. Luminance rises from indigo through
// teal to warm sand, so height remains legible on shallow slopes.
fn elevation(t: f32) -> vec3<f32> {
    let a = vec3(0.014, 0.043, 0.145);
    let b = vec3(0.008, 0.220, 0.360);
    let c = vec3(0.140, 0.570, 0.340);
    let d = vec3(0.985, 0.805, 0.410);
    let u = 1. - t;
    return u*u*u*a + 3.*u*u*t*b + 3.*u*t*t*c + t*t*t*d;
}

@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let t = clamp(i.world.y / 2.5 + 0.5, 0., 1.);
    let bands = 10. * t;
    let footprint = fwidth(bands);
    let distance = abs(fract(bands + 0.5) - 0.5);
    let width = max(footprint, 0.00001);
    let contour = (1. - smoothstep(0.15, 1.05, distance / width))
        * smoothstep(0.00001, 0.001, footprint) * (1. - smoothstep(0.25, 0.6, footprint));
    let face = cross(dpdx(i.world), dpdy(i.world));
    let normal = face * inverseSqrt(max(dot(face, face), 1e-24));
    let up = select(-normal, normal, normal.y >= 0.);
    let diffuse = max(dot(up, normalize(vec3(-0.48, 0.78, 0.40))), 0.);
    let fill = 0.64 + 0.12 * up.y + 0.28 * diffuse;
    let sheen = 0.035 * pow(max(dot(up, normalize(vec3(-0.25, 0.92, 0.30))), 0.), 12.);
    let base = select(i.color, elevation(t), camera.material == 1u);
    var color = base * fill + sheen * vec3(0.76, 0.88, 1.);
    if camera.wire != 0u {
        color *= 1. - 0.12 * contour;
    }
    if camera.material == 0u {
        color = i.color;
    }
    if i.world.x > camera.cutoff { discard; }
    if camera.cutoff - i.world.x < 0.025 { return vec4(0.76, 0.32, 0.025, 1.); }
    return vec4(color, 1.);
}

@fragment fn line(i: Out) -> @location(0) vec4<f32> {
    if i.world.x > camera.cutoff { discard; }
    return vec4(i.color, 0.52);
}
@fragment fn ruler(i: Out) -> @location(0) vec4<f32> { return vec4(i.color, 1.); }
