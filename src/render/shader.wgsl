struct Light {
    pos_kind: vec4<f32>,
    color: vec4<f32>,
};

// باید دقیقاً با GlobalsRaw در gpu.rs یکی باشد
struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    sky_top: vec4<f32>,
    sky_bottom: vec4<f32>,
    ambient: vec4<f32>,
    wire_color: vec4<f32>,
    params: vec4<f32>,
    counts: vec4<u32>,
    lights: array<Light, 8>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var mask_tex: texture_2d<f32>;
@group(2) @binding(0) var albedo_tex: texture_2d<f32>;
@group(2) @binding(1) var albedo_smp: sampler;

// =====================================================================
//  Meshes (solid + wireframe + selection mask)
// =====================================================================

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) extra: vec4<f32>,   // x = tiling (0 = no texture)
};

struct MeshOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) local: vec3<f32>,
    @location(4) lnrm: vec3<f32>,
    @location(5) @interpolate(flat) scale: vec4<f32>,
};

fn world_normal(i: MeshIn) -> vec3<f32> {
    let a = i.m0.xyz;
    let b = i.m1.xyz;
    let c = i.m2.xyz;
    let bc = cross(b, c);
    let det = dot(a, bc);
    let sgn = select(1.0, -1.0, det < 0.0);
    return normalize((bc * i.nrm.x + cross(c, a) * i.nrm.y + cross(a, b) * i.nrm.z) * sgn);
}

@vertex
fn vs_mesh(i: MeshIn) -> MeshOut {
    let model = mat4x4<f32>(i.m0, i.m1, i.m2, i.m3);
    let w = model * vec4<f32>(i.pos, 1.0);
    var o: MeshOut;
    o.clip = g.view_proj * w;
    o.world = w.xyz;
    o.nrm = world_normal(i);
    o.color = i.color;
    o.local = i.pos;
    o.lnrm = i.nrm;
    let s = vec3<f32>(length(i.m0.xyz), length(i.m1.xyz), length(i.m2.xyz));
    o.scale = vec4<f32>(s * i.extra.x, select(0.0, 1.0, i.extra.x > 0.0));
    return o;
}

@fragment
fn fs_mesh(i: MeshOut) -> @location(0) vec4<f32> {
    let p = i.local * i.scale.xyz;
    let dpx = dpdx(p);
    let dpy = dpdy(p);

    let v = normalize(g.eye.xyz - i.world);
    var n = normalize(i.nrm);
    if (i.color.w > 0.5 && dot(n, v) < 0.0) {
        n = -n;
    }

    var albedo = vec3<f32>(1.0);
    if (i.scale.w > 0.5) {
        var w = pow(abs(normalize(i.lnrm)), vec3<f32>(4.0));
        w = w / (w.x + w.y + w.z);
        let tx = textureSampleGrad(albedo_tex, albedo_smp, p.zy, dpx.zy, dpy.zy).rgb;
        let ty = textureSampleGrad(albedo_tex, albedo_smp, p.xz, dpx.xz, dpy.xz).rgb;
        let tz = textureSampleGrad(albedo_tex, albedo_smp, p.xy, dpx.xy, dpy.xy).rgb;
        albedo = tx * w.x + ty * w.y + tz * w.z;
    }
    let base = pow(i.color.rgb, vec3<f32>(2.2)) * albedo;
    let hemi = n.y * 0.5 + 0.5;

    var diffuse = vec3<f32>(0.0);
    var spec = vec3<f32>(0.0);
    for (var k = 0u; k < g.counts.x; k = k + 1u) {
        let L = g.lights[k];
        var l = vec3<f32>(0.0, 1.0, 0.0);
        var att = 1.0;
        if (L.pos_kind.w < 0.5) {
            l = normalize(L.pos_kind.xyz);
        } else {
            let d = L.pos_kind.xyz - i.world;
            let d2 = max(dot(d, d), 0.0001);
            l = d * inverseSqrt(d2);
            att = 10.0 / (10.0 + d2);
        }
        let ndl = max(dot(n, l), 0.0);
        diffuse = diffuse + L.color.rgb * (ndl * att);
        let h = normalize(l + v);
        let s = pow(max(dot(n, h), 0.0), 40.0) * 0.2 * att;
        spec = spec + L.color.rgb * (s * step(0.0001, ndl));
    }

    let ambient = g.ambient.rgb * (0.6 + 0.4 * hemi);
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.05;
    let col = base * (ambient + diffuse) + spec + ambient * rim;
    return vec4<f32>(col, 1.0);
}

@vertex
fn vs_wire(i: MeshIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(i.m0, i.m1, i.m2, i.m3);
    var clip = g.view_proj * (model * vec4<f32>(i.pos, 1.0));
    // Reverse-Z: کمی بزرگ‌تر یعنی جلوتر
    clip.z = clip.z + clip.w * g.params.z;
    return clip;
}

@fragment
fn fs_wire() -> @location(0) vec4<f32> {
    return g.wire_color;
}

@vertex
fn vs_mask(i: MeshIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(i.m0, i.m1, i.m2, i.m3);
    return g.view_proj * (model * vec4<f32>(i.pos, 1.0));
}

@fragment
fn fs_mask() -> @location(0) f32 {
    return 1.0;
}

// =====================================================================
//  Full-screen passes: sky gradient, infinite ground grid, outline
// =====================================================================

struct FullOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) id: u32) -> FullOut {
    let x = f32((id & 1u) * 4u) - 1.0;
    let y = f32((id >> 1u) * 4u) - 1.0;
    var o: FullOut;
    o.pos = vec4<f32>(x, y, 0.0, 1.0);
    o.ndc = vec2<f32>(x, y);
    return o;
}

@fragment
fn fs_sky(i: FullOut) -> @location(0) vec4<f32> {
    let f = g.inv_view_proj * vec4<f32>(i.ndc, 0.0, 1.0);
    let n = g.inv_view_proj * vec4<f32>(i.ndc, 1.0, 1.0);
    let dir = normalize(f.xyz / f.w - n.xyz / n.w);
    let t = clamp(dir.y * 0.5 + 0.5, 0.0, 1.0);
    let c = mix(g.sky_bottom.rgb, g.sky_top.rgb, smoothstep(0.25, 0.9, t));
    return vec4<f32>(c, 1.0);
}

struct GridOut {
    @builtin(frag_depth) depth: f32,
    @location(0) color: vec4<f32>,
};

@fragment
fn fs_grid(i: FullOut) -> GridOut {
    let f = g.inv_view_proj * vec4<f32>(i.ndc, 0.0, 1.0);
    let n = g.inv_view_proj * vec4<f32>(i.ndc, 1.0, 1.0);
    let p0 = n.xyz / n.w;
    let p1 = f.xyz / f.w;
    let dy = p1.y - p0.y;
    var o: GridOut;

    if (abs(dy) < 0.00001) {
        discard;
    }
    let t = -p0.y / dy;
    if (t <= 0.0) {
        discard;
    }
    let hit = p0 + t * (p1 - p0);
    let dist = length(hit.xz - g.eye.xz);
    let fade = 1.0 - smoothstep(18.0, 95.0, dist);
    if (fade <= 0.005) {
        discard;
    }

    let c1 = hit.xz;
    let w1 = fwidth(c1);
    let g1 = abs(fract(c1 - 0.5) - 0.5) / max(w1, vec2<f32>(0.0001));
    let l1 = 1.0 - clamp(min(g1.x, g1.y), 0.0, 1.0);

    let c10 = hit.xz * 0.1;
    let w10 = fwidth(c10);
    let g10 = abs(fract(c10 - 0.5) - 0.5) / max(w10, vec2<f32>(0.0001));
    let l10 = 1.0 - clamp(min(g10.x, g10.y), 0.0, 1.0);

    let ax = 1.0 - clamp(abs(hit.z) / max(w1.y * 1.6, 0.0001), 0.0, 1.0);
    let az = 1.0 - clamp(abs(hit.x) / max(w1.x * 1.6, 0.0001), 0.0, 1.0);

    var col = vec3<f32>(0.09, 0.10, 0.12);
    var alpha = max(l1 * 0.35, l10 * 0.72);
    if (ax > 0.05) {
        col = mix(col, vec3<f32>(0.85, 0.16, 0.16), ax);
        alpha = max(alpha, ax * 0.9);
    }
    if (az > 0.05) {
        col = mix(col, vec3<f32>(0.16, 0.32, 0.90), az);
        alpha = max(alpha, az * 0.9);
    }
    if (alpha <= 0.01) {
        discard;
    }

    let clip = g.view_proj * vec4<f32>(hit, 1.0);
    o.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    o.color = vec4<f32>(col, alpha * fade);
    return o;
}

@fragment
fn fs_outline(i: FullOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(mask_tex, 0));
    let p = clamp(vec2<i32>(i.pos.xy), vec2<i32>(0), dims - vec2<i32>(1));
    let c = textureLoad(mask_tex, p, 0).r;
    if (c > 0.5) {
        discard;
    }
    var near = 0.0;
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            if (dx * dx + dy * dy > 5) {
                continue;
            }
            let q = clamp(p + vec2<i32>(dx, dy), vec2<i32>(0), dims - vec2<i32>(1));
            near = max(near, textureLoad(mask_tex, q, 0).r);
        }
    }
    if (near < 0.5) {
        discard;
    }
    return vec4<f32>(1.0, 0.50, 0.04, 1.0);
}