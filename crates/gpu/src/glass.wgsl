struct Globals {
    screen: vec2<f32>,
    text: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var picture_sampler: sampler;

struct Instance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) kind: u32,
    @location(4) pivot: vec2<f32>,
    @location(5) angle: f32,
    @location(6) tilt: vec4<f32>,
    @location(7) stand: vec4<f32>,
};

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
    @location(3) @interpolate(flat) surface: vec4<f32>,
    @location(4) q: f32,
    @location(5) @interpolate(flat) aux: vec4<f32>,
    @location(6) @interpolate(flat) extra: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, instance: Instance) -> Varyings {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let corner = corners[vertex];
    if instance.kind == 12u {
        var points = array<vec2<f32>, 3>(instance.rect.xy, instance.rect.zw, instance.pivot);
        var texels = array<vec2<f32>, 3>(instance.uv.xy, instance.uv.zw, instance.tilt.xy);
        let i = min(vertex, 2u);
        let p = points[i];
        var mesh: Varyings;
        mesh.position = vec4<f32>(p.x / globals.screen.x * 2.0 - 1.0, 1.0 - p.y / globals.screen.y * 2.0, 0.0, 1.0);
        mesh.uv = texels[i];
        mesh.color = instance.color;
        mesh.kind = instance.kind;
        mesh.surface = vec4<f32>(0.0);
        mesh.q = 1.0;
        mesh.aux = vec4<f32>(0.0);
        mesh.extra = vec4<f32>(0.5, 0.5, 0.0, 0.0);
        return mesh;
    }
    let local = instance.rect.xy + corner * instance.rect.zw - instance.pivot;
    let c = cos(instance.angle);
    let s = sin(instance.angle);
    let pixel = instance.pivot + vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    var w = 1.0;
    var at = pixel;
    if instance.stand.x > 2.5 {
        let box = instance.tilt;
        let open = clamp(instance.stand.y, 0.0, 1.025);
        let radius = 0.036;
        let edge = radius * 1.35;
        let top = radius * 1.15;
        let travel = max(open * (1.0 - 2.0 * top), 0.002);
        let d = clamp((pixel.y - box.y) / box.w, 0.0, travel);
        var yy = top + d;
        var z = 0.0;
        if d < edge {
            let a = (1.0 - d / edge) * 0.95;
            yy = top + edge - radius * sin(a) / 0.95 * 1.35;
            z = radius * (1.0 - cos(a));
        } else if d > travel - edge {
            let a = clamp((d - (travel - edge)) / edge, 0.0, 1.0) * 1.25;
            yy = top + travel - edge + radius * sin(a) * 1.35 / 1.25;
            z = radius * (1.0 - cos(a));
        }
        yy = yy - pow(1.0 - min(open, 1.0), 2.0) * 0.10 + instance.stand.z * d;
        w = 1.0 - z * 0.65;
        let centre = box.x + box.z * 0.5;
        at = vec2<f32>(centre * w + pixel.x - centre, (box.y + yy * box.w) * w);
    } else if instance.stand.x > 0.5 {
        let centre = instance.tilt.xy;
        let near = instance.tilt.z;
        let zoom = instance.tilt.w;
        let squash = instance.stand.w;
        if instance.stand.x < 1.5 {
            let d = pixel - centre;
            w = max(1.0 - near * d.y, 0.05);
            at = vec2<f32>(centre.x * w + zoom * d.x, centre.y * w + zoom * squash * d.y);
        } else {
            let foot = instance.stand.yz;
            let a = foot - centre;
            let depth = max(1.0 - near * a.y, 0.05);
            let placed = centre + vec2<f32>(zoom * a.x, zoom * squash * a.y) / depth;
            at = placed + (pixel - foot) * (zoom / depth);
        }
    }
    let q = 1.0 / w;
    var out: Varyings;
    out.position = vec4<f32>(
        (at.x / globals.screen.x * 2.0 - w) * q,
        (w - at.y / globals.screen.y * 2.0) * q,
        0.0,
        1.0,
    );
    out.uv = instance.uv.xy + corner * instance.uv.zw;
    out.color = instance.color;
    out.kind = instance.kind;
    out.surface = instance.uv;
    out.aux = instance.tilt;
    out.extra = vec4<f32>(instance.stand.yzw, max(-instance.stand.x, 0.0));
    if instance.kind == 23u || instance.kind == 24u {
        out.uv = (corner - vec2<f32>(0.5)) * instance.uv.zw;
    }
    if instance.kind == 33u {
        out.uv = (corner - vec2<f32>(0.5)) * instance.rect.zw;
    }
    if instance.kind == 25u || instance.kind == 26u || (instance.kind >= 27u && instance.kind <= 32u) || (instance.kind >= 34u && instance.kind <= 45u) {
        out.uv = corner;
    }
    if instance.kind >= 16u && instance.kind <= 22u {
        let aspect = instance.uv.z;
        out.uv = (corner - vec2<f32>(0.5)) * 2.8
            * vec2<f32>(max(aspect, 1.0), max(1.0 / aspect, 1.0));
    }
    out.uv = out.uv * q;
    out.q = q;
    return out;
}

fn object_point(p: vec3<f32>, phase: f32) -> vec3<f32> {
    let c = cos(phase);
    let s = sin(phase);
    let q = vec3<f32>(c * p.x + s * p.z, p.y, -s * p.x + c * p.z);
    let tilt = 0.36 + 0.18 * sin(phase);
    return vec3<f32>(q.x, cos(tilt) * q.y - sin(tilt) * q.z,
        sin(tilt) * q.y + cos(tilt) * q.z);
}

fn object_distance(p: vec3<f32>, shape: u32, phase: f32) -> f32 {
    let q = object_point(p, phase);
    let r = length(q.xz);
    switch shape {
        case 0u: {
            let d = abs(q) - vec3<f32>(0.62);
            return length(max(d, vec3<f32>(0.0))) + min(max(d.x, max(d.y, d.z)), 0.0) - 0.04;
        }
        case 1u: { return length(q) - 0.82; }
        case 2u: { return max(max((max(abs(q.x), abs(q.z)) + 0.48 * q.y - 0.39) / 1.11, -q.y - 0.72), q.y - 0.82); }
        case 3u: { return max(r - 0.62, abs(q.y) - 0.73); }
        case 4u: { return max(max((r + 0.45 * q.y - 0.37) / 1.10, -q.y - 0.74), q.y - 0.82); }
        case 5u: { return length(vec2<f32>(r - 0.57, q.y)) - 0.25; }
        default: { return (abs(q.x) + abs(q.y) + abs(q.z) - 1.12) / sqrt(3.0); }
    }
}

fn solid_object(in: Varyings) -> vec4<f32> {
    let shape = in.kind - 16u;
    let phase = in.surface.x;
    let origin = vec3<f32>(in.uv.x, -in.uv.y, 2.5);
    var z = 0.0;
    var nearest = 10.0;
    var hit = false;
    for (var i = 0; i < 80; i = i + 1) {
        let p = origin - vec3<f32>(0.0, 0.0, z);
        let d = object_distance(p, shape, phase);
        nearest = min(nearest, d);
        if d < 0.0025 { hit = true; break; }
        z = z + max(d * 0.85, 0.002);
        if z > 4.2 { break; }
    }
    let tint = in.color.rgb;
    if !hit {
        let halo = exp(-nearest * nearest * 180.0) * 0.42
            + exp(-nearest * nearest * 2800.0) * 0.55;
        return vec4<f32>(tint * halo * in.color.a, 0.0);
    }
    let p = origin - vec3<f32>(0.0, 0.0, z);
    let e = 0.004;
    let n = normalize(vec3<f32>(
        object_distance(p + vec3<f32>(e, 0.0, 0.0), shape, phase) - object_distance(p - vec3<f32>(e, 0.0, 0.0), shape, phase),
        object_distance(p + vec3<f32>(0.0, e, 0.0), shape, phase) - object_distance(p - vec3<f32>(0.0, e, 0.0), shape, phase),
        object_distance(p + vec3<f32>(0.0, 0.0, e), shape, phase) - object_distance(p - vec3<f32>(0.0, 0.0, e), shape, phase)));
    let light = normalize(vec3<f32>(-0.5, 0.7, 1.1));
    let diffuse = max(dot(n, light), 0.0);
    let specular = pow(max(dot(n, normalize(light + vec3<f32>(0.0, 0.0, 1.0))), 0.0), 48.0);
    let rim = pow(1.0 - abs(n.z), 2.4);
    let q = object_point(p, phase);
    let seam = pow(0.5 + 0.5 * cos(q.y * 18.0 + atan2(q.z, q.x) * 3.0), 20.0);
    let rgb = tint * (0.13 + 0.62 * diffuse + 0.6 * rim + 0.13 * seam)
        + vec3<f32>(specular * 0.75 + rim * 0.25);
    return vec4<f32>(rgb * in.color.a, in.color.a);
}

fn stroke(in: Varyings) -> vec4<f32> {
    let half_width = in.surface.x;
    let glow = in.surface.y;
    let size = in.surface.zw;
    let pad = half_width + glow * 3.0 + 1.0;
    var d: f32;
    if in.kind == 23u {
        let r = max(min(size.x, size.y) * 0.5 - pad, 0.0);
        d = abs(length(in.uv) - r);
    } else {
        let reach = max(size.x * 0.5 - pad, 0.0);
        d = length(vec2<f32>(max(abs(in.uv.x) - reach, 0.0), in.uv.y));
    }
    let core = clamp(half_width + 0.5 - d, 0.0, 1.0);
    var halo = 0.0;
    if glow > 0.0 {
        let x = max(d - half_width, 0.0) / glow;
        halo = exp(-x * x) * 0.55;
    }
    return in.color * max(core, halo);
}

fn ice_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}

fn ice_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = ice_hash(i);
    let b = ice_hash(i + vec2<f32>(1.0, 0.0));
    let c = ice_hash(i + vec2<f32>(0.0, 1.0));
    let d = ice_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn frost_slab(in: Varyings) -> vec4<f32> {
    let frost = in.surface.x;
    let depth = in.surface.y;
    if frost <= 0.0001 && depth <= 0.0001 {
        let a = clamp(in.color.a, 0.0, 1.0);
        let rgb = clamp(in.color.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(rgb * a, a);
    }
    let focus = in.surface.zw;
    let px = in.position.xy;
    let n1 = ice_noise(px * 0.022);
    let n2 = ice_noise(px * 0.075 + vec2<f32>(17.3, 9.1));
    let micro = n1 * 0.65 + n2 * 0.35;
    let ridge = abs(sin((px.x * 0.0065 - px.y * 0.0095) + n1 * 2.8));
    let vein = pow(1.0 - ridge, 9.0);
    let delta = (in.uv - focus) * vec2<f32>(1.35, 1.0);
    let lake_pool = exp(-dot(delta, delta) * 2.6);
    let v_grad = 1.0 - depth * 0.22 * (1.0 - in.uv.y);
    let vignette = 1.0 - depth * 0.14 * length(in.uv - vec2<f32>(0.5, 0.5));
    let is_matrix = in.color.g > in.color.b * 1.15;
    let is_neon = !is_matrix && in.color.b > in.color.r * 1.25 && in.color.r > in.color.g * 1.05;
    var base = in.color.rgb * clamp(v_grad * vignette, 0.72, 1.12);
    var frost_lift = vec3<f32>(0.0);
    if is_neon {
        // Authentic `frost-glass.css` `--frost-dark-bg` diagonal obsidian-indigo depth
        // + `--frost-dark-overlay` dual-pole cyan upper-left & royal-violet lower-right bloom.
        let diag = clamp((in.uv.x + in.uv.y) * 0.5, 0.0, 1.0);
        let bg_a = vec3<f32>(0.035, 0.043, 0.059); // #090b0f
        let bg_b = vec3<f32>(0.043, 0.039, 0.106); // #0b0a1b
        let bg_c = vec3<f32>(0.072, 0.068, 0.098); // smoked violet-charcoal
        let grad_bg = select(
            mix(bg_b, bg_c, (diag - 0.5) * 2.0),
            mix(bg_a, bg_b, diag * 2.0),
            diag < 0.5,
        );
        let d_ul = (in.uv - vec2<f32>(0.28, 0.20)) * vec2<f32>(1.25, 1.0);
        let d_lr = (in.uv - vec2<f32>(0.74, 0.80)) * vec2<f32>(1.15, 1.0);
        let pool_ul = exp(-dot(d_ul, d_ul) * 3.2);
        let pool_lr = exp(-dot(d_lr, d_lr) * 2.6);
        base = mix(base, grad_bg, 0.88);
        frost_lift = vec3<f32>(0.05, 0.52, 0.66) * (pool_ul * 0.085 + lake_pool * (0.032 + 0.040 * frost))
            + vec3<f32>(0.36, 0.16, 0.86) * (pool_lr * 0.115 + frost * vein * 0.048)
            + vec3<f32>(0.22, 0.44, 0.78) * (frost * micro * 0.022);
    } else if is_matrix {
        // Sleek modern phosphor-emerald obsidian slab with delicate crystalline matrix sheen.
        let jade_ice = vec3<f32>(0.08, 0.64, 0.34);
        let grid_x = abs(fract(px.x / 36.0) - 0.5) * 36.0;
        let grid_y = abs(fract(px.y / 36.0) - 0.5) * 36.0;
        let fine_grid = smoothstep(0.95, 0.15, min(grid_x, grid_y)) * 0.012 * frost;
        frost_lift = jade_ice * (
            lake_pool * (0.030 + 0.050 * frost)
            + frost * (micro * 0.026 + vein * 0.042)
            + fine_grid
        );
    } else {
        let cool_ice = vec3<f32>(0.24, 0.48, 0.64);
        frost_lift = cool_ice * (
            lake_pool * (0.024 + 0.045 * frost)
            + frost * (micro * 0.028 + vein * 0.042)
        );
    }
    let a = clamp(in.color.a + frost * (micro * 0.03 + vein * 0.025), 0.0, 1.0);
    let rgb = clamp(base + frost_lift, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(rgb * a, a);
}

fn glass_bar(in: Varyings) -> vec4<f32> {
    let spec = in.surface.x;
    let sheen_x = in.surface.y;
    let bx = max(in.surface.z, 0.0005);
    let by = max(in.surface.w, 0.002);
    let uv = in.uv;
    let grain = (ice_hash(floor(in.position.xy * 0.5)) - 0.5) * 0.012;
    let sheen = exp(-pow((uv.x - sheen_x) * 2.4, 2.0));
    let wide_sheen = exp(-pow((uv.x - sheen_x) * 1.05, 2.0));
    // Machined optical glass body: subtle top facet, deep dark-ice (or smoked jet-black) core, clean lower chamfer.
    let is_matrix = in.color.g > in.color.b * 1.15;
    let is_neon = !is_matrix && in.color.b > in.color.r * 1.25 && in.color.r > in.color.g * 1.05;
    let base_luma = max(in.color.r, max(in.color.g, in.color.b));
    let ice_tint = smoothstep(0.025, 0.065, base_luma);
    let facet_tint = select(
        select(
            mix(vec3<f32>(0.045, 0.052, 0.064), vec3<f32>(0.10, 0.19, 0.28), ice_tint),
            vec3<f32>(0.16, 0.13, 0.34),
            is_neon,
        ),
        vec3<f32>(0.05, 0.22, 0.12),
        is_matrix,
    );
    let top_facet = (1.0 - smoothstep(0.0, 0.38, uv.y)) * 0.028;
    let lower_groove = exp(-pow((uv.y - 0.84) / 0.10, 2.0)) * 0.018;
    let body_rgb = in.color.rgb + facet_tint * (top_facet + wide_sheen * 0.024 * spec)
        - vec3<f32>(0.02, 0.03, 0.04) * lower_groove * mix(0.4, 1.0, ice_tint)
        + vec3<f32>(grain * mix(0.35, 1.0, ice_tint));

    // Edge chamfer highlights — even machined hairline at rest, dynamic sheen only when spec rises.
    let top_edge = 1.0 - smoothstep(0.0, by, uv.y);
    let bot_edge = 1.0 - smoothstep(0.0, by, 1.0 - uv.y);
    let bot_bloom = exp(-pow((1.0 - uv.y) / (by * 3.2), 2.0));
    let side_edge = max(1.0 - smoothstep(0.0, bx, uv.x), 1.0 - smoothstep(0.0, bx, 1.0 - uv.x));

    // Signature `frost-glass.css` 3-stop purple -> blue -> indigo divider gradient on Neon,
    // crisp phosphor emerald on Matrix, and approved glacial cyan on Frost/Dark.
    var cyan_spec = vec3<f32>(0.42, 0.86, 1.0);
    var ice_silver = vec3<f32>(0.62, 0.78, 0.90);
    if is_neon {
        let p_col = vec3<f32>(0.53, 0.31, 0.93); // #8750ec
        let b_col = vec3<f32>(0.23, 0.51, 0.96); // #3b82f6
        let i_col = vec3<f32>(0.39, 0.40, 0.95); // #6366f1
        cyan_spec = select(
            mix(b_col, i_col, (uv.x - 0.5) * 2.0),
            mix(p_col, b_col, uv.x * 2.0),
            uv.x < 0.5,
        );
        ice_silver = vec3<f32>(0.28, 0.76, 0.96);
    } else if is_matrix {
        cyan_spec = vec3<f32>(0.14, 0.92, 0.48);
        ice_silver = vec3<f32>(0.52, 0.94, 0.70);
    }

    let dyn_sheen = sheen * smoothstep(0.20, 0.75, spec);
    let top_glint = top_edge * (0.14 + 0.22 * dyn_sheen) * spec;
    let neon_div = select(0.0, 0.34, is_neon);
    let bot_glint = bot_edge * ((0.28 + 0.56 * dyn_sheen) * spec + neon_div);
    let bot_halo = bot_bloom * ((0.015 + 0.08 * dyn_sheen) * spec + neon_div * 0.22);
    let side_glint = side_edge * 0.16 * spec;

    let a = clamp(in.color.a + max(top_edge, bot_edge) * 0.10, 0.0, 1.0);
    let rgb = clamp(body_rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let glint = ice_silver * (top_glint + side_glint) + cyan_spec * (bot_glint + bot_halo);
    return vec4<f32>(rgb * a + glint, a);
}

// =============================================================================
// Analytic 6-State Vertical Fantasia Optical Soundtrack Shader (kind 27..=32)
// Per-pixel exact curve distance -> zero jaggies, zero polygon vertex hotspots,
// silky Gaussian taper from luminous optical silk to a sub-pixel glass hairline.
// =============================================================================

fn fantasia_bell(u: f32) -> f32 {
    let h = clamp(1.0 - u, 0.0, 1.0);
    // Asymmetric rising-flame envelope: emerges smoothly right out of the initial
    // weld point (`h = 0`), billows fluidly through lower-to-upper body, then tapers
    // into a needle-fine hairline at the top tip (`u <= 0.08`).
    let birth = smoothstep(0.015, 0.24, h);
    let tip = smoothstep(0.06, 0.28, u);
    let c = (h - 0.44) * 1.65;
    let body = exp(-c * c * 1.95);
    return birth * tip * body;
}

// Buoyant rising coordinate (`h = 0` at initial Core weld -> `1` at top tip):
// tighter nascent curvature near the base that stretches gracefully as fire rises.
fn fantasia_buoyancy_h(u: f32) -> f32 {
    return pow(clamp(1.0 - u, 0.0, 1.0), 0.86);
}

// Traveling buoyant swell riding continuously upward from the initial point (`h: 0 -> 1`).
fn fantasia_rise_swell(u: f32, t: f32, speed: f32, strand: f32) -> f32 {
    let h = clamp(1.0 - u, 0.0, 1.0);
    let p1 = sin(h * 7.2 - t * speed + strand * 1.17);
    let p2 = sin(h * 11.6 - t * (speed * 1.37) - strand * 0.83);
    return 0.72 + 0.20 * p1 + 0.11 * p2;
}

fn fantasia_seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let denom = max(dot(ab, ab), 1e-6);
    let h = clamp(dot(p - a, ab) / denom, 0.0, 1.0);
    return length(p - a - ab * h);
}

fn fantasia_filament(d_px: f32, core_r: f32, halo_r: f32) -> vec2<f32> {
    let core = smoothstep(core_r + 0.62, max(core_r - 0.14, 0.0), d_px);
    let inner_g = exp(-(d_px * d_px) / max(halo_r * halo_r * 0.36, 0.40));
    let outer_g = exp(-d_px / max(halo_r * 2.1, 1.2)) * 0.24;
    return vec2<f32>(core, inner_g * 0.54 + outer_g);
}

fn fantasia_star(p: vec2<f32>, center: vec2<f32>, arm: f32) -> f32 {
    let d = p - center;
    let r = length(d);
    let core = exp(-(r * r) / max(arm * arm * 0.032, 0.26));
    let sx = exp(-abs(d.x) / max(arm * 0.42, 0.5)) * exp(-(d.y * d.y) / 0.52);
    let sy = exp(-abs(d.y) / max(arm * 0.42, 0.5)) * exp(-(d.x * d.x) / 0.52);
    let halo = exp(-(r * r) / max(arm * arm * 0.35, 2.0)) * 0.26;
    return core * 1.25 + (sx + sy) * 0.78 + halo;
}

// Translucent optical-silk Fresnel veil strictly bounded between two folded ribbon edges `a` and `b`.
// Emits zero fog outside the ribbon walls and stays clean across strand crossings.
fn fantasia_veil(x: f32, a: f32, b: f32) -> f32 {
    let lo = min(a, b);
    let hi = max(a, b);
    let span = hi - lo;
    if span < 0.8 {
        return 0.0;
    }
    let mid = (lo + hi) * 0.5;
    let rel = abs(x - mid) / (span * 0.5);
    let inside = smoothstep(1.06, 0.82, rel);
    let fresnel = 0.38 + 0.62 * rel * rel;
    return inside * fresnel * smoothstep(0.8, 5.0, span);
}

fn fantasia_think_f(u: f32, t: f32, strand: f32, amp: f32) -> f32 {
    let pi = 3.14159265;
    let hb = fantasia_buoyancy_h(u);
    let env = fantasia_bell(u);
    // Fluid curl advection bends the rising coordinate space so crests lean, stretch,
    // and roll continuously upward out of the initial weld point like hypnotic liquid fire.
    let curl = 0.088 * sin(hb * pi * 2.1 - t * 1.45 + strand * 1.42)
        + 0.044 * cos(hb * pi * 3.4 - t * 2.28 - strand * 0.95);
    let hw = hb + curl;
    let speed = 2.05 + strand * 0.28;
    let f1 = 2.40 + strand * 0.42;
    let f2 = f1 * 1.618;
    let f3 = f1 * 2.54;
    let w = sin(hw * pi * f1 - t * speed + strand * 1.31) * 0.62
        + sin(hw * pi * f2 - t * (speed * 1.42) + strand * 2.47) * 0.26
        + sin(hw * pi * f3 - t * (speed * 1.93) - strand * 1.13) * 0.12;
    let breath = fantasia_rise_swell(u, t, 1.65, strand);
    let plume_lift = 0.84 + 0.26 * smoothstep(0.08, 0.72, hb);
    let scale = 1.0 / (1.0 + strand * 0.24);
    return amp * env * breath * plume_lift * scale * w;
}

fn fantasia_read_f(u: f32, t: f32, strand: f32, amp: f32) -> f32 {
    let pi = 3.14159265;
    let hb = fantasia_buoyancy_h(u);
    let env = fantasia_bell(u);
    // Rising liquid-silk helical braid: gentle upward corkscrew emerging smoothly from
    // the initial point instead of frozen static standing nodes.
    let curl = 0.068 * sin(hb * pi * 2.3 - t * 1.60 + strand * 1.15);
    let hw = hb + curl;
    let helix = sin(hw * pi * 2.85 - t * 2.15 + strand * 1.5707963);
    let harmonic = sin(hw * pi * 4.60 - t * 3.10 - strand * 0.85) * 0.22;
    let breath = fantasia_rise_swell(u, t, 1.85, strand);
    let plume_lift = 0.82 + 0.28 * smoothstep(0.08, 0.70, hb);
    return amp * env * breath * plume_lift * (helix * 0.78 + harmonic);
}

fn fantasia_build_f(u: f32, t: f32, strand: f32, amp: f32) -> f32 {
    let pi = 3.14159265;
    let hb = fantasia_buoyancy_h(u);
    let env = fantasia_bell(u);
    // Energetic convective flame tongues licking continuously upward from Core (`h = 0 -> 1`).
    let curl = 0.110 * sin(hb * pi * 2.5 - t * 2.25 + strand * 1.52)
        + 0.052 * cos(hb * pi * 4.1 - t * 3.35 - strand * 1.08);
    let hw = hb + curl;
    let speed = 2.85 + strand * 0.36;
    let f1 = 3.25 + strand * 0.62;
    let f2 = f1 * 1.618;
    let f3 = f1 * 2.38;
    let w = sin(hw * pi * f1 - t * speed + strand * 1.55) * 0.58
        + sin(hw * pi * f2 - t * (speed * 1.38) + strand * 2.20) * 0.28
        + sin(hw * pi * f3 - t * (speed * 1.85) - strand * 0.90) * 0.14;
    let breath = fantasia_rise_swell(u, t, 2.30, strand);
    let plume_lift = 0.84 + 0.28 * smoothstep(0.06, 0.68, hb);
    let scale = 1.0 / (1.0 + strand * 0.22);
    return amp * env * breath * plume_lift * scale * w;
}

fn fantasia_tension_f(u: f32, t: f32, strand: f32, amp: f32) -> f32 {
    let pi = 3.14159265;
    let hb = fantasia_buoyancy_h(u);
    let h = clamp(1.0 - u, 0.0, 1.0);
    let c = (h - 0.46) * 1.85;
    let env = smoothstep(0.02, 0.22, h) * smoothstep(0.08, 0.28, u) * exp(-c * c * 2.45);
    let curl = 0.075 * sin(hb * pi * 3.8 - t * 3.6 + strand * 1.35);
    let hw = hb + curl;
    let pulse = 0.68 + 0.32 * sin(hb * pi * 5.2 - t * 4.2 + strand * 1.2);
    let w = sin(hw * pi * (7.2 + strand * 1.6) - t * (4.9 + strand * 0.65) + strand * 1.65) * 0.74
        + sin(hw * pi * 4.2 - t * 3.1 - strand * 0.9) * 0.26;
    let scale = 1.0 / (1.0 + strand * 0.24);
    return amp * 0.86 * env * pulse * scale * w;
}

fn fantasia_tension_dist(p: vec2<f32>, lh: f32, t: f32, strand: f32, amp: f32) -> f32 {
    let step_y = 1.35;
    let y0 = clamp(p.y - 3.0 * step_y, 0.0, lh);
    var prev = vec2<f32>(fantasia_tension_f(y0 / lh, t, strand, amp), y0);
    var min_d = 1e6;
    for (var k = -2; k <= 3; k = k + 1) {
        let yk = clamp(p.y + f32(k) * step_y, 0.0, lh);
        let cur = vec2<f32>(fantasia_tension_f(yk / lh, t, strand, amp), yk);
        min_d = min(min_d, fantasia_seg_dist(p, prev, cur));
        prev = cur;
    }
    return min_d;
}

fn fantasia_line(in: Varyings) -> vec4<f32> {
    let state = in.kind - 27u;
    let lw = max(in.surface.x, 8.0);
    let lh = max(in.surface.y, 24.0);
    let t = in.surface.z;
    let energy = clamp(in.surface.w, 0.0, 1.0);
    let u = in.uv.y;
    let x = (in.uv.x - 0.5) * lw;
    let y = u * lh;
    let p = vec2<f32>(x, y);
    let pi = 3.14159265;

    // Silky horizontal margin guard + delicate top-tip needle feather into glass.
    // `in.color.r` encodes bottom weld: 1.0 = seamlessly welded to Core conduit,
    // 0.0 = free-floating tapered bottom tip (single-column AgentBay focus).
    // `in.color.g` encodes base hairline weight (1.0 single layer; split across
    // outgoing + incoming layers during smooth optical crossfades so base_w sums to 1.0).
    let edge_x = smoothstep(0.0, 0.08, min(in.uv.x, 1.0 - in.uv.x));
    let top_feather = smoothstep(0.0, 0.115, u);
    let bottom_weld = clamp(in.color.r, 0.0, 1.0);
    let has_sync = in.color.r >= 1.5;
    let entry_phase = select(fract(-t * 0.13), in.color.r - 2.0, has_sync);
    let base_w = clamp(in.color.g, 0.0, 1.0);
    let bot_feather = mix(smoothstep(1.0, 0.885, u), 1.0, bottom_weld);
    let weld_match = mix(1.0, mix(1.0, 0.72, smoothstep(0.76, 1.0, u)), bottom_weld);
    let bell = fantasia_bell(u);
    let du = 0.5 / lh;

    // Continuous phase-locked upward ambient current rising directly out of Core's S-conduit
    // (`u = 1.0`) at the EXACT same 190px wavelength as `glass_trace` — feeds the Fantasia flame
    // smoothly with zero discrete pulses and zero seam at the bottom corner weld!
    let pi2 = 6.2831853;
    let h_rise = clamp(1.0 - u, 0.0, 1.0);
    let f_cyc = entry_phase + (h_rise * lh) / 190.0;
    let fw1 = 0.5 + 0.5 * sin(f_cyc * pi2);
    let fw2 = 0.5 + 0.5 * sin(f_cyc * pi2 * 2.0 - 0.85);
    let raw_swell = 0.24 + 0.56 * pow(fw1, 1.35) + 0.20 * pow(fw2, 1.65);
    let active_flame = energy > 0.01 && state != 0u;
    let feed_flow = select(0.0, raw_swell * energy, active_flame);
    // Upward luminous thermal wave riding continuously from the initial weld point (`h = 0 -> 1`).
    let thermal_wave = 0.5 + 0.5 * sin(fantasia_buoyancy_h(u) * pi * 2.9 - t * 2.45);
    let rise_luma = select(1.0, 0.80 + 0.34 * pow(thermal_wave, 1.5), active_flame);
    let pulse_boost = select(1.0, (0.82 + raw_swell * 0.36) * mix(1.0, rise_luma, 0.45), active_flame);
    // Gentle sub-linear amplitude curve softly breathed by the incoming Core current while
    // strictly evaluating to 0.0 when energy == 0.0 (preserving bit-exact Rest parity).
    let amp = min(lw * 0.28, 24.0) * pow(energy, 0.65) * select(1.0, 0.86 + 0.22 * raw_swell, active_flame);

    // Theme-aware optical silk ribbon palette (`in.color.b` >= 0.75 Frost/Dark glacial teal,
    // 0.35..0.75 Neon electric cyan/violet refraction, < 0.35 Matrix phosphor emerald).
    var hairline_rgb = vec3<f32>(0.42, 0.74, 0.86);
    var teal_halo = vec3<f32>(0.14, 0.72, 0.84);
    var teal_mid = vec3<f32>(0.22, 0.80, 0.90);
    var teal_core = vec3<f32>(0.72, 0.93, 0.98);
    if in.color.b < 0.35 {
        hairline_rgb = vec3<f32>(0.22, 0.72, 0.42);
        teal_halo = vec3<f32>(0.08, 0.68, 0.34);
        teal_mid = vec3<f32>(0.16, 0.90, 0.48);
        teal_core = vec3<f32>(0.74, 1.00, 0.86);
    } else if in.color.b < 0.75 {
        hairline_rgb = vec3<f32>(0.44, 0.66, 0.98);
        teal_halo = vec3<f32>(0.46, 0.28, 0.96);
        teal_mid = vec3<f32>(0.20, 0.78, 1.00);
        teal_core = vec3<f32>(0.78, 0.96, 1.00);
    }
    var rgb = vec3<f32>(0.0);
    var root_x = 0.0;

    if state == 0u {
        // 01 · REST / IDLE — calm razor-thin etched silver-teal glass hairline (zero idle fog).
        let f = fantasia_filament(abs(x), 0.30, 1.05);
        rgb = hairline_rgb * (f.x * 0.34 + f.y * 0.05) * base_w;
    } else if state == 1u {
        // 02 · THINKING — hypnotic rising glacial-teal liquid-silk flame + 3 trailing overtones.
        let ice_shimmer = vec3<f32>(0.46, 0.86, 0.95);
        rgb = rgb + teal_halo * (bell * exp(-(x * x) / 360.0) * 0.036 * energy);

        for (var s = 1; s <= 3; s = s + 1) {
            let sf = f32(s);
            let f0 = fantasia_think_f(u, t, sf, amp);
            let fm = fantasia_think_f(max(u - du, 0.0), t, sf, amp);
            let fp = fantasia_think_f(min(u + du, 1.0), t, sf, amp);
            let slope = (fp - fm) / (2.0 * du * lh);
            let d = abs(x - f0) / sqrt(1.0 + slope * slope);
            let fil = fantasia_filament(d, 0.18, 1.05);
            let w_vis = smoothstep(0.012, 0.20, bell);
            let strand_glow = 0.80 + 0.30 * pow(0.5 + 0.5 * sin(h_rise * pi * 3.1 - t * (2.2 + sf * 0.35) + sf), 1.5);
            let tone = select(teal_halo, ice_shimmer, s == 1);
            let strength = (0.27 - sf * 0.042) * w_vis * strand_glow * energy;
            rgb = rgb + tone * (fil.x * 0.64 + fil.y * 0.24) * strength;
        }

        // Primary rising glacial-teal silk flame — matches Rest identically at energy = 0.0.
        let f0 = fantasia_think_f(u, t, 0.0, amp);
        root_x = f0;
        let f1 = fantasia_think_f(u, t, 1.0, amp);
        let fm = fantasia_think_f(max(u - du, 0.0), t, 0.0, amp);
        let fp = fantasia_think_f(min(u + du, 1.0), t, 0.0, amp);
        let slope = (fp - fm) / (2.0 * du * lh);
        let d = abs(x - f0) / sqrt(1.0 + slope * slope);
        let core_r = 0.30 + (0.01 + 0.09 * bell) * energy;
        let halo_r = 1.05 + (0.28 + 1.48 * bell) * energy;
        let fil = fantasia_filament(d, core_r, halo_r);
        let core_col = mix(hairline_rgb, teal_core, (0.14 + 0.86 * bell) * energy);
        let halo_col = mix(hairline_rgb, teal_mid, (0.16 + 0.84 * bell) * energy);
        rgb = rgb
            + teal_halo * fantasia_veil(x, f0, f1) * (0.068 * bell * energy)
            + core_col * fil.x * (0.34 * base_w + (0.03 + 0.35 * bell) * energy)
            + halo_col * fil.y * (0.05 * base_w + (0.04 + 0.27 * bell) * energy);

        // 3 delicate embers born near the initial point and rising right along the silk wisps.
        for (var e = 0; e < 3; e = e + 1) {
            let ef = f32(e);
            let prog = fract(t * (0.17 + ef * 0.025) + ef * 0.3333);
            let ey = 0.90 - 0.74 * prog;
            let fade = smoothstep(0.0, 0.16, prog) * smoothstep(1.0, 0.72, prog);
            let ex = fantasia_think_f(ey, t, ef, amp * 0.94);
            let g = fantasia_star(p, vec2<f32>(ex, lh * ey), 2.7 - ef * 0.25) * fade;
            rgb = rgb + vec3<f32>(0.74, 0.93, 0.99) * g * 0.24 * energy;
        }
    } else if state == 2u {
        // 03 · READING / INSPECTING — fluid rising braided silk helix + 1 sapphire-ice band.
        // Continuous upward corkscrew emerging smoothly out of the initial point (zero frozen nodes!).
        let sapphire = vec3<f32>(0.30, 0.66, 0.94);
        rgb = rgb + teal_halo * (bell * exp(-(x * x) / 340.0) * 0.034 * energy);

        // Flowing primary center spine gently curving with the rising braid — matches Rest at energy = 0.0.
        let spine0 = fantasia_read_f(u, t, 0.0, amp * 0.36);
        root_x = spine0;
        let sp_m = fantasia_read_f(max(u - du, 0.0), t, 0.0, amp * 0.36);
        let sp_p = fantasia_read_f(min(u + du, 1.0), t, 0.0, amp * 0.36);
        let sp_slope = (sp_p - sp_m) / (2.0 * du * lh);
        let sp_d = abs(x - spine0) / sqrt(1.0 + sp_slope * sp_slope);
        let base_f = fantasia_filament(sp_d, 0.30 + (0.01 + 0.06 * bell) * energy, 1.05 + (0.25 + 1.00 * bell) * energy);
        rgb = rgb
            + mix(hairline_rgb, teal_core, 0.58 * bell * energy) * base_f.x * (0.34 * base_w + (0.03 + 0.18 * bell) * energy)
            + mix(hairline_rgb, teal_halo, 0.58 * bell * energy) * base_f.y * (0.05 * base_w + (0.03 + 0.16 * bell) * energy);

        // Translucent glacial-sapphire silk veil inside the rising braided double-helix.
        let h_a = fantasia_read_f(u, t, 0.0, amp * 0.92);
        let h_b = fantasia_read_f(u, t, 2.0, amp * 0.92);
        rgb = rgb
            + mix(teal_halo, sapphire, 0.38)
            * fantasia_veil(x, h_a, h_b)
            * (0.064 * bell * energy);

        // 4 fluid rising harmonic silk strands (3 glacial-teal + 1 complementary sapphire-ice band).
        let braid_vis = smoothstep(0.015, 0.22, bell);
        for (var i = 0; i < 4; i = i + 1) {
            let sf = f32(i);
            let strand_amp = amp * (0.74 + 0.09 * sf);
            let f0 = fantasia_read_f(u, t, sf, strand_amp);
            let fm = fantasia_read_f(max(u - du, 0.0), t, sf, strand_amp);
            let fp = fantasia_read_f(min(u + du, 1.0), t, sf, strand_amp);
            let slope = (fp - fm) / (2.0 * du * lh);
            let d = abs(x - f0) / sqrt(1.0 + slope * slope);
            let fil = fantasia_filament(d, 0.19, 1.20);
            let is_accent = i == 3;
            let col = select(mix(teal_mid, teal_core, 0.25 * (sf / 3.0)), sapphire, is_accent);
            let weight = select(0.42 + 0.06 * sf, 0.64, is_accent) * braid_vis;
            rgb = rgb + col * (fil.x * 0.58 + fil.y * 0.22) * weight * energy;
        }

        // Gliding pinpoint ice glints drifting upward along the rising helical crossover nodes.
        for (var n = 0; n < 2; n = n + 1) {
            let nf = f32(n);
            let prog = fract(t * 0.19 + nf * 0.5);
            let nu = 0.88 - 0.72 * prog;
            let fade = smoothstep(0.0, 0.18, prog) * smoothstep(1.0, 0.72, prog);
            let nx = fantasia_read_f(nu, t, 0.0, amp * 0.36);
            let g = fantasia_star(p, vec2<f32>(nx, lh * nu), 3.0) * fade;
            rgb = rgb + vec3<f32>(0.74, 0.92, 0.98) * g * 0.28 * energy;
        }
    } else if state == 3u {
        // 04 · BUILDING / ACTING — fluid rising convective cool-teal + champagne-amber flame tongues.
        let amber_band = vec3<f32>(0.90, 0.66, 0.28);
        let amber_core = vec3<f32>(0.96, 0.84, 0.56);

        // Minimal atmospheric base — let the fine filaments speak cleanly on dark glass.
        rgb = rgb + mix(teal_halo, amber_band, 0.18) * (bell * exp(-(x * x) / 360.0) * 0.036 * energy);

        // 2 cool-teal gossamer kinetic overtones.
        for (var s = 1; s <= 2; s = s + 1) {
            let sf = f32(s);
            let f0 = fantasia_build_f(u, t, sf + 1.0, amp * 0.96);
            let fm = fantasia_build_f(max(u - du, 0.0), t, sf + 1.0, amp * 0.96);
            let fp = fantasia_build_f(min(u + du, 1.0), t, sf + 1.0, amp * 0.96);
            let slope = (fp - fm) / (2.0 * du * lh);
            let d = abs(x - f0) / sqrt(1.0 + slope * slope);
            let fil = fantasia_filament(d, 0.18, 1.05);
            let w_vis = smoothstep(0.012, 0.20, bell);
            rgb = rgb + teal_mid * (fil.x * 0.54 + fil.y * 0.20) * (0.26 - sf * 0.055) * w_vis * energy;
        }

        // Complementary champagne-amber convective flame band weaving cleanly through cool-teal silk.
        let g0 = fantasia_build_f(u, t, 1.0, amp * 1.04);
        let gm = fantasia_build_f(max(u - du, 0.0), t, 1.0, amp * 1.04);
        let gp = fantasia_build_f(min(u + du, 1.0), t, 1.0, amp * 1.04);
        let gslope = (gp - gm) / (2.0 * du * lh);
        let gd = abs(x - g0) / sqrt(1.0 + gslope * gslope);
        let gfil = fantasia_filament(gd, 0.23 + 0.08 * bell * energy, 1.15 + 1.38 * bell * energy);
        let g_vis = smoothstep(0.03, 0.28, bell) * energy;
        rgb = rgb + amber_core * gfil.x * 0.50 * g_vis + amber_band * gfil.y * 0.34 * g_vis;

        // Primary flowing cool-teal flame ribbon — matches Rest identically at energy = 0.0.
        let f0 = fantasia_build_f(u, t, 0.0, amp);
        root_x = f0;
        let fm = fantasia_build_f(max(u - du, 0.0), t, 0.0, amp);
        let fp = fantasia_build_f(min(u + du, 1.0), t, 0.0, amp);
        let slope = (fp - fm) / (2.0 * du * lh);
        let d = abs(x - f0) / sqrt(1.0 + slope * slope);
        let core_r = 0.30 + (0.01 + 0.09 * bell) * energy;
        let halo_r = 1.05 + (0.28 + 1.42 * bell) * energy;
        let fil = fantasia_filament(d, core_r, halo_r);
        let core_col = mix(hairline_rgb, teal_core, (0.14 + 0.86 * bell) * energy);
        let halo_col = mix(hairline_rgb, teal_mid, (0.16 + 0.84 * bell) * energy);
        rgb = rgb
            + mix(teal_halo, amber_band, 0.26) * fantasia_veil(x, f0, g0) * (0.068 * bell * energy)
            + core_col * fil.x * (0.34 * base_w + (0.03 + 0.34 * bell) * energy)
            + halo_col * fil.y * (0.05 * base_w + (0.04 + 0.26 * bell) * energy);

        // 3 rising champagne ember glints born near Core and riding the actual flame tongues upward.
        for (var e = 0; e < 3; e = e + 1) {
            let ef = f32(e);
            let prog = fract(t * (0.23 + ef * 0.03) + ef * 0.3333);
            let ey = 0.90 - 0.76 * prog;
            let fade = smoothstep(0.0, 0.16, prog) * smoothstep(1.0, 0.70, prog);
            let ex = fantasia_build_f(ey, t, select(0.0, 1.0, e != 1), amp * 0.96);
            let sp = fantasia_star(p, vec2<f32>(ex, lh * ey), 2.6 - ef * 0.20) * fade;
            rgb = rgb + amber_core * sp * 0.25 * energy;
        }
    } else if state == 4u {
        // 05 · VERIFIED / RESOLVED — serene buoyant rising cool-teal silk woven with
        // 1 alchemical seafoam-mint mirror-helix band + luminous silk veil (ZERO circular discs!).
        let mint_band = vec3<f32>(0.16, 0.88, 0.62);
        let mint_core = vec3<f32>(0.72, 0.96, 0.86);

        rgb = rgb + mix(teal_halo, mint_band, 0.35) * (bell * exp(-(x * x) / 380.0) * 0.036 * energy);

        // 2 gossamer cool-teal harmonic overtones framing the resolved wave.
        for (var s = 1; s <= 2; s = s + 1) {
            let sf = f32(s);
            let f0 = fantasia_think_f(u, t * 0.82, sf + 1.0, amp * 0.86);
            let fm = fantasia_think_f(max(u - du, 0.0), t * 0.82, sf + 1.0, amp * 0.86);
            let fp = fantasia_think_f(min(u + du, 1.0), t * 0.82, sf + 1.0, amp * 0.86);
            let slope = (fp - fm) / (2.0 * du * lh);
            let d = abs(x - f0) / sqrt(1.0 + slope * slope);
            let fil = fantasia_filament(d, 0.18, 1.05);
            let w_vis = smoothstep(0.012, 0.20, bell);
            rgb = rgb + teal_mid * (fil.x * 0.52 + fil.y * 0.20) * (0.25 - sf * 0.05) * w_vis * energy;
        }

        // Complementary seafoam-mint twin helix ribbon band gliding upward in serene mirror counterpoint.
        let m0 = -fantasia_think_f(u, t * 0.82, 0.35, amp * 0.94);
        let mm = -fantasia_think_f(max(u - du, 0.0), t * 0.82, 0.35, amp * 0.94);
        let mp = -fantasia_think_f(min(u + du, 1.0), t * 0.82, 0.35, amp * 0.94);
        let mslope = (mp - mm) / (2.0 * du * lh);
        let md = abs(x - m0) / sqrt(1.0 + mslope * mslope);
        let mfil = fantasia_filament(md, 0.23 + 0.08 * bell * energy, 1.15 + 1.40 * bell * energy);
        let m_vis = smoothstep(0.03, 0.26, bell) * energy;
        rgb = rgb + mint_core * mfil.x * 0.48 * m_vis + mint_band * mfil.y * 0.34 * m_vis;

        // Primary serene cool-teal silk ribbon — matches Rest identically at energy = 0.0.
        let f0 = fantasia_think_f(u, t * 0.82, 0.0, amp * 0.94);
        root_x = f0;
        let fm = fantasia_think_f(max(u - du, 0.0), t * 0.82, 0.0, amp * 0.94);
        let fp = fantasia_think_f(min(u + du, 1.0), t * 0.82, 0.0, amp * 0.94);
        let slope = (fp - fm) / (2.0 * du * lh);
        let d = abs(x - f0) / sqrt(1.0 + slope * slope);
        let core_r = 0.30 + (0.01 + 0.09 * bell) * energy;
        let halo_r = 1.05 + (0.28 + 1.45 * bell) * energy;
        let fil = fantasia_filament(d, core_r, halo_r);
        let core_col = mix(hairline_rgb, teal_core, (0.14 + 0.86 * bell) * energy);
        let halo_col = mix(hairline_rgb, teal_mid, (0.16 + 0.84 * bell) * energy);
        rgb = rgb
            + mix(teal_halo, mint_band, 0.45) * fantasia_veil(x, f0, m0) * (0.068 * bell * energy)
            + core_col * fil.x * (0.34 * base_w + (0.03 + 0.34 * bell) * energy)
            + halo_col * fil.y * (0.05 * base_w + (0.04 + 0.26 * bell) * energy);

        // Twin quiet mint-ice pinpoint embers drifting upward along the serene twin-helix curves.
        for (var e = 0; e < 2; e = e + 1) {
            let ef = f32(e);
            let prog = fract(t * 0.14 + ef * 0.5);
            let ey = 0.88 - 0.72 * prog;
            let fade = smoothstep(0.0, 0.18, prog) * smoothstep(1.0, 0.74, prog);
            let ex = select(
                fantasia_think_f(ey, t * 0.82, 0.0, amp * 0.94),
                -fantasia_think_f(ey, t * 0.82, 0.35, amp * 0.94),
                e == 1,
            );
            let mg = fantasia_star(p, vec2<f32>(ex, lh * ey), 2.8 - ef * 0.25) * fade;
            rgb = rgb + mint_core * mg * 0.26 * energy;
        }
    } else {
        // 06 · TENSION / ATTENTION — taut fast-rising cool-teal + coral-rose plasma waves.
        let coral_band = vec3<f32>(0.88, 0.34, 0.40);
        let coral_core = vec3<f32>(0.96, 0.74, 0.76);

        let c_mid = (h_rise - 0.46) * 1.85;
        let tight_bell = smoothstep(0.02, 0.22, h_rise) * smoothstep(0.08, 0.28, u) * exp(-c_mid * c_mid * 2.45);
        rgb = rgb + mix(teal_halo, coral_band, 0.26) * (tight_bell * exp(-(x * x) / 300.0) * 0.038 * energy);

        // Subtle cool-teal outer tension overtone.
        let td = fantasia_tension_dist(p, lh, t, 2.0, amp * 0.90);
        let tfil = fantasia_filament(td, 0.17, 1.00);
        rgb = rgb + teal_mid * (tfil.x * 0.36 + tfil.y * 0.16) * smoothstep(0.02, 0.24, tight_bell) * energy;

        // Complementary coral-rose tension ribbon band emerging smoothly within the cool-teal silk.
        let f_teal = fantasia_tension_f(u, t, 0.0, amp * 0.96);
        root_x = f_teal;
        let f_coral = fantasia_tension_f(u, t, 1.0, amp * 1.02);
        let sd = fantasia_tension_dist(p, lh, t, 1.0, amp * 1.02);
        let sfil = fantasia_filament(sd, 0.22 + 0.08 * tight_bell * energy, 1.10 + 1.25 * tight_bell * energy);
        let s_vis = smoothstep(0.04, 0.28, tight_bell) * energy;
        rgb = rgb
            + mix(teal_halo, coral_band, 0.32) * fantasia_veil(x, f_teal, f_coral) * (0.062 * tight_bell * energy)
            + coral_core * sfil.x * 0.48 * s_vis
            + coral_band * sfil.y * 0.32 * s_vis;

        // Primary taut cool-teal silk ribbon — matches Rest identically at energy = 0.0.
        let d = fantasia_tension_dist(p, lh, t, 0.0, amp * 0.96);
        let core_r = 0.30 + (0.01 + 0.08 * tight_bell) * energy;
        let halo_r = 1.05 + (0.25 + 1.25 * tight_bell) * energy;
        let fil = fantasia_filament(d, core_r, halo_r);
        let core_col = mix(hairline_rgb, teal_core, (0.14 + 0.86 * tight_bell) * energy);
        let halo_col = mix(hairline_rgb, teal_mid, (0.16 + 0.84 * tight_bell) * energy);
        rgb = rgb
            + core_col * fil.x * (0.34 * base_w + (0.03 + 0.32 * tight_bell) * energy)
            + halo_col * fil.y * (0.05 * base_w + (0.04 + 0.24 * tight_bell) * energy);
    }

    // Seamless luminous intake right at the initial weld (`u -> 1.0`) curving organically
    // along `root_x` so Core's flowing S-conduit ignites smoothly straight into the rising flame!
    if active_flame && bottom_weld > 0.5 {
        let intake_mask = smoothstep(0.62, 0.99, u) * feed_flow;
        if intake_mask > 0.002 {
            let stem_f = fantasia_filament(abs(x - root_x), 0.34, 1.70);
            let feed_tint = select(
                select(
                    select(
                        select(teal_mid, vec3<f32>(0.34, 0.76, 0.96), state == 2u),
                        mix(teal_mid, vec3<f32>(0.94, 0.72, 0.32), 0.42),
                        state == 3u,
                    ),
                    mix(teal_mid, vec3<f32>(0.20, 0.90, 0.66), 0.50),
                    state == 4u,
                ),
                mix(teal_mid, vec3<f32>(0.90, 0.38, 0.44), 0.42),
                state >= 5u,
            );
            rgb = rgb + (mix(feed_tint, teal_core, 0.35) * stem_f.x * 0.32 + feed_tint * stem_f.y * 0.24) * intake_mask * base_w;
        }
    }

    let out_rgb = clamp(
        rgb * pulse_boost * edge_x * top_feather * bot_feather * weld_match * in.color.a,
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    // Pure additive optical emission (alpha = 0.0 in premultiplied blending).
    return vec4<f32>(out_rgb, 0.0);
}

// =============================================================================
// Analytic Gradient-Ramped Optical Glass PCB Trace + Comet Pulse (kind == 33)
// =============================================================================

fn glass_trace(in: Varyings) -> vec4<f32> {
    let hw0 = in.surface.x;
    let hw1 = in.surface.y;
    let glow = in.surface.z;
    let seg_len = max(in.surface.w, 1.0);
    let reach = seg_len * 0.5;
    let u = clamp((in.uv.x + reach) / seg_len, 0.0, 1.0);
    let d = length(vec2<f32>(max(abs(in.uv.x) - reach, 0.0), in.uv.y));

    let hw = mix(hw0, hw1, u);
    let ramp = mix(in.aux.x, in.aux.y, u);
    let core = smoothstep(hw + 0.58, max(hw - 0.14, 0.0), d);
    var halo = 0.0;
    if glow > 0.0 {
        let g = max(d - hw, 0.0) / max(glow, 0.25);
        halo = exp(-g * g * 1.15) * 0.52 + exp(-g * 0.72) * 0.15;
    }

    var rgb = in.color.rgb * (core * 0.96 + halo * 0.64) * ramp;
    let base_alpha = max(core, halo * 0.72) * in.color.a * clamp(ramp, 0.0, 1.0) * in.aux.w;

    // Optional optical energy carrier gliding smoothly inside the fiber:
    // - `pulse_u >= -0.25`: crisp one-shot reactive comet (button click / submit / transition).
    // - `pulse_u <= -1.9`:  continuous velvety ambient current (slow liquid flow, ZERO pulse bullets!).
    let pulse_u = in.aux.z;
    if pulse_u >= -0.25 {
        let du_px = (u - pulse_u) * seg_len;
        let along = select(
            exp(-abs(du_px) / max(seg_len * 0.24, 24.0)),
            exp(-(du_px * du_px) / 30.0),
            du_px >= 0.0
        );
        let p_core = exp(-(d * d) / max((hw + 0.65) * (hw + 0.65), 0.65));
        let p_halo = exp(-(d * d) / max((glow * 2.1 + 4.8) * (glow * 2.1 + 4.8), 20.0));
        let hot_col = mix(in.color.rgb, vec3<f32>(0.92, 0.99, 1.0), 0.68);
        rgb = rgb + hot_col * p_core * along * 0.88 + in.color.rgb * p_halo * along * 0.44;
    } else if pulse_u <= -1.9 {
        let phase0 = -(pulse_u + 2.0);
        let cyc = phase0 + (u * seg_len) / 190.0;
        let pi2 = 6.2831853;
        let w1 = 0.5 + 0.5 * sin(cyc * pi2);
        let w2 = 0.5 + 0.5 * sin(cyc * pi2 * 2.0 - 0.85);
        let swell = 0.24 + 0.56 * pow(w1, 1.35) + 0.20 * pow(w2, 1.65);
        let f_core = exp(-(d * d) / max((hw + 0.55) * (hw + 0.55), 0.55));
        let f_halo = exp(-(d * d) / max((glow * 2.1 + 3.8) * (glow * 2.1 + 3.8), 14.0));
        let silk_col = mix(in.color.rgb, vec3<f32>(0.88, 0.98, 1.0), 0.30);
        rgb = rgb + (silk_col * f_core * 0.54 + in.color.rgb * f_halo * 0.34) * swell * ramp;
    }

    return vec4<f32>(
        clamp(rgb * in.color.a, vec3<f32>(0.0), vec3<f32>(1.0)),
        clamp(base_alpha, 0.0, 1.0),
    );
}

// =============================================================================
// High-Resolution Ordered 8x8 Bayer Dithered Optical Dotmax Telemetry Rail
// (`kind == 34..=41` — replaces coarse 2x4 terminal Braille at native HiDPI px)
// =============================================================================

fn dotmax_bayer8(ix: u32, iy: u32) -> f32 {
    let x = ix & 7u;
    let y = iy & 7u;
    let z = x ^ y;
    let b = ((z & 1u) << 5u)
        | ((y & 1u) << 4u)
        | (((z >> 1u) & 1u) << 3u)
        | (((y >> 1u) & 1u) << 2u)
        | (((z >> 2u) & 1u) << 1u)
        | ((y >> 2u) & 1u);
    return (f32(b) + 0.5) / 64.0;
}

fn dotmax_rail(in: Varyings) -> vec4<f32> {
    let mode = in.kind - 34u;
    let lw = max(in.surface.x, 16.0);
    let lh = max(in.surface.y, 8.0);
    let t = in.surface.z;
    let intensity = clamp(in.surface.w, 0.0, 1.0);
    let accent = in.aux.xyz;
    let progress = clamp(in.aux.w, 0.0, 1.0);

    // Physical pixel coordinates inside the rail + crisp 2.0px micro-dot optical lattice.
    let p = in.uv * vec2<f32>(lw, lh);
    let pitch = 2.0;
    let cell = floor(p / pitch);
    let local = fract(p / pitch) - vec2<f32>(0.5);
    let dot_r = length(local);
    // Razor-crisp optical micro-dot aperture (distinct high-tech dots, smooth sub-pixel edge).
    let dot_aperture = smoothstep(0.56, 0.16, dot_r);
    let bayer = dotmax_bayer8(u32(max(cell.x, 0.0)), u32(max(cell.y, 0.0)));

    // Quantized lattice center coordinates so each dot samples cleanly on the optical grid.
    let pc = (cell + vec2<f32>(0.5)) * pitch;
    let u = clamp(pc.x / lw, 0.0, 1.0);
    let v = (pc.y / lh) * 2.0 - 1.0; // -1 (top) .. +1 (bottom)

    // Smooth circuit-line entry/exit taper: every high-res 8x8 Bayer wave smoothly
    // emerges from and collapses back into a razor-thin etched horizontal circuit lead
    // (`y = lh * 0.5`) that runs cleanly out to the edges (zero abrupt cutoff, 100% WGSL compliant!).
    let wave_env = smoothstep(0.04, 0.16, u) * (1.0 - smoothstep(0.84, 0.96, u));
    let left_term = smoothstep(0.0, 0.014, u);
    let base_col = in.color.rgb;
    let ice_hi = vec3<f32>(0.84, 0.96, 1.00);
    let hairline_rgb = vec3<f32>(0.48, 0.78, 0.90);
    // Razor-thin continuous circuit lead at the rail's centerline (`y = lh * 0.5`),
    // crisp on left & right circuit stubs and subtly sustaining beneath the dithered wave.
    let dy_mid_px = abs(p.y - lh * 0.5);
    let lead_core = exp(-(dy_mid_px * dy_mid_px) / 0.42);
    let lead_halo = exp(-(dy_mid_px * dy_mid_px) / 3.4);
    let lead_weight = (0.28 + 0.72 * (1.0 - wave_env)) * left_term;
    // Pinpoint optical terminal via dot near left entry (`x = 5px`) so the left end anchors cleanly.
    let dx_via_l = p.x - 5.0;
    let via_l = exp(-(dx_via_l * dx_via_l + dy_mid_px * dy_mid_px) / 2.2) * 0.55;

    var field = 0.0;
    var accent_mix = 0.0;
    var hot_spark = 0.0;

    if mode == 0u {
        // 0 · AMBIENT QUIET — minimal, serene high-resolution dithered glacial-teal silk tide.
        let w1 = (0.40 * sin(u * 11.5 - t * 0.78) + 0.14 * sin(u * 21.0 + t * 0.36)) * wave_env;
        let w2 = (0.26 * cos(u * 8.0 + t * 0.48 - 1.1)) * wave_env;
        let d1 = abs(v - w1);
        let d2 = abs(v - w2);
        let band1 = exp(-(d1 * d1) / 0.10) * 0.68;
        let band2 = exp(-(d2 * d2) / 0.16) * 0.30;
        let veil = (1.0 - smoothstep(0.0, 0.36, abs(v - (w1 + w2) * 0.5) - abs(w1 - w2) * 0.5)) * 0.16;
        field = clamp(band1 + band2 + veil, 0.0, 1.0) * (0.44 + 0.18 * intensity);
        accent_mix = exp(-(d1 * d1) / 0.025) * 0.18;
    } else if mode == 1u {
        // 1 · THINKING / QUANTUM LOOM — serene braided counter-propagating optical silk harmonics.
        let k = 14.5 + 5.5 * intensity;
        let s0 = (0.50 * sin(u * k - t * 1.25) * (0.74 + 0.26 * cos(u * 5.0 + t * 0.45))) * wave_env;
        let s1 = (0.44 * sin(u * (k * 1.18) + t * 1.05 + 1.4)) * wave_env;
        let s2 = (0.28 * cos(u * (k * 0.68) - t * 0.78 + 2.6)) * wave_env;
        let d0 = abs(v - s0);
        let d1 = abs(v - s1);
        let d2 = abs(v - s2);
        let r0 = exp(-(d0 * d0) / 0.068) * 0.86;
        let r1 = exp(-(d1 * d1) / 0.082) * 0.64;
        let r2 = exp(-(d2 * d2) / 0.115) * 0.36;
        let pocket = (1.0 - smoothstep(0.0, 0.28, abs(v - (s0 + s1) * 0.5) - abs(s0 - s1) * 0.5)) * 0.22;
        let cross = exp(-pow(s0 - s1, 2.0) * 32.0) * exp(-(v - s0) * (v - s0) * 16.0);
        field = clamp(r0 + r1 + r2 + pocket, 0.0, 1.0) * (0.66 + 0.34 * intensity);
        accent_mix = clamp(cross * 0.72 + r1 * 0.22, 0.0, 0.85);
        hot_spark = cross * 0.62;
    } else if mode == 2u {
        // 2 · WORK / STREAK SURGE — calm gliding optical current + silky dithered wake.
        let head = fract(t * (0.20 + 0.11 * intensity));
        // Signed cyclic distance: 0 at head, > 0 trailing behind head, < 0 leading ahead of head.
        let d_wrap = fract(head - u + 0.5) - 0.5;
        let front = select(
            exp(-(d_wrap * d_wrap) / 0.0024),
            exp(-(d_wrap * d_wrap) / 0.00075),
            d_wrap < 0.0
        );
        let wake = select(
            exp(-d_wrap * 4.8),
            exp(-(d_wrap * d_wrap) / 0.0010),
            d_wrap < 0.0
        );
        let wave_y = 0.40 * sin(u * 18.0 - t * 1.85) * (0.42 + 0.58 * wake) * wave_env;
        let echo_y = 0.26 * cos(u * 12.0 + t * 1.30 + 0.8) * (0.35 + 0.65 * wake) * wave_env;
        let ribbon = exp(-pow(v - wave_y, 2.0) / (0.055 + 0.11 * wake));
        let echo = exp(-pow(v - echo_y, 2.0) / 0.095) * 0.34;
        field = clamp(ribbon * (0.44 + 0.56 * wake) + echo + front * exp(-(v * v) / 0.20) * 0.84, 0.0, 1.0);
        accent_mix = clamp(front * 0.90 + wake * exp(-pow(v - wave_y, 2.0) / 0.10) * 0.42, 0.0, 0.95);
        hot_spark = front * exp(-pow(v - wave_y, 2.0) / 0.08) * 0.82;
    } else if mode == 3u {
        // 3 · VERIFIER / SYNCLOCK — sleek symmetrical optical calipers locking tightly at center.
        let sym = abs(u - 0.5) * 2.0; // 0 at center, 1 at edges
        let caliper = 0.12 + 0.72 * (0.5 + 0.5 * cos(t * 1.8));
        let lock_ring = exp(-pow(sym - caliper * 0.42, 2.0) / 0.0028);
        let center_lock = exp(-(sym * sym) / 0.0022) * (0.78 + 0.22 * sin(t * 4.0));
        let stand = 0.44 * sin(sym * 18.0 - t * 2.4) * (1.0 - sym * 0.45) * wave_env;
        let band = exp(-pow(v - stand, 2.0) / 0.072) * 0.72;
        let mirror = exp(-pow(v + stand, 2.0) / 0.072) * 0.52;
        field = clamp(band + mirror + lock_ring * exp(-(v * v) / 0.24) * 0.72 + center_lock * exp(-(v * v) / 0.15), 0.0, 1.0);
        accent_mix = clamp(center_lock * 0.92 + lock_ring * 0.52, 0.0, 0.95);
        hot_spark = center_lock * exp(-(v * v) / 0.08) * 0.76;
    } else if mode == 4u {
        // 4 · SWARM / AGENT DISPATCH & RENDEZVOUS — multi-lane converging optical packets.
        let sym = abs(u - 0.5) * 2.0;
        let carrier = exp(-(v * v) / 0.12) * 0.34;
        var pkts = 0.0;
        for (var i = 0; i < 3; i = i + 1) {
            let fi = f32(i);
            let lane_y = (fi - 1.0) * 0.48 * wave_env;
            let pos = fract(t * 0.46 + fi * 0.333);
            let dp = abs(sym - (1.0 - pos));
            pkts = pkts + exp(-(dp * dp) / 0.0032) * exp(-pow(v - lane_y, 2.0) / 0.09);
        }
        let hub = exp(-(sym * sym) / 0.006) * exp(-(v * v) / 0.28) * 0.85;
        field = clamp(carrier + pkts * 0.88 + hub, 0.0, 1.0);
        accent_mix = clamp(hub * 0.80 + pkts * 0.38, 0.0, 0.90);
        hot_spark = hub * 0.70;
    } else if mode == 5u {
        // 5 · BREAKTHROUGH BURST — symmetrical shockwave ripple dissolving into mint Bayer sparks.
        let sym = abs(u - 0.5) * 2.0;
        let r = progress * 1.15;
        let shock = exp(-pow(sym - r, 2.0) / 0.0065) * (1.0 - progress * 0.55);
        let tail = smoothstep(max(r - 0.38, 0.0), max(r, 0.001), sym) * step(sym, r) * (1.0 - progress) * 0.58;
        let harmonic = 0.42 * sin(sym * 24.0 - t * 4.0) * (1.0 - progress * 0.5) * wave_env;
        let crest = exp(-pow(v - harmonic, 2.0) / 0.14) * (0.35 + 0.65 * tail);
        field = clamp(shock * exp(-(v * v) / 0.65) + crest, 0.0, 1.0);
        accent_mix = clamp(shock * 0.95 + tail * 0.62, 0.0, 1.0);
        hot_spark = shock * exp(-(v * v) / 0.18) * 0.92;
    } else if mode == 6u {
        // 6 · HEAT / STALL / FAULT — taut high-frequency crimson-amber dithered tension band.
        let tremor = 0.48 * sin(u * 42.0 + t * 5.2) * cos(u * 13.0 - t * 2.6) * wave_env;
        let d = abs(v - tremor);
        let core = exp(-(d * d) / 0.11) * 0.84;
        let pulse = 0.74 + 0.26 * sin(t * 4.5);
        field = clamp(core * pulse + exp(-(v * v) / 0.35) * 0.22, 0.0, 1.0);
        accent_mix = 0.85;
        hot_spark = exp(-(d * d) / 0.025) * 0.55 * pulse;
    } else {
        // 7 · SETTLED HAIRLINE — ultra-quiet precision micro-dotted optical horizon line.
        let line = exp(-(v * v) / 0.05) * 0.34;
        field = line * (0.65 + 0.35 * sin(u * 8.0));
        accent_mix = 0.0;
    }

    let env = clamp(field * wave_env, 0.0, 1.0);
    let lead_vis = (lead_core * 0.54 + lead_halo * 0.10) * lead_weight + via_l;
    if env <= 0.004 && lead_vis <= 0.004 {
        return vec4<f32>(0.0);
    }

    // 4-step ordered 8x8 Bayer micro-dither quantization (razor-crisp high-tech dot matrix!).
    let levels = 4.0;
    let dithered = clamp(floor(env * levels + bayer) / levels, 0.0, 1.0);
    let dot_luma = dithered * dot_aperture;
    let carrier = env * 0.14;
    let luma = clamp(dot_luma * 0.92 + carrier, 0.0, 1.0);

    // Optical glass color grading: glacial teal base -> subtle accent -> diamond-ice dot highlights.
    var col = mix(base_col, accent, clamp(accent_mix, 0.0, 1.0));
    let hi_factor = smoothstep(0.68, 1.0, dithered) * 0.48 + hot_spark * 0.55;
    col = mix(col, ice_hi, clamp(hi_factor, 0.0, 0.88));

    let dot_rgb = col * luma;
    let lead_rgb = mix(hairline_rgb, col, 0.35) * lead_vis;
    let out_a = clamp(max(dot_luma * 0.90 + carrier * 0.55, lead_vis * 1.15) * in.color.a, 0.0, 1.0);
    let out_rgb = clamp((dot_rgb + lead_rgb) * in.color.a, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(out_rgb, out_a);
}

// =============================================================================
// Minimal Living-Border Optical Bloom for Active Loop Indicator (kind == 42)
// Directly in line with `fantasia_line`: a whisper-thin etched border hairline
// that organically peels and breathes into 2 razor-fine silk filaments (cool
// glacial teal + subtle ambient-fire / mint counterpoint) with a delicate
// ribbon pocket veil and micro-dithered Bayer shimmer — calm, posh, seamless.
// =============================================================================

fn loop_bloom_wave(u: f32, t: f32, strand: f32, rise_max: f32, edge_bell: f32) -> f32 {
    // Organic localized breathing envelope so the border expands gracefully in calm
    // underwater-coral / laminar-fire swells rather than noisy wall-to-wall waves.
    let drift_u = u - 0.5;
    let breath_a = exp(-pow(u - (0.34 + 0.10 * sin(t * 0.24)), 2.0) / 0.048);
    let breath_b = exp(-pow(u - (0.68 + 0.09 * cos(t * 0.20 + 1.1)), 2.0) / 0.038);
    let swell = clamp(0.18 + 0.72 * breath_a + 0.56 * breath_b, 0.0, 1.0);
    if strand < 0.5 {
        // Primary cool glacial-teal silk wave (serene long harmonic period).
        let w = 0.50
            + 0.34 * sin(u * 8.2 - t * 0.52)
            + 0.16 * cos(u * 15.6 + t * 0.34 - 0.7);
        return max(w, 0.0) * rise_max * swell * edge_bell;
    } else if strand < 1.5 {
        // Counter-drifting complementary ambient-fire / seafoam harmonic silk wisp.
        let w = 0.44
            + 0.36 * sin(u * 10.6 + t * 0.44 + 1.45)
            + 0.20 * cos(u * 18.4 - t * 0.58 + 0.4);
        let local_env = 0.22 + 0.78 * clamp(breath_a * 0.85 + breath_b * 0.95, 0.0, 1.0);
        return max(w, 0.0) * rise_max * 0.86 * local_env * edge_bell * (0.92 + 0.08 * cos(drift_u * 6.0));
    } else {
        // Whisper-faint fine overtone hairline tucked near the crest.
        let w = 0.42
            + 0.32 * cos(u * 13.0 - t * 0.52 + 2.3)
            + 0.16 * sin(u * 21.0 + t * 0.38);
        return max(w, 0.0) * rise_max * 0.58 * swell * edge_bell;
    }
}

fn loop_bloom(in: Varyings) -> vec4<f32> {
    let lw = max(in.surface.x, 32.0);
    let lh = max(in.surface.y, 12.0);
    let t = in.surface.z;
    let energy = clamp(in.surface.w, 0.0, 1.0);
    let accent = in.aux.xyz;
    let progress = clamp(in.aux.w, 0.0, 1.0);

    let p = in.uv * vec2<f32>(lw, lh);
    let u = clamp(in.uv.x, 0.0, 1.0);
    let y_base = lh - 2.0;
    let dy = y_base - p.y; // 0 on etched border seam, > 0 rising organically above it

    // Pure transparent living-border breakout directly off the composer's top hairline:
    // ZERO dark backdrop box blocking transcript text above it; the border line itself
    // expands smoothly upward into laminar silk filaments and rejoins cleanly at both ends.
    let edge_bell = smoothstep(0.015, 0.11, u) * (1.0 - smoothstep(0.89, 0.985, u));
    let base_col = in.color.rgb;
    let hairline_col = mix(base_col, vec3<f32>(0.76, 0.86, 0.94), 0.34);
    let ice_hi = mix(base_col, vec3<f32>(0.96, 1.00, 1.00), 0.76);

    // 1. Single razor-thin etched horizontal border hairline seated flush on `comp_top`.
    let d_seam = abs(p.y - y_base);
    let seam_core = exp(-(d_seam * d_seam) / 0.34);
    let seam_halo = exp(-(d_seam * d_seam) / 2.8);
    var rgb = hairline_col * (seam_core * (0.28 + 0.16 * energy) + seam_halo * (0.04 + 0.04 * energy));
    var alpha = seam_core * (0.44 + 0.20 * energy) + seam_halo * (0.08 + 0.06 * energy);

    // 2. Three razor-thin living silk curves (matching `fantasia_filament` precision):
    //    Primary cool-teal ribbon, complementary warm ambient-fire/mint ribbon, whisper overtone.
    let rise_max = (lh - 5.0) * clamp(energy * 0.94, 0.0, 0.94);
    let eps = 1.5 / lw;
    let u2 = min(u + eps, 1.0);
    let eb2 = smoothstep(0.015, 0.11, u2) * (1.0 - smoothstep(0.89, 0.985, u2));

    // Subtle organic horizontal sea-coral sway strictly on the rising waves.
    let sway = 0.0045 * clamp(dy / max(rise_max, 1.0), 0.0, 1.0)
        * sin(u * 9.5 + dy * 0.11 - t * 0.72);
    let us = clamp(u + sway, 0.0, 1.0);
    let us2 = min(us + eps, 1.0);

    let h0 = loop_bloom_wave(us, t, 0.0, rise_max, edge_bell);
    let h0_b = loop_bloom_wave(us2, t, 0.0, rise_max, eb2);
    let d0 = abs(dy - h0) / sqrt(1.0 + pow((h0_b - h0) / 1.5, 2.0));
    let f0 = fantasia_filament(d0, 0.28, 1.45);
    let h0_frac = clamp(h0 / max(rise_max, 1.0), 0.0, 1.0);
    let col0_core = mix(hairline_col, ice_hi, 0.28 + 0.60 * h0_frac);
    let col0_halo = mix(hairline_col, base_col, 0.38 + 0.55 * h0_frac);
    let w0 = (0.34 + 0.72 * energy) * smoothstep(0.02, 0.14, h0_frac + 0.05);
    rgb = rgb + (col0_core * f0.x * 0.64 + col0_halo * f0.y * 0.28) * w0;
    alpha = max(alpha, (f0.x * 0.80 + f0.y * 0.32) * w0);

    let h1 = loop_bloom_wave(us, t, 1.0, rise_max, edge_bell);
    let h1_b = loop_bloom_wave(us2, t, 1.0, rise_max, eb2);
    let d1 = abs(dy - h1) / sqrt(1.0 + pow((h1_b - h1) / 1.5, 2.0));
    let f1 = fantasia_filament(d1, 0.26, 1.40);
    let h1_frac = clamp(h1 / max(rise_max, 1.0), 0.0, 1.0);
    let col1_core = mix(base_col, mix(accent, ice_hi, 0.35), 0.42 + 0.54 * h1_frac);
    let col1_halo = mix(base_col, accent, 0.48 + 0.48 * h1_frac);
    let w1 = (0.28 + 0.76 * energy) * smoothstep(0.04, 0.22, h1_frac);
    rgb = rgb + (col1_core * f1.x * 0.58 + col1_halo * f1.y * 0.26) * w1;
    alpha = max(alpha, (f1.x * 0.74 + f1.y * 0.28) * w1);

    let h2 = loop_bloom_wave(us, t, 2.0, rise_max, edge_bell);
    let h2_b = loop_bloom_wave(us2, t, 2.0, rise_max, eb2);
    let d2 = abs(dy - h2) / sqrt(1.0 + pow((h2_b - h2) / 1.5, 2.0));
    let f2 = fantasia_filament(d2, 0.18, 0.95);
    let w2 = (0.18 + 0.42 * energy) * smoothstep(0.05, 0.25, h2 / max(rise_max, 1.0));
    rgb = rgb + base_col * (f2.x * 0.34 + f2.y * 0.14) * w2;

    // 3. Translucent silk veil + whisper-delicate 8x8 Bayer micro-dot shimmer STRICTLY
    //    tucked inside the narrow ribbon pocket between the two living filaments (zero flood!).
    let pocket = fantasia_veil(dy, h0, h1) * smoothstep(1.2, 6.0, abs(h0 - h1));
    if pocket > 0.01 {
        let cell = floor(p / 2.0);
        let local = fract(p / 2.0) - vec2<f32>(0.5);
        let dot_m = smoothstep(0.50, 0.16, length(local));
        let bayer = dotmax_bayer8(u32(max(cell.x, 0.0)), u32(max(cell.y, 0.0)));
        let q = clamp(floor(pocket * 0.85 * 4.0 + bayer) / 4.0, 0.0, 1.0);
        let veil_col = mix(base_col, accent, clamp(h1_frac * 0.55, 0.0, 0.55));
        let shimmer = (pocket * 0.075 + q * dot_m * 0.16) * energy;
        rgb = rgb + veil_col * shimmer;
        alpha = max(alpha, shimmer * 0.75);
    }

    // 4. Restrained pinpoint optical progress bead gliding silently along the bottom seam.
    let head_u = select(
        fract(t * 0.11),
        clamp(progress, 0.03, 0.97),
        progress > 0.005
    );
    let dx_head = (u - head_u) * lw;
    let bead_core = exp(-(dx_head * dx_head) / 6.0) * exp(-(d_seam * d_seam) / 1.4);
    let bead_tail = select(
        exp(-abs(dx_head) / 34.0),
        exp(-(dx_head * dx_head) / 12.0),
        dx_head >= 0.0
    ) * exp(-(d_seam * d_seam) / 2.8);
    let bead_col = mix(accent, ice_hi, 0.52);
    rgb = rgb + bead_col * (bead_core * 0.62 + bead_tail * 0.18 * energy);
    alpha = max(alpha, bead_core * 0.76);

    let a_out = clamp(alpha * in.color.a, 0.0, 1.0);
    let rgb_out = clamp(rgb * in.color.a, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(rgb_out, a_out);
}

// =========================================================================
// REUSABLE SACRED-GRID.ART AMBIENT LATTICE (`kind == 43u`)
// Full corner-to-corner hexagonal Flower-of-Life tiling (2x harmonic fractal
// overlap) anchored on `in.extra` (`center_uv`, e.g. exact center of the
// middle Chronometer dial) + synchronized radial 6-ring breathing lotus bloom.
// =========================================================================
fn fol_hex_field(p: vec2<f32>, spacing: f32, radius: f32, half_w: f32) -> f32 {
    if spacing < 8.0 || radius < 2.0 {
        return 0.0;
    }
    let sqrt3_half = 0.8660254;
    let fv = p.y / (sqrt3_half * spacing);
    let fu = (p.x - 0.5 * spacing * fv) / spacing;
    let iu = round(fu);
    let iv = round(fv);
    let aa_in = max(half_w - 0.45, 0.0);
    let aa_out = half_w + 0.95;

    // Exact 7-cell hexagonal neighborhood covers every overlapping circle for r <= 1.08 * spacing.
    var sum = 0.0;
    let offsets = array<vec2<f32>, 7>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(-1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
    );
    for (var k = 0u; k < 7u; k = k + 1u) {
        let cu = iu + offsets[k].x;
        let cv = iv + offsets[k].y;
        let c = vec2<f32>((cu + 0.5 * cv) * spacing, cv * sqrt3_half * spacing);
        sum = sum + smoothstep(aa_out, aa_in, abs(length(p - c) - radius));
    }
    return sum;
}

fn fol_unit_ring(q: vec2<f32>, r: f32, half_w: f32) -> f32 {
    if r < 1.2 {
        return 0.0;
    }
    let bound = 2.0 * r + half_w + 1.8;
    if dot(q, q) > bound * bound {
        return 0.0;
    }
    let aa_in = max(half_w - 0.45, 0.0);
    let aa_out = half_w + 0.95;
    var sum = smoothstep(aa_out, aa_in, abs(length(q) - r));
    for (var k = 0u; k < 6u; k = k + 1u) {
        let a = f32(k) * 1.04719755;
        let c = vec2<f32>(cos(a), sin(a)) * r;
        sum = sum + smoothstep(aa_out, aa_in, abs(length(q - c) - r));
    }
    return sum;
}

fn sacred_cathedral_wave(p: vec2<f32>, cell_r: f32, g: f32, half_w: f32) -> f32 {
    let fade = smoothstep(0.0, 0.22, g) * (1.0 - smoothstep(0.78, 1.0, g));
    if fade < 0.002 || g < 0.015 {
        return 0.0;
    }
    // Synchronized breathing radius expansion across both infinite hexagonal scales:
    // macro Flower-of-Life field (spacing = cell_r) + 2x fractal sub-field (spacing = 0.5 * cell_r)
    // so interlocking 6-fold petals fill 100% of the background corner-to-corner.
    let breathe = 0.34 + 0.66 * g;
    let macro_field = fol_hex_field(p, cell_r, cell_r * breathe, half_w);
    let micro_field = fol_hex_field(p, cell_r * 0.5, cell_r * 0.5 * breathe, half_w * 0.85);

    // Balanced central lotus bloom expanding symmetrically around the exact focal center `p = 0`
    // (1 root + 6-ring + 12-petal outer halo, no center pileup blowout!).
    let r_center = cell_r * 1.15 * g;
    let r_ring1 = cell_r * 0.575 * g;
    var central = fol_unit_ring(p, r_center, half_w) * 0.85;
    for (var k = 0u; k < 6u; k = k + 1u) {
        let a = f32(k) * 1.04719755;
        let pos = vec2<f32>(cos(a), sin(a)) * (cell_r * 0.575);
        central = central + 0.55 * fol_unit_ring(p - pos, r_ring1, half_w * 0.88);
    }

    let acc = macro_field * 0.96 + micro_field * 0.68 + central * 0.58;
    // Soft translucent overlap compression: fine individual arcs stay whisper-faint,
    // exact 60° petal intersections shimmer gently without blowing out the center.
    return (1.0 - exp(-acc * 0.22)) * fade;
}

// =========================================================================
// SHARED CONCEPT B/D STEPPED-NOTCH OPTICAL GLASS SILHOUETTE SDF
// Negative strictly inside the housing, 0.0 on the exact beveled perimeter.
// Uses smooth-max CNC fillet knees so every 45° architectural notch blends
// smoothly into the horizontal bevels (matching Concept B & Concept D).
// =========================================================================
fn sd_round_box_local(q: vec2<f32>, lw: f32, lh: f32, r: f32) -> f32 {
    let half = vec2<f32>(lw * 0.5, lh * 0.5);
    let d = abs(q - half) - (half - vec2<f32>(r));
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - r;
}

fn smin_fillet(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / max(k, 0.001), 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn smax_fillet(a: f32, b: f32, k: f32) -> f32 {
    return -smin_fillet(-a, -b, k);
}

fn card_notch_sdf(q: vec2<f32>, lw: f32, lh: f32, notch: f32, mask_bits: u32, corner_r: f32) -> f32 {
    var sd = sd_round_box_local(q, lw, lh, corner_r);
    let knee_k = clamp(notch * 0.42, 3.0, 6.0);
    if notch > 0.5 && (mask_bits & 1u) != 0u {
        // Concept B top-right 45°-stepped architectural bezel notch (smooth CNC fillet knees)
        let x_tr = lw * 0.665;
        let d1 = (q.x - q.y - x_tr) * 0.70710678;
        let d2 = notch - q.y;
        let cut_tr = smin_fillet(d1, d2, knee_k);
        sd = smax_fillet(sd, cut_tr, knee_k);
    }
    if notch > 0.5 && (mask_bits & 2u) != 0u {
        // Concept B bottom-left 45°-stepped architectural bezel notch (smooth CNC fillet knees)
        let x_bl = lw * 0.305 - notch;
        let b1 = ((q.y - (lh - notch)) - (q.x - x_bl)) * 0.70710678;
        let b2 = q.y - (lh - notch);
        let cut_bl = smin_fillet(b1, b2, knee_k);
        sd = smax_fillet(sd, cut_bl, knee_k);
    }
    return sd;
}

fn sacred_lattice(in: Varyings) -> vec4<f32> {
    let lw = max(in.surface.x, 16.0);
    let lh = max(in.surface.y, 16.0);
    let t = in.surface.z;
    let intensity = clamp(in.surface.w, 0.0, 1.0);
    let scale = clamp(in.aux.w, 0.15, 2.0);
    // Exact caller-specified focal center (e.g. exact center of the middle Chronometer dial),
    // falling back cleanly to geometric center `(0.5, 0.5)`.
    let has_center = in.extra.x > 0.001 || in.extra.y > 0.001;
    let center_uv = select(vec2<f32>(0.5, 0.5), in.extra.xy, has_center);
    let p = (in.uv - center_uv) * vec2<f32>(lw, lh);

    // Optional pixel-exact clipping strictly INSIDE Concept B's double-channel bezel groove.
    let notch_bits = u32(round(clamp(in.extra.z, 0.0, 3.0)));
    var notch_mask = 1.0;
    if notch_bits != 0u {
        let q_px = in.uv * vec2<f32>(lw, lh);
        let sd_clip = card_notch_sdf(q_px, lw, lh, 13.0, notch_bits, 10.0);
        notch_mask = smoothstep(-7.2, -10.5, sd_clip);
    }

    // Ultra-clean perimeter-only anti-clip feather so overlapping petals fill edge-to-edge.
    let ex = smoothstep(0.0, 0.025, in.uv.x) * smoothstep(0.0, 0.025, 1.0 - in.uv.x);
    let ey = smoothstep(0.0, 0.035, in.uv.y) * smoothstep(0.0, 0.035, 1.0 - in.uv.y);
    // Gentle radial weighting keeps the centered lotus subtly primary while maintaining full edge fill.
    let diag = length(vec2<f32>(lw, lh));
    let rad_n = length(p) / max(diag * 0.55, 1.0);
    let radial_weight = mix(1.0, 0.82, smoothstep(0.18, 1.15, rad_n));
    let mask = ex * ey * radial_weight * notch_mask;

    // A. Whisper-faint architectural hair-grid (44px) anchored to the lotus center.
    let xy_dx = abs(fract((p.x + 22.0) / 44.0) - 0.5) * 44.0;
    let xy_dy = abs(fract((p.y + 22.0) / 44.0) - 0.5) * 44.0;
    let xy_line = smoothstep(0.85, 0.12, min(xy_dx, xy_dy)) * 0.042 * intensity;

    // B. Full-coverage 2x fractal hexagonal Flower-of-Life field + half-cycle breathing stack.
    let cell_r = clamp(min(lw, lh) * 0.285 * (scale / 0.5), 54.0, 148.0);
    let half_w = clamp(cell_r * 0.0076, 0.70, 0.96);
    let cycle_s = 24.0;
    let g0 = fract(t / cycle_s);
    let g1 = fract(t / cycle_s + 0.5);
    let w0 = sacred_cathedral_wave(p, cell_r, g0, half_w);
    let w1 = sacred_cathedral_wave(p, cell_r, g1, half_w) * 0.88;
    // Calibrated whisper gain: unmistakable overlapping sacred geometry corner-to-corner,
    // ~45% softer than bright overlays so text & dials always command the foreground.
    let cathedral = clamp(w0 + w1 * (1.0 - w0 * 0.38), 0.0, 1.0) * (0.28 + 0.72 * intensity);

    // Subtle cool-teal optical hue drift
    let hue_shift = 0.5 + 0.5 * sin(t * 0.24);
    let shape_col = mix(in.color.rgb, in.aux.xyz, hue_shift * 0.45);
    let xy_col = mix(vec3<f32>(0.16, 0.24, 0.32), in.color.rgb, 0.42);

    let rgb = (xy_col * xy_line + shape_col * cathedral * 0.96) * mask * in.color.a;
    let a = clamp((xy_line + cathedral * 0.84) * mask * in.color.a, 0.0, 0.84);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), a);
}

// =========================================================================
// GPU 270° ROTARY CHRONOMETER ARC DIAL (`kind == 44u`)
// =========================================================================
fn chrono_arc(in: Varyings) -> vec4<f32> {
    let lw = max(in.surface.x, 16.0);
    let lh = max(in.surface.y, 16.0);
    let val = clamp(in.surface.z, 0.0, 1.0);
    let focused = clamp(in.surface.w, 0.0, 1.0);
    let phase = in.aux.w;

    let p = (in.uv - vec2<f32>(0.5, 0.52)) * vec2<f32>(lw, lh);
    let dist = length(p);
    let r = min(lw, lh) * 0.355;

    // Clockwise sweep from 135° (bottom-left) across 270° to 405° (bottom-right)
    let start_ang = 2.3561945; // 135°
    let sweep = 4.71238898;    // 270°
    let tau = 6.2831853;
    var rel = atan2(p.y, p.x) - start_ang;
    if rel < 0.0 {
        rel = rel + tau;
    }
    let on_sweep = smoothstep(-0.025, 0.015, rel) * (1.0 - smoothstep(sweep - 0.015, sweep + 0.025, rel));
    let frac = rel / sweep;

    // 1. Subtle recessed dark circular center + fine inner etched hairline ring
    let inner_r = r - 11.5;
    let inner_disc = smoothstep(inner_r + 1.0, inner_r - 0.8, dist) * 0.36;
    let inner_ring = smoothstep(1.15, 0.2, abs(dist - inner_r)) * (0.14 + 0.10 * focused);

    // 2. 25 precision etched perimeter degree ticks along the 270° arc
    var tick_val = 0.0;
    var tick_lit = 0.0;
    if dist >= r + 4.5 && dist <= r + 14.5 && rel <= sweep + 0.06 {
        let idx = clamp(round(frac * 24.0), 0.0, 24.0);
        let t_ang = idx / 24.0 * sweep;
        let d_ang_px = abs(rel - t_ang) * dist;
        let is_major = select(0.0, 1.0, abs(idx - round(idx / 6.0) * 6.0) < 0.1);
        let r_in = mix(r + 7.5, r + 5.5, is_major);
        let r_out = r + 12.2;
        let in_rad = smoothstep(r_in - 0.8, r_in + 0.4, dist) * smoothstep(r_out + 0.8, r_out - 0.4, dist);
        let half_tw = mix(0.45, 0.72, is_major);
        let t_mask = smoothstep(half_tw + 0.75, max(half_tw - 0.25, 0.0), d_ang_px) * in_rad;
        let lit = select(0.0, 1.0, (idx / 24.0) <= val + 0.005);
        tick_val = t_mask * (0.30 + 0.18 * is_major);
        tick_lit = t_mask * lit * (0.68 + 0.26 * focused);
    }

    // 3. Recessed steel track arc + luminous swept fill arc + ambient glow
    let d_arc = abs(dist - r);
    let track = smoothstep(2.4, 1.15, d_arc) * on_sweep * 0.44;
    let fill_end = smoothstep(val + 0.015, val - 0.005, frac) * step(0.004, val);
    let fill_core = smoothstep(2.5, 1.15, d_arc) * on_sweep * fill_end;
    let fill_glow = exp(-(d_arc * d_arc) / 26.0) * on_sweep * fill_end * (0.32 + 0.22 * focused);

    // 4. Glowing circular crystal indicator pip riding the exact active arc tip
    let tip_ang = start_ang + sweep * val;
    let tip_p = vec2<f32>(cos(tip_ang), sin(tip_ang)) * r;
    let d_tip = length(p - tip_p);
    let pip_halo = exp(-(d_tip * d_tip) / 52.0) * (0.38 + 0.26 * focused) * (0.92 + 0.08 * sin(phase * 2.2));
    let pip_body = smoothstep(5.4, 4.2, d_tip);
    let pip_rim = smoothstep(5.9, 4.8, d_tip) * smoothstep(3.2, 4.1, d_tip);
    let pip_core = smoothstep(2.4, 1.2, d_tip);

    // Theme-harmonized optical color composition (premultiplied alpha):
    // preserves Frost/Dark glacial steel-cyan identically while making Matrix
    // obsidian-emerald -> phosphor-mint and Neon smoked indigo -> electric cyan!
    let c_in = in.color.rgb;
    let is_matrix_dial = c_in.g > c_in.b * 1.15 && c_in.g > c_in.r * 1.35;
    let track_rgb = select(
        mix(vec3<f32>(0.18, 0.34, 0.48), c_in * 0.42, 0.35),
        vec3<f32>(0.10, 0.38, 0.22),
        is_matrix_dial
    );
    let fill_start = select(
        mix(vec3<f32>(0.18, 0.54, 0.74), c_in * 0.62, 0.30),
        vec3<f32>(0.08, 0.54, 0.30),
        is_matrix_dial
    );
    let fill_rgb = mix(fill_start, c_in, clamp(frac / max(val, 0.01), 0.0, 1.0));
    let hi_rgb = mix(in.aux.xyz, vec3<f32>(0.92, 0.99, 1.0), 0.45);
    let dark_body = select(
        vec3<f32>(0.035, 0.085, 0.145),
        vec3<f32>(0.022, 0.082, 0.048),
        is_matrix_dial
    );

    var rgb = dark_body * inner_disc
        + track_rgb * (inner_ring + track + tick_val * (1.0 - tick_lit))
        + in.color.rgb * tick_lit
        + fill_rgb * (fill_core * 1.10 + fill_glow)
        + in.aux.xyz * pip_halo;
    var a = clamp(inner_disc + inner_ring + track + tick_val + tick_lit + fill_core + fill_glow + pip_halo, 0.0, 1.0);

    if pip_body > 0.001 || pip_rim > 0.001 {
        let pip_col = mix(dark_body, hi_rgb, clamp(pip_rim + pip_core, 0.0, 1.0));
        let pip_a = clamp(pip_body + pip_rim, 0.0, 1.0);
        rgb = mix(rgb, pip_col, pip_a);
        a = max(a, pip_a);
    }

    let out_a = clamp(a * in.color.a, 0.0, 1.0);
    return vec4<f32>(clamp(rgb * in.color.a, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
}

// =========================================================================
// CONCEPT B / CONCEPT D STEPPED-NOTCH OPTICAL GLASS HOUSING (`kind == 45u`)
// style == 0u: Concept B "Motherboard Dock" — rounded CNC-filleted stepped-notch
//              obsidian glass slab, physical double-channel brushed bezel,
//              and 4 hollow recessed circular PCB mounting via sockets.
// style == 1u: Concept D "Motherboard Popover" — rounded smoked-obsidian shell,
//              double-bezel channel, side recessed grip reliefs, and right-rail
//              micrometer calibration ticks & pips.
// style == 2u: Reusable rounded frosted optical-glass pill/container (`notch` = corner_r)
//              for SCOPE / OBJECTIVE bars, Concept B buttons, and Concept D pills.
// style == 3u: Integrated Chat-Box Sci-Fi Dock Tab — razor-thin 45° right-beveled
//              optical trapezoid with open bottom weld fused directly onto `comp_top`.
// style == 4u: Upward-Expanding Sci-Fi Action Drawer — clean thin single-hairline
//              45°-chamfered smoked-glass housing rising seamlessly out of the dock tab.
// style == 5u: Right-Edge Vertical Circuit Output Rail — smoked optical glass with
//              open right weld fused flush to the right window edge & 45° left chamfers.
// =========================================================================
fn notched_frame(in: Varyings) -> vec4<f32> {
    let lw = max(in.surface.x, 8.0);
    let lh = max(in.surface.y, 8.0);
    let notch = clamp(in.surface.z, 0.0, 28.0);
    let style = u32(round(in.surface.w));
    let q = in.uv * vec2<f32>(lw, lh);

    let base_rgb = in.color.rgb;
    let rim_rgb = in.aux.rgb;
    let rim_a = in.aux.a;
    let shadow_rgb = in.extra.xyz;
    let elec = clamp(in.extra.w, 0.0, 1.0);
    let has_shadow = elec > 0.01;
    let shadow_col = select(rim_rgb * 0.55, shadow_rgb, has_shadow);
    let spec_rgb = mix(rim_rgb, vec3<f32>(0.90, 0.98, 1.0), 0.62);

    // --- style == 2u: Sleek rounded frosted optical-glass pill / button ---
    // Inset 1.5px inside the quad so all 4 edges (especially the bottom border) render
    // full anti-aliased thickness with zero quad clipping and balanced optical rim weight.
    if style == 2u {
        let inset = 1.5;
        let iw = max(lw - inset * 2.0, 2.0);
        let ih = max(lh - inset * 2.0, 2.0);
        let r = clamp(notch, 2.5, min(iw, ih) * 0.45);
        let iq = q - vec2<f32>(inset);
        let sd = sd_round_box_local(iq, iw, ih, r);
        let inside = smoothstep(0.75, -0.60, sd);
        if inside <= 0.001 && sd > 7.5 {
            return vec4<f32>(0.0);
        }
        let v_grad = 1.0 - smoothstep(0.0, ih, iq.y);
        let bot_grad = smoothstep(ih * 0.40, ih, iq.y);
        let diag_u = in.uv.x * 0.72 + in.uv.y * 0.28;
        let glass_sweep = exp(-pow(diag_u - 0.30, 2.0) / 0.095) * (0.022 + 0.060 * elec);
        let top_catch = (1.0 - smoothstep(0.0, 2.6, iq.y)) * (0.032 + 0.095 * elec) * inside;
        let inner_edge = exp(min(sd, 0.0) * 0.34) * (0.052 + 0.042 * elec) * inside;
        let bot_bounce = bot_grad * exp(min(sd, 0.0) * 0.24) * (0.10 * elec) * inside;
        let fill_rgb = clamp(
            base_rgb * (0.94 + 0.16 * v_grad)
                + rim_rgb * (v_grad * (0.024 + 0.044 * elec) + inner_edge)
                + spec_rgb * (glass_sweep + top_catch)
                + shadow_col * bot_bounce,
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        let body_a = in.color.a * inside;
        let rim_line = smoothstep(1.18, 0.22, abs(sd));
        let top_spec = 1.0 - smoothstep(0.0, ih * 0.42, iq.y);
        let bot_spec = smoothstep(ih * 0.58, ih, iq.y);
        var rim_col = mix(rim_rgb, spec_rgb, top_spec * (0.28 + 0.20 * elec));
        if has_shadow {
            // Preserve full bottom border luminance — shift hue subtly without dimming the bottom rim.
            let bot_tint = max(shadow_col, rim_rgb * 0.84);
            rim_col = mix(rim_col, bot_tint, bot_spec * 0.42 * elec);
        }
        let rim_str = rim_line * (0.88 + 0.14 * top_spec) * rim_a;
        let glow_out = exp(-max(sd, 0.0) * mix(0.75, 0.48, elec)) * (1.0 - inside)
            * (0.08 + 0.16 * elec) * rim_a;
        let glow_col = mix(rim_rgb, shadow_col, clamp(bot_spec * 0.65 * elec + 0.15 * elec, 0.0, 1.0));
        let out_rgb = fill_rgb * body_a + rim_col * rim_str + glow_col * glow_out;
        let out_a = clamp(max(body_a, rim_str) + glow_out, 0.0, 1.0);
        return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
    }

    // --- style == 3u: Integrated Chat-Box Top-Left Sci-Fi Dock Tab ---
    // Sharp 45° right-beveled optical trapezoid fused flush onto `comp_top` (open bottom
    // weld so it never double-borders against the chat box's hairline).
    if style == 3u {
        let bevel = clamp(notch, 6.0, min(lh * 0.96, lw * 0.36));
        let d_l = 0.75 - q.x;
        let d_t = 0.75 - q.y;
        let d_b = q.y - lh;
        let seg = vec2<f32>(max(bevel - 0.75, 1.0), max(lh - 0.75, 1.0));
        let r_norm = normalize(vec2<f32>(seg.y, -seg.x));
        let d_r = dot(q - vec2<f32>(lw - bevel, 0.75), r_norm);
        let open_sd = max(max(d_l, d_t), d_r);
        let sd = max(open_sd, d_b);
        let inside = smoothstep(0.65, -0.55, sd);
        if inside <= 0.001 && sd > 6.5 {
            return vec4<f32>(0.0);
        }
        let accent_rgb = select(rim_rgb, shadow_rgb, has_shadow);
        let v_grad = 1.0 - smoothstep(0.0, lh, q.y);
        let diag_u = in.uv.x * 0.74 + in.uv.y * 0.26;
        let glass_sweep = exp(-pow(diag_u - 0.26, 2.0) / 0.10) * (0.020 + 0.042 * elec);
        let top_catch = (1.0 - smoothstep(0.0, 2.4, q.y)) * (0.045 + 0.075 * elec) * inside;
        let left_whisper = exp(-max(q.x - 1.0, 0.0) / 16.0) * (0.048 + 0.036 * elec) * inside;
        let base_weld = smoothstep(lh - 4.0, lh, q.y) * 0.14 * inside;
        let fill_rgb = clamp(
            base_rgb * (0.94 + 0.14 * v_grad - base_weld)
                + rim_rgb * (v_grad * 0.024)
                + accent_rgb * left_whisper
                + spec_rgb * (glass_sweep + top_catch),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        let body_a = in.color.a * inside;

        // Crisp single 0.95px sci-fi optical hairline along left, top, and 45° right shoulder.
        let bot_mask = smoothstep(0.95, -0.35, d_b);
        let rim_line = smoothstep(1.05, 0.20, abs(open_sd)) * bot_mask;
        let left_w = smoothstep(2.6, 0.4, abs(d_l));
        let bevel_w = smoothstep(2.6, 0.4, abs(d_r));
        let top_w = smoothstep(2.2, 0.4, abs(d_t));
        var rim_col = mix(rim_rgb, spec_rgb, top_w * (0.28 + 0.18 * elec));
        rim_col = mix(rim_col, accent_rgb, clamp(left_w * 0.62 + bevel_w * 0.46, 0.0, 0.72));
        let rim_str = rim_line * (0.76 + 0.20 * max(top_w, max(left_w, bevel_w))) * rim_a;

        // Tiny precision 45° weld glint right where the bevel foot meets `comp_top` (poised, zero bloom).
        let foot_d = length(q - vec2<f32>(lw - 0.75, lh - 0.75));
        let foot_pip = smoothstep(2.2, 0.5, foot_d) * 0.34 * rim_a;

        let glow_out = exp(-max(open_sd, 0.0) * 0.72) * (1.0 - inside) * bot_mask
            * (0.055 + 0.095 * elec) * rim_a;
        let out_rgb = fill_rgb * body_a + rim_col * rim_str + accent_rgb * (glow_out + foot_pip);
        let out_a = clamp(max(body_a, max(rim_str, foot_pip)) + glow_out, 0.0, 1.0);
        return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
    }

    // --- style == 4u: Upward-Expanding Sci-Fi Action Drawer ---
    // Razor-thin single-hairline 45°-chamfered smoked-glass housing expanding smoothly
    // upward out of the docked top-left tab.
    if style == 4u {
        let tr = clamp(notch, 4.0, min(lw * 0.25, lh * 0.46));
        let br = min(tr * 0.52, lh * 0.28);
        let d_l = 0.75 - q.x;
        let d_t = 0.75 - q.y;
        let d_r = q.x - (lw - 0.75);
        let d_b = q.y - (lh - 0.75);
        let d_tr = ((q.x - (lw - tr)) - (q.y - 0.75)) * 0.70710678;
        let d_br = ((q.x - (lw - br)) + (q.y - (lh - 0.75))) * 0.70710678;
        let sd = max(max(max(d_l, d_t), max(d_r, d_b)), max(d_tr, d_br));
        let inside = smoothstep(0.65, -0.55, sd);
        if inside <= 0.001 && sd > 9.5 {
            return vec4<f32>(0.0);
        }
        let accent_rgb = select(rim_rgb, shadow_rgb, has_shadow);
        let v_grad = 1.0 - smoothstep(0.0, lh, q.y);
        let diag_u = in.uv.x * 0.64 + in.uv.y * 0.36;
        let glass_sweep = exp(-pow(diag_u - 0.24, 2.0) / 0.12) * (0.016 + 0.044 * elec);
        let top_catch = (1.0 - smoothstep(0.0, 2.4, q.y)) * (0.040 + 0.070 * elec) * inside;
        let left_whisper = exp(-max(q.x - 1.0, 0.0) / 18.0) * (0.032 + 0.024 * elec) * inside;
        let edge_refract = exp(min(sd, 0.0) * 0.22) * (0.028 + 0.030 * elec) * inside;
        let fill_rgb = clamp(
            base_rgb * (0.96 + 0.08 * v_grad)
                + rim_rgb * (v_grad * 0.018 + edge_refract)
                + accent_rgb * left_whisper
                + spec_rgb * (glass_sweep + top_catch),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        let body_a = in.color.a * inside;

        // Crisp single 0.95px sci-fi optical border (zero double-bezel bulk!).
        let rim_line = smoothstep(1.05, 0.20, abs(sd));
        let left_w = smoothstep(2.4, 0.4, abs(d_l));
        let chamf_w = smoothstep(2.6, 0.4, abs(d_tr));
        let top_w = smoothstep(2.4, 0.4, abs(d_t));
        var rim_col = mix(rim_rgb, spec_rgb, top_w * (0.30 + 0.22 * elec));
        rim_col = mix(rim_col, accent_rgb, clamp(left_w * 0.56 + chamf_w * 0.58, 0.0, 0.72));
        let rim_str = rim_line * (0.74 + 0.24 * max(top_w, chamf_w)) * rim_a;

        // Subtle recessed drop shadow + quiet theme edge aura so the drawer floats cleanly above transcript.
        let shadow_a = smoothstep(7.5, 0.0, sd) * (1.0 - inside) * 0.36 * in.color.a;
        let glow_out = exp(-max(sd, 0.0) * mix(0.65, 0.36, elec)) * (1.0 - inside)
            * (0.045 + 0.105 * elec) * rim_a;
        let out_rgb = fill_rgb * body_a + rim_col * rim_str + accent_rgb * glow_out;
        let out_a = clamp(max(body_a, rim_str) + (shadow_a + glow_out) * (1.0 - inside), 0.0, 1.0);
        return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
    }

    // --- style == 5u: Right-Edge Vertical Circuit Output Rail ---
    // Razor-thin single-hairline smoked-glass vertical dock fused flush against the
    // right outer edge of the window (open right wall, 45° top-left & bottom-left chamfers).
    if style == 5u {
        let ch = clamp(notch, 6.0, min(lw * 0.42, lh * 0.16));
        let d_l = 0.75 - q.x;
        let d_t = 0.75 - q.y;
        let d_b = q.y - (lh - 0.75);
        let d_r = q.x - lw;
        let d_tl = ((0.75 - q.x) + (0.75 - q.y) + ch) * 0.70710678;
        let d_bl = ((0.75 - q.x) + (q.y - (lh - 0.75)) + ch) * 0.70710678;
        let open_sd = max(max(max(d_l, d_t), d_b), max(d_tl, d_bl));
        let sd = max(open_sd, d_r);
        let inside = smoothstep(0.65, -0.55, sd);
        if inside <= 0.001 && sd > 7.5 {
            return vec4<f32>(0.0);
        }
        let accent_rgb = select(rim_rgb, shadow_rgb, has_shadow);
        let v_grad = 1.0 - smoothstep(0.0, lh, q.y);
        let diag_u = in.uv.x * 0.42 + in.uv.y * 0.58;
        let glass_sweep = exp(-pow(diag_u - 0.28, 2.0) / 0.14) * (0.015 + 0.042 * elec);
        let left_catch = exp(-max(q.x - 1.0, 0.0) / 14.0) * (0.036 + 0.030 * elec) * inside;
        let right_weld = smoothstep(lw - 6.0, lw, q.x) * 0.12 * inside;
        let fill_rgb = clamp(
            base_rgb * (0.95 + 0.08 * v_grad - right_weld)
                + rim_rgb * (v_grad * 0.018)
                + accent_rgb * left_catch
                + spec_rgb * glass_sweep,
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        let body_a = in.color.a * inside;

        let right_mask = smoothstep(0.95, -0.35, d_r);
        let rim_line = smoothstep(1.05, 0.20, abs(open_sd)) * right_mask;
        let chamf_w = max(smoothstep(2.6, 0.4, abs(d_tl)), smoothstep(2.6, 0.4, abs(d_bl)));
        let left_w = smoothstep(2.2, 0.4, abs(d_l));
        var rim_col = mix(rim_rgb, spec_rgb, chamf_w * (0.34 + 0.22 * elec));
        rim_col = mix(rim_col, accent_rgb, clamp(left_w * 0.40 + chamf_w * 0.46, 0.0, 0.65));
        let rim_str = rim_line * (0.70 + 0.24 * chamf_w) * rim_a;

        // Subtle mid-rail precision divider notch separating categories 1-4 and 5-8.
        let mid_y = lh * 0.5;
        let mid_line = smoothstep(0.95, 0.20, abs(q.y - mid_y))
            * smoothstep(4.0, 12.0, q.x)
            * smoothstep(lw - 2.0, lw - 10.0, q.x)
            * inside
            * 0.24
            * rim_a;

        let shadow_a = smoothstep(6.5, 0.0, open_sd) * (1.0 - inside) * right_mask * 0.30 * in.color.a;
        let glow_out = exp(-max(open_sd, 0.0) * 0.62) * (1.0 - inside) * right_mask
            * (0.04 + 0.09 * elec) * rim_a;
        let out_rgb = fill_rgb * body_a + rim_col * (rim_str + mid_line) + accent_rgb * glow_out;
        let out_a = clamp(max(body_a, rim_str) + (shadow_a + glow_out) * (1.0 - inside), 0.0, 1.0);
        return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
    }

    let mask_bits = select(0u, 3u, style == 0u && notch > 0.5);
    let corner_r = select(9.0, 10.0, style == 0u);
    var sd = card_notch_sdf(q, lw, lh, notch, mask_bits, corner_r);

    // Concept D (`style == 1u`): machined subtle side recessed grip reliefs on both left
    // and right middle bezel walls (between MODEL and INTELLIGENCE ports).
    if style == 1u && lw > 180.0 && lh > 220.0 {
        let l_mid_top = lh * 0.36;
        let l_mid_bot = lh * 0.70;
        if q.x < 16.0 && q.y > l_mid_top - 10.0 && q.y < l_mid_bot + 10.0 {
            let inset_d = 3.2 - q.x;
            let cap_top = (q.y - l_mid_top) * 0.70710678 + (3.2 - q.x) * 0.70710678;
            let cap_bot = (l_mid_bot - q.y) * 0.70710678 + (3.2 - q.x) * 0.70710678;
            let cut_l = smin_fillet(inset_d, smin_fillet(cap_top, cap_bot, 2.0), 2.0);
            sd = smax_fillet(sd, cut_l, 2.2);
        }
        let r_mid_top = lh * 0.34;
        let r_mid_bot = lh * 0.68;
        if q.x > lw - 16.0 && q.y > r_mid_top - 10.0 && q.y < r_mid_bot + 10.0 {
            let rx_in = q.x - (lw - 3.0);
            let cap_top = (q.y - r_mid_top) * 0.70710678 + rx_in * 0.70710678;
            let cap_bot = (r_mid_bot - q.y) * 0.70710678 + rx_in * 0.70710678;
            let cut_r = smin_fillet(rx_in, smin_fillet(cap_top, cap_bot, 2.0), 2.0);
            sd = smax_fillet(sd, cut_r, 2.2);
        }
    }

    // Anti-aliased housing fill mask (extended outer margin for colored electric shadow bloom)
    let inside = smoothstep(0.85, -0.75, sd);
    let max_halo_px = mix(8.0, 15.0, elec);
    if inside <= 0.001 && sd > max_halo_px {
        return vec4<f32>(0.0);
    }

    // Lush smoked optical-glass depth + `frost-glass.css` directional 135° reflection sweep
    // and dual-pole electric internal refraction (cool cyan top catchlight / violet bottom bounce).
    let top_sheen = (1.0 - smoothstep(0.0, lh * 0.30, q.y)) * (0.036 + 0.056 * elec);
    let top_lip = (1.0 - smoothstep(0.0, 2.6, q.y)) * (0.10 * elec) * inside;
    let diag_band = in.uv.x * 0.62 + in.uv.y * 0.38;
    let diag_sheen = exp(-pow(diag_band - 0.24, 2.0) / 0.12) * (0.018 + 0.072 * elec);
    let diag_glint = exp(-pow(diag_band - 0.14, 2.0) / 0.010) * (0.052 * elec) * (1.0 - smoothstep(0.0, lh * 0.55, q.y));
    let edge_refract = exp(min(sd, 0.0) * 0.14) * (0.055 + 0.042 * elec) * inside;
    let bot_bias = 1.0 - smoothstep(0.0, lh * 0.42, lh - q.y);
    let bot_refract = exp(min(sd, 0.0) * 0.09) * bot_bias * (0.14 * elec) * inside;
    let grain = (ice_hash(floor(in.position.xy * 0.5)) - 0.5) * 0.005;

    // Physical double-channel machined bevel collar (`-inner_off < sd < 0`):
    // bright subtle anodized collar lip near outer rim dipping into a dark recessed shadow groove!
    let inner_off = select(6.0, 8.0, style == 0u);
    let in_bevel = smoothstep(0.4, -0.8, sd) * smoothstep(-inner_off - 0.8, -inner_off + 0.6, sd);
    let bevel_t = clamp(-sd / inner_off, 0.0, 1.0); // 0 at outer rim, 1 at inner rim
    let bevel_lip = (1.0 - smoothstep(0.0, 0.52, bevel_t)) * (0.082 + 0.062 * elec) * in_bevel;
    let bevel_trough = smoothstep(0.45, 0.88, bevel_t) * (1.0 - smoothstep(0.88, 1.0, bevel_t)) * 0.52 * in_bevel;
    let bevel_col = mix(rim_rgb, shadow_col, bot_bias * 0.72 * elec);

    var body_rgb = base_rgb * (1.0 - bevel_trough * 0.65)
        + rim_rgb * (top_sheen + edge_refract)
        + spec_rgb * (diag_sheen + diag_glint + top_lip)
        + bevel_col * bevel_lip
        + shadow_col * bot_refract
        + vec3<f32>(grain);
    body_rgb = clamp(body_rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let body_a = in.color.a * inside;

    // 1. Crisp machined anodized outer bevel rim (dual-pole `frost-glass.css` highlight -> shadow)
    let outer_rim = smoothstep(1.55, 0.35, abs(sd));
    let top_bias = 1.0 - smoothstep(0.0, notch + 26.0, q.y);
    var outer_col = mix(rim_rgb, spec_rgb, top_bias * (0.52 + 0.28 * elec) + 0.14);
    if has_shadow {
        outer_col = mix(outer_col, shadow_col, bot_bias * 0.76 * elec);
    }
    let outer_strength = outer_rim * (0.64 + 0.34 * top_bias + 0.12 * bot_bias * elec) * rim_a;

    // 2. Parallel inner recessed etched channel wall following the exact filleted stepped-notch silhouette
    let inner_rim = smoothstep(1.15, 0.25, abs(sd + inner_off)) * inside;
    let inner_col = mix(rim_rgb, shadow_col, bot_bias * 0.65 * elec);
    let inner_strength = inner_rim * select(0.32, 0.44, style == 0u) * rim_a;

    // 3. Concept B: 4 hollow circular PCB mounting via sockets seated inside the 4 corner pockets
    var via_glow = 0.0;
    var via_bore = 0.0;
    if style == 0u && lw > 120.0 && lh > 80.0 {
        let p_in = 14.5;
        let corners = array<vec2<f32>, 4>(
            vec2<f32>(p_in, p_in),
            vec2<f32>(lw - p_in, notch + p_in),
            vec2<f32>(p_in, lh - notch - p_in),
            vec2<f32>(lw - p_in, lh - p_in),
        );
        for (var i = 0u; i < 4u; i = i + 1u) {
            let d_v = length(q - corners[i]);
            // Dark recessed socket bore inside the metallic ring (authentic Concept B screw/via boss!)
            let bore = smoothstep(2.9, 1.8, d_v);
            let ring = smoothstep(1.15, 0.25, abs(d_v - 3.6)) * 0.78;
            let outer_halo = exp(-pow(d_v - 3.6, 2.0) / 4.2) * 0.20;
            via_bore = max(via_bore, bore);
            via_glow = max(via_glow, ring + outer_halo);
        }
    }

    // 4. Concept D: right-rail precision micrometer calibration ticks & dots inside the recessed bevel
    if style == 1u && lw > 140.0 && lh > 160.0 {
        let rx = lw - 5.2;
        let rail_x = abs(q.x - rx);
        if rail_x < 2.6 {
            let in_span = step(lh * 0.36, q.y) * step(q.y, lh * 0.66);
            let gy = fract((q.y - 24.0) / 9.0) * 9.0 - 4.5;
            let major = step(0.5, fract(floor((q.y - 24.0) / 9.0) / 3.0 + 0.1));
            let dash_h = mix(2.4, 0.85, major);
            let d_tick = length(vec2<f32>(rail_x, max(abs(gy) - dash_h, 0.0)));
            let pip = smoothstep(1.25, 0.30, d_tick) * mix(0.68, 0.42, major) * in_span;
            via_glow = max(via_glow, pip);
        }
    }

    // Soft outer dark shadow + `frost-glass.css` colored electric cast-shadow aura
    let shadow_a = smoothstep(mix(7.5, 13.0, elec), 0.0, sd) * (1.0 - inside) * 0.44 * in.color.a;
    let aura_falloff = mix(0.34, 0.17, elec);
    let aura = exp(-max(sd, 0.0) * aura_falloff) * (1.0 - inside)
        * (0.11 + 0.24 * elec * (0.35 + 0.65 * bot_bias)) * rim_a;
    let aura_col = mix(rim_rgb, shadow_col, clamp((0.35 + 0.65 * bot_bias) * elec, 0.0, 1.0));

    // Punch dark bore holes into the body right inside the 4 mounting via sockets
    let bore_body = body_rgb * (1.0 - via_bore * 0.85);
    let line_rgb = outer_col * outer_strength
        + inner_col * inner_strength
        + spec_rgb * via_glow * rim_a
        + aura_col * aura;
    let out_rgb = bore_body * body_a + line_rgb;
    let out_a = clamp(
        max(body_a, max(outer_strength, max(inner_strength, via_glow * rim_a)))
            + (shadow_a + aura) * (1.0 - inside),
        0.0,
        1.0,
    );
    return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
}

@fragment
fn fs_main(arriving: Varyings) -> @location(0) vec4<f32> {
    var in = arriving;
    in.uv = arriving.uv / arriving.q;
    if in.kind == 11u {
        let noise = fract(sin(dot(floor(in.uv * vec2<f32>(900.0, 1400.0)),
            vec2<f32>(12.9898, 78.233))) * 43758.5453);
        let fibres = 0.985 + 0.015 * sin(in.uv.y * 3100.0 + sin(in.uv.x * 170.0) * 0.7);
        let edge = smoothstep(0.0, 0.035, min(in.uv.x, 1.0 - in.uv.x));
        let tone = (0.965 + noise * 0.045) * fibres * (0.90 + 0.10 * edge);
        return vec4<f32>(in.color.rgb * tone * in.color.a, in.color.a);
    }
    if in.kind == 12u {
        let size = vec2<f32>(textureDimensions(atlas));
        let c = textureSampleLevel(atlas, picture_sampler, in.uv / size, 0.0);
        return vec4<f32>(c.rgb * in.color.rgb * in.color.a, c.a * in.color.a);
    }
    if in.kind >= 16u && in.kind <= 22u {
        return solid_object(in);
    }
    if in.kind == 23u || in.kind == 24u {
        return stroke(in);
    }
    if in.kind == 25u {
        return frost_slab(in);
    }
    if in.kind == 26u {
        return glass_bar(in);
    }
    if in.kind >= 27u && in.kind <= 32u {
        return fantasia_line(in);
    }
    if in.kind == 33u {
        return glass_trace(in);
    }
    if in.kind >= 34u && in.kind <= 41u {
        return dotmax_rail(in);
    }
    if in.kind == 42u {
        return loop_bloom(in);
    }
    if in.kind == 43u {
        return sacred_lattice(in);
    }
    if in.kind == 44u {
        return chrono_arc(in);
    }
    if in.kind == 45u {
        return notched_frame(in);
    }
    if in.kind == 0u {
        return in.color;
    }
    if in.kind == 3u {
        let size = vec2<f32>(textureDimensions(atlas));
        let c = textureSampleLevel(atlas, picture_sampler, in.uv / size, 0.0);
        return c * in.color.a;
    }
    if in.kind == 4u {
        let size = vec2<f32>(textureDimensions(atlas));
        let c = textureSampleLevel(atlas, picture_sampler, in.uv / size, 0.0);
        return c * in.color.a;
    }
    if in.kind == 5u {
        let size = vec2<f32>(textureDimensions(atlas));
        let c = textureSampleLevel(atlas, picture_sampler, in.uv / size, 0.0);
        return vec4<f32>(c.rgb * c.a, c.a) * in.color.a;
    }
    let texel = textureLoad(atlas, vec2<i32>(floor(in.uv)), 0);
    if in.kind == 1u {
        return in.color * pow(texel.a, globals.text.x);
    }
    return texel * in.color.a;
}
