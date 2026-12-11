//! The stages' post pass on a real GPU (crates/gpu/src/post.rs): a light
//! blooms round itself and nowhere else, black stays black, the screen's own
//! marks come through untouched, the pixel art stays whole stage pixels,
//! a hit splits the colours, and off it draws exactly as it did before.
//! Skipped where there is no adapter.

use std::sync::{Arc, Mutex};

use angel_gpu::{Core, Draw, Frame, Instance, Stage};
use angel_stage::{Layer, LayerKind, Placement, Stand};

const STAGE: u32 = 0x00FA_57A4;
const SIZE: (u32, u32) = (96, 64);
const SCALE: u32 = 3;

struct Gpu {
    core: Core,
    device: wgpu::Device,
    errors: Arc<Mutex<Vec<String>>>,
}

fn gpu() -> Option<Gpu> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        ..Default::default()
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("post-test"),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()?;
    let errors = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&errors);
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| sink.lock().unwrap().push(error.to_string())));
    let core = Core::new(device.clone(), queue, wgpu::TextureFormat::Rgba8Unorm, 1.0);
    Some(Gpu { core, device, errors })
}

impl Gpu {
    fn shot(&mut self, layers: Vec<Layer>, impact: f32) -> Vec<u8> {
        let size = (SIZE.0 * SCALE, SIZE.1 * SCALE);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("post-test-target"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let stage = Stage { id: STAGE, size: SIZE, cols: size.0 as u16, rows: size.1 as u16, layers, scene: 1, enter: None, tilt: 0.0, props: None, impact };
        self.core.set_stage(STAGE, Some(stage));
        self.core.begin_frame();
        self.core.render_stages((1, 1), 0.0);
        let shown = Instance {
            rect: [0.0, 0.0, size.0 as f32, size.1 as f32],
            uv: [0.0, 0.0, size.0 as f32, size.1 as f32],
            color: [1.0; 4],
            kind: angel_gpu::PICTURE,
            ..bytemuck::Zeroable::zeroed()
        };
        let mut parts = vec![(Draw::Picture { id: STAGE, linear: false }, vec![shown])];
        let mut frame = Frame::default();
        frame.assemble_into(&mut parts, &mut Vec::new());
        self.core.draw(&view, size, wgpu::Color::BLACK, &frame, "post-test");
        self.core.read_back(&texture, size)
    }

    fn shot_native(&mut self, size: (u32, u32), layers: Vec<Layer>) -> Vec<u8> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("post-test-native-target"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let stage = Stage {
            id: STAGE,
            size,
            cols: size.0 as u16,
            rows: size.1 as u16,
            layers,
            scene: 1,
            enter: None,
            tilt: 0.0,
            props: None,
            impact: 0.0,
        };
        self.core.set_stage(STAGE, Some(stage));
        self.core.begin_frame();
        self.core.render_stages((1, 1), 0.0);
        let shown = Instance {
            rect: [0.0, 0.0, size.0 as f32, size.1 as f32],
            uv: [0.0, 0.0, size.0 as f32, size.1 as f32],
            color: [1.0; 4],
            kind: angel_gpu::PICTURE,
            ..bytemuck::Zeroable::zeroed()
        };
        let mut parts = vec![(Draw::Picture { id: STAGE, linear: false }, vec![shown])];
        let mut frame = Frame::default();
        frame.assemble_into(&mut parts, &mut Vec::new());
        self.core.draw(&view, size, wgpu::Color::BLACK, &frame, "post-test-native");
        self.core.read_back(&texture, size)
    }

    fn clean(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(5)) });
        let errors = self.errors.lock().unwrap();
        assert!(errors.is_empty(), "GPU errors: {errors:#?}");
    }
}

fn at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 * SCALE + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

fn solid(id: u64, rect: [f32; 4], rgba: [f32; 4]) -> Layer {
    Layer::new(id, 0, Placement::Pixels(rect), LayerKind::Solid(rgba))
}

fn room() -> Vec<Layer> {
    let mut light = Layer::new(4, 0, Placement::Pixels([4.0, 14.0, 36.0, 36.0]), LayerKind::Glow([1.0, 0.55, 0.2, 0.5]));
    light.additive = true;
    let mut mark = solid(9, [20.0, 2.0, 6.0, 3.0], [0.9, 0.75, 0.35, 1.0]);
    mark.stand = Stand::Screen;
    vec![
        solid(1, [8.0, 8.0, 80.0, 48.0], [0.12, 0.11, 0.13, 1.0]),
        solid(2, [20.0, 30.0, 4.0, 4.0], [1.0, 0.85, 0.55, 1.0]),
        solid(3, [70.0, 30.0, 4.0, 4.0], [0.95, 0.97, 1.0, 1.0]),
        light,
        mark,
    ]
}

fn ring(pixels: &[u8], (x, y): (u32, u32), r: u32) -> u32 {
    [(x - r, y), (x + r, y), (x, y - r), (x, y + r)].into_iter().map(|(x, y)| {
        let p = at(pixels, x, y);
        u32::from(p[0]) + u32::from(p[1])
    }).max().unwrap_or(0)
}

#[test]
fn a_light_blooms_round_itself_and_black_and_the_screen_stay_as_drawn() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    gpu.core.set_post(false);
    let plain = gpu.shot(room(), 0.0);
    gpu.core.set_post(true);
    assert!(gpu.core.post());
    let post = gpu.shot(room(), 0.0);
    for (x, y) in [(1, 1), (285, 190), (285, 100), (280, 12), (150, 189)] {
        assert_eq!(at(&post, x, y), [0, 0, 0, 255], "black at ({x}, {y})");
    }
    let flame = (22 * SCALE, 32 * SCALE);
    let near = 5 * SCALE;
    let (was, now) = (ring(&plain, flame, near), ring(&post, flame, near));
    println!("round the flame: {was} -> {now}");
    assert!(now > was + 6, "the flame blooms: {was} -> {now}");
    let steel = (72 * SCALE, 32 * SCALE);
    let (was, now) = (ring(&plain, steel, near), ring(&post, steel, near));
    println!("round the steel: {was} -> {now}");
    assert!(now <= was + 2, "paint in the dark is not a light: {was} -> {now}");
    let heart = at(&post, flame.0, flame.1);
    assert!(heart[2] < 235, "the flame keeps its colour: {heart:?}");
    for (x, y) in [(21 * SCALE, 3 * SCALE), (25 * SCALE + 2, 4 * SCALE + 2)] {
        assert_eq!(at(&post, x, y), at(&plain, x, y), "the screen's mark at ({x}, {y})");
    }
    gpu.clean();
}

#[test]
fn the_stage_s_own_changes_are_whole_stage_pixels() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    let layers = vec![solid(1, [0.0, 0.0, 96.0, 64.0], [0.3, 0.27, 0.24, 1.0])];
    gpu.core.set_post(true);
    let post = gpu.shot(layers.clone(), 0.0);
    let mut differ = 0;
    for by in 0..SIZE.1 {
        for bx in 0..SIZE.0 {
            let first = at(&post, bx * SCALE, by * SCALE);
            for k in 1..SCALE * SCALE {
                differ += usize::from(at(&post, bx * SCALE + k % SCALE, by * SCALE + k / SCALE) != first);
            }
        }
    }
    assert_eq!(differ, 0, "every stage pixel one colour");
    let (corner, middle) = (at(&post, 0, 0), at(&post, 144, 96));
    println!("corner {corner:?} middle {middle:?}");
    assert!(corner[0] < middle[0] && corner[0] > middle[0] / 2, "a vignette: {corner:?} against {middle:?}");
    gpu.clean();
}

#[test]
fn a_hit_splits_the_colours_by_whole_pixels_and_off_is_as_before() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    let layers = vec![solid(1, [80.0, 20.0, 4.0, 24.0], [1.0, 1.0, 1.0, 1.0])];
    gpu.core.set_post(true);
    let calm = gpu.shot(layers.clone(), 0.0);
    let hit = gpu.shot(layers.clone(), 1.0);
    let (y, inner, outer) = (32 * SCALE, 80 * SCALE - 1, 84 * SCALE);
    assert_eq!(at(&calm, outer, y), [0, 0, 0, 255], "calm, nothing past the bar");
    assert_eq!(at(&calm, inner, y), [0, 0, 0, 255], "nor short of it");
    let (out, ins) = (at(&hit, outer, y), at(&hit, inner, y));
    assert!(out[2] > 200 && out[0] == 0, "hit, its blue past its edge: {out:?}");
    assert!(ins[0] > 200 && ins[2] == 0, "and its red short of it: {ins:?}");
    gpu.core.set_post(false);
    let off = gpu.shot(layers.clone(), 1.0);
    assert_eq!(at(&off, outer, y), [0, 0, 0, 255]);
    assert_eq!(at(&off, inner + 1, y), [255, 255, 255, 255]);
    assert_eq!(off, gpu.shot(layers, 0.0), "the impact is the post pass's alone");
    gpu.clean();
}

#[test]
fn frost_slab_and_beveled_glass_bar_render_with_cyan_bevel_and_ice_depth() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    gpu.core.set_post(false);
    let layers = vec![
        Layer::new(
            1,
            -40,
            Placement::Pixels([0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32]),
            LayerKind::FrostSlab {
                color: [0.06, 0.08, 0.11, 1.0],
                frost: 0.45,
                depth: 0.40,
                focus: [0.5, 0.6],
            },
        ),
        Layer::new(
            2,
            -15,
            Placement::Pixels([0.0, 0.0, SIZE.0 as f32, 12.0]),
            LayerKind::GlassBar {
                color: [0.09, 0.13, 0.17, 0.95],
                specular: 0.90,
                sheen_x: 0.5,
                bevel_px: 1.5,
            },
        ),
    ];
    let pixels = gpu.shot(layers, 0.0);
    // Deep obsidian frost bed stays non-black (>= step 0) and cool-tinted.
    let bed = at(&pixels, 48 * SCALE, 44 * SCALE);
    assert!(bed[2] >= bed[0] && bed[2] >= 18 && bed[3] == 255, "ice bed: {bed:?}");
    // Lower chamfered bevel seam of the top glass bar catches a luminous cold-cyan specular highlight.
    let bar_mid = at(&pixels, 48 * SCALE, 6 * SCALE);
    let bar_seam = at(&pixels, 48 * SCALE, 11 * SCALE + 2);
    assert!(
        bar_seam[2] > bar_mid[2] + 30 && bar_seam[1] > bar_mid[1] + 20,
        "lower bevel seam should catch cyan specular highlight: seam={bar_seam:?} mid={bar_mid:?}"
    );
    gpu.clean();
}

#[test]
fn fantasia_line_all_six_states_taper_cleanly_with_distinct_palettes() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    gpu.core.set_post(false);
    let (w, h) = (960u32, 560u32);
    let col_w = w as f32 / 6.0;
    let y_top = 24.0f32;
    let line_h = 430.0f32;
    let quad_w = 136.0f32;

    let mut layers = vec![Layer::new(
        1,
        -40,
        Placement::Pixels([0.0, 0.0, w as f32, h as f32]),
        LayerKind::FrostSlab {
            color: [0.04, 0.06, 0.09, 1.0],
            frost: 0.35,
            depth: 0.35,
            focus: [0.5, 0.55],
        },
    )];

    for state in 0u8..6 {
        let cx = col_w * (f32::from(state) + 0.5);
        // Welded hairline conduit underneath each vertical Fantasia line.
        let conduit_len = 82.0f32;
        let conduit_cy = y_top + line_h + conduit_len * 0.5;
        let mut conduit = Layer::new(
            10 + u64::from(state),
            -10,
            Placement::Pixels([cx - conduit_len * 0.5, conduit_cy - 0.5, conduit_len, 1.0]),
            LayerKind::Stroke(angel_stage::Stroke {
                shape: angel_stage::StrokeShape::Line,
                color: [0.42, 0.74, 0.86, 0.24],
                width: 0.68,
                glow: 0.45,
            }),
        );
        conduit.angle = std::f32::consts::FRAC_PI_2;
        layers.push(conduit);

        let mut line = Layer::new(
            20 + u64::from(state),
            -8,
            Placement::Pixels([cx - quad_w * 0.5, y_top, quad_w, line_h]),
            LayerKind::FantasiaLine {
                state,
                color: [1.0, 1.0, 1.0, 1.0],
                phase: if state == 0 { 0.0 } else { 1.35 },
                energy: if state == 0 { 0.0 } else { 1.0 },
            },
        );
        line.additive = true;
        layers.push(line);
    }

    let pixels = gpu.shot_native((w, h), layers);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let luma = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);

    // Optional contact-sheet PNG dump for visual inspection side-by-side with concept art.
    if let Ok(path) = std::env::var("ANGEL_DUMP_FANTASIA_SHEET") {
        let img = image::RgbaImage::from_raw(w, h, pixels.clone()).expect("valid rgba buffer");
        img.save(&path).expect("save fantasia 6-state contact sheet");
    }

    // Verify all 6 states: active center energy >> tapered tail energy, zero hard edge clipping,
    // and distinct state palettes (Thinking=cyan, Building=amber-gold, Tension=coral-red).
    for state in 0u32..6 {
        let cx = ((state as f32 + 0.5) * col_w).round() as u32;
        let mid_max: u32 = ((cx - 30)..=(cx + 30))
            .flat_map(|x| (200..=280).step_by(4).map(move |y| luma(px(x, y))))
            .max()
            .unwrap_or(0);
        let tail_off_axis = luma(px(cx + 12, (y_top + 28.0) as u32));
        let bg_ref = luma(px(cx - 58, (y_top + 28.0) as u32));
        assert!(
            tail_off_axis <= bg_ref + 25,
            "state {state} top tail must taper tightly to thin hairline: off_axis={tail_off_axis} bg={bg_ref}"
        );
        if state > 0 {
            assert!(
                mid_max > bg_ref + 140,
                "state {state} active center must glow clearly: mid_max={mid_max} bg={bg_ref}"
            );
        }
    }
    // Unified cool-teal optical silk ribbon family: every state stays anchored in glacial teal,
    // with 1 complementary accent band when acting (Reading=sapphire-ice, Building=amber-gold,
    // Verified=seafoam-mint mirror helix with ZERO circular disc, Tension=muted coral-rose).
    let sum_rgb = |state: u32| -> (u32, u32, u32) {
        let cx = ((state as f32 + 0.5) * col_w).round() as u32;
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for x in (cx - 28)..=(cx + 28) {
            for y in (190..=290).step_by(2) {
                let p = px(x, y);
                r += u32::from(p[0]);
                g += u32::from(p[1]);
                b += u32::from(p[2]);
            }
        }
        (r, g, b)
    };
    let rest_rgb = sum_rgb(0);
    let excess = |s: u32| -> (u32, u32, u32) {
        let c = sum_rgb(s);
        (
            c.0.saturating_sub(rest_rgb.0),
            c.1.saturating_sub(rest_rgb.1),
            c.2.saturating_sub(rest_rgb.2),
        )
    };
    let think_ex = excess(1);
    let build_ex = excess(3);
    let verify_ex = excess(4);
    let tension_ex = excess(5);
    assert!(
        think_ex.2 > think_ex.0 && think_ex.1 > think_ex.0,
        "Thinking must stay cool glacial teal: {think_ex:?}"
    );
    assert!(
        build_ex.0 > think_ex.0 + 12_000 && build_ex.1 > build_ex.0 * 8 / 10 && build_ex.2 > 18_000,
        "Building must weave a warm amber-gold band through cool teal silk: build={build_ex:?} think={think_ex:?}"
    );
    assert!(
        verify_ex.1 > verify_ex.0 * 2 && verify_ex.2 > verify_ex.0 * 2,
        "Verified must weave seafoam-mint through cool teal silk (not yellow): {verify_ex:?}"
    );
    // Explicitly guarantee ZERO circular radial disc / sunburst off-axis on Verified (state 4).
    let verify_cx = ((4.5f32) * col_w).round() as u32;
    let verify_disc_probe = luma(px(verify_cx + 42, 240));
    let verify_bg = luma(px(verify_cx - 58, 240));
    assert!(
        verify_disc_probe <= verify_bg + 20,
        "Verified must remain a sleek vertical ribbon with zero circular radial disc: probe={verify_disc_probe} bg={verify_bg}"
    );
    assert!(
        tension_ex.0 > think_ex.0 + 8_000 && tension_ex.2 > 14_000,
        "Tension must weave a muted coral-rose band through cool teal silk: tension={tension_ex:?} think={think_ex:?}"
    );
    gpu.clean();
}

#[test]
fn glass_trace_ramps_brightness_and_pulse_cleanly_on_gpu() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    gpu.core.set_post(false);
    let (w, h) = (320u32, 120u32);
    let mut trace = Layer::new(
        1,
        -10,
        Placement::Pixels([20.0, 40.0, 280.0, 1.5]),
        LayerKind::GlassTrace {
            color: [0.46, 0.86, 1.0, 0.90],
            width: [1.4, 0.7],
            ramp: [1.5, 0.25],
            glow: 2.5,
            pulse: -1.0,
        },
    );
    trace.additive = true;
    let mut pulsed = Layer::new(
        2,
        -10,
        Placement::Pixels([20.0, 80.0, 280.0, 1.5]),
        LayerKind::GlassTrace {
            color: [0.46, 0.86, 1.0, 0.90],
            width: [0.9, 0.9],
            ramp: [0.45, 0.45],
            glow: 2.2,
            pulse: 0.72,
        },
    );
    pulsed.additive = true;
    let pixels = gpu.shot_native((w, h), vec![trace, pulsed]);
    let luma = |x: u32, y: u32| -> u32 {
        let i = ((y * w + x) * 4) as usize;
        u32::from(pixels[i]) + u32::from(pixels[i + 1]) + u32::from(pixels[i + 2])
    };
    let start_luma = luma(30, 41);
    let end_luma = luma(285, 41);
    assert!(
        start_luma > end_luma + 120,
        "GlassTrace must ramp smoothly from bright starting stance ({start_luma}) to quiet end ({end_luma})"
    );
    let pulse_head = luma(222, 81);
    let pre_pulse = luma(40, 81);
    assert!(
        pulse_head > pre_pulse + 120,
        "GlassTrace pulse must glow distinctly ahead of baseline trace: head={pulse_head} base={pre_pulse}"
    );
    gpu.clean();
}

#[test]
fn fantasia_line_energy_zero_matches_rest_and_crossfade_conserves_hairline() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    gpu.core.set_post(false);
    let (w, h) = (1000u32, 460u32);
    let y_top = 20.0f32;
    let line_h = 420.0f32;
    let quad_w = 140.0f32;

    // 1) Verify EVERY active state (1..=5) at energy = 0.0, base_w = 1.0 matches Rest bit-for-bit
    //    (within 1 LSB) so Rest <-> Active transitions have ZERO 1-frame pop!
    let render_single = |gpu: &mut Gpu, state: u8, energy: f32, base_w: f32| -> Vec<u8> {
        let mut line = Layer::new(
            2,
            -8,
            Placement::Pixels([100.0 - quad_w * 0.5, y_top, quad_w, line_h]),
            LayerKind::FantasiaLine {
                state,
                color: [1.0, base_w, 1.0, 1.0],
                phase: 1.7,
                energy,
            },
        );
        line.additive = true;
        gpu.shot_native(
            (200, h),
            vec![
                Layer::new(
                    1,
                    -40,
                    Placement::Pixels([0.0, 0.0, 200.0, h as f32]),
                    LayerKind::FrostSlab {
                        color: [0.04, 0.06, 0.09, 1.0],
                        frost: 0.25,
                        depth: 0.30,
                        focus: [0.5, 0.5],
                    },
                ),
                line,
            ],
        )
    };

    let bg_only = gpu.shot_native(
        (200, h),
        vec![Layer::new(
            1,
            -40,
            Placement::Pixels([0.0, 0.0, 200.0, h as f32]),
            LayerKind::FrostSlab {
                color: [0.04, 0.06, 0.09, 1.0],
                frost: 0.25,
                depth: 0.30,
                focus: [0.5, 0.5],
            },
        )],
    );
    let rest_ref = render_single(&mut gpu, 0, 0.0, 1.0);
    for state in 1u8..6 {
        let at_zero = render_single(&mut gpu, state, 0.0, 1.0);
        let max_diff = rest_ref
            .iter()
            .zip(at_zero.iter())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert!(
            max_diff <= 1,
            "state {state} at energy=0, base_w=1 must match Rest identically (max_diff={max_diff})"
        );
        let invisible = render_single(&mut gpu, state, 0.0, 0.0);
        let max_bg_diff = bg_only
            .iter()
            .zip(invisible.iter())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert!(
            max_bg_diff <= 1,
            "state {state} at energy=0, base_w=0 must emit pure zero (max_diff={max_bg_diff})"
        );
    }

    // 2) Render 5-step Thinking (state 1) -> Building (state 3) optical crossfade strip
    //    and verify tail hairline brightness stays constant while palette smoothly morphs.
    let col_w = w as f32 / 5.0;
    let mut layers = vec![Layer::new(
        1,
        -40,
        Placement::Pixels([0.0, 0.0, w as f32, h as f32]),
        LayerKind::FrostSlab {
            color: [0.04, 0.06, 0.09, 1.0],
            frost: 0.25,
            depth: 0.30,
            focus: [0.5, 0.5],
        },
    )];
    let mut next_id = 10u64;
    for (i, s) in [0.0f32, 0.25, 0.50, 0.75, 1.0].into_iter().enumerate() {
        let cx = col_w * (i as f32 + 0.5);
        if 1.0 - s > 0.001 {
            let mut out_l = Layer::new(
                next_id,
                -8,
                Placement::Pixels([cx - quad_w * 0.5, y_top, quad_w, line_h]),
                LayerKind::FantasiaLine {
                    state: 1,
                    color: [1.0, 1.0 - s, 1.0, 1.0],
                    phase: 1.4,
                    energy: 1.0 - s,
                },
            );
            out_l.additive = true;
            layers.push(out_l);
            next_id += 1;
        }
        if s > 0.001 {
            let mut in_l = Layer::new(
                next_id,
                -8,
                Placement::Pixels([cx - quad_w * 0.5, y_top, quad_w, line_h]),
                LayerKind::FantasiaLine {
                    state: 3,
                    color: [1.0, s, 1.0, 1.0],
                    phase: 1.4,
                    energy: s,
                },
            );
            in_l.additive = true;
            layers.push(in_l);
            next_id += 1;
        }
    }

    let pixels = gpu.shot_native((w, h), layers);
    if let Ok(path) = std::env::var("ANGEL_DUMP_FANTASIA_FADE_SHEET") {
        let img = image::RgbaImage::from_raw(w, h, pixels.clone()).expect("valid rgba buffer");
        img.save(&path).expect("save fantasia fade contact sheet");
    }

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let mut tail_lumas = Vec::new();
    for i in 0..5 {
        let cx = ((i as f32 + 0.5) * col_w).round() as u32;
        let peak = ((cx - 1)..=(cx + 1))
            .map(|x| {
                let p = px(x, (y_top + 26.0) as u32);
                u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
            })
            .max()
            .unwrap_or(0);
        tail_lumas.push(peak);
    }
    let end_min = tail_lumas[0].min(tail_lumas[4]);
    let end_max = tail_lumas[0].max(tail_lumas[4]);
    for (idx, &v) in tail_lumas.iter().enumerate() {
        assert!(
            v >= end_min.saturating_sub(14) && v <= end_max + 14,
            "crossfade tail frame {idx} must stay smoothly bounded without doubling or dipping: tail_lumas={tail_lumas:?}"
        );
    }

    let sum_rb = |col: usize| -> (u64, u64) {
        let cx = ((col as f32 + 0.5) * col_w).round() as u32;
        let (mut r, mut b) = (0u64, 0u64);
        for y in 180..=280 {
            for x in (cx - 28)..=(cx + 28) {
                let p = px(x, y);
                r += u64::from(p[0]);
                b += u64::from(p[2]);
            }
        }
        (r, b)
    };
    let (r0, b0) = sum_rb(0);
    let (r4, b4) = sum_rb(4);
    assert!(b0 > r0, "frame 0 (Thinking) should be cool glacial teal: r={r0} b={b0}");
    assert!(
        r4 > r0 + 12_000 && b4 > 25_000,
        "frame 4 (Building) should weave an amber-gold complement band through cool teal: frame0=({r0},{b0}) frame4=({r4},{b4})"
    );
    gpu.clean();
}

#[test]
fn dotmax_rail_and_loop_bloom_render_with_bayer_and_living_filaments() {
    let Some(mut gpu) = gpu() else {
        println!("no GPU adapter: skipped");
        return;
    };
    gpu.core.set_post(false);
    let (w, h) = (960u32, 620u32);
    let mut layers = vec![Layer::new(
        1,
        -40,
        Placement::Pixels([0.0, 0.0, w as f32, h as f32]),
        LayerKind::FrostSlab {
            color: [0.036, 0.056, 0.084, 1.0],
            frost: 0.35,
            depth: 0.30,
            focus: [0.5, 0.5],
        },
    )];

    // Top beveled GlassBar + seamless LoopBloom living border breakout directly underneath.
    layers.push(Layer::new(
        2,
        -15,
        Placement::Pixels([0.0, 0.0, w as f32, 42.0]),
        LayerKind::GlassBar {
            color: [0.064, 0.092, 0.128, 0.94],
            specular: 0.24,
            sheen_x: 0.5,
            bevel_px: 1.4,
        },
    ));
    layers.push(Layer::new(
        3,
        -12,
        Placement::Pixels([0.0, 40.0, w as f32, 82.0]),
        LayerKind::LoopBloom {
            color: [0.24, 0.80, 0.96, 0.96],
            accent: [0.96, 0.70, 0.30, 1.0],
            phase: 1.45,
            progress: 0.42,
            energy: 0.90,
        },
    ));
    // Second LoopBloom sample: completed seafoam-mint state.
    layers.push(Layer::new(
        4,
        -12,
        Placement::Pixels([0.0, 140.0, w as f32, 74.0]),
        LayerKind::LoopBloom {
            color: [0.22, 0.92, 0.70, 0.96],
            accent: [0.84, 0.98, 1.00, 1.0],
            phase: 2.1,
            progress: 1.0,
            energy: 0.62,
        },
    ));

    // All 8 DotmaxRail modes stacked cleanly with native 8x8 Bayer optical micro-dots.
    let palettes: [([f32; 4], [f32; 4], f32); 8] = [
        ([0.22, 0.72, 0.86, 0.78], [0.46, 0.90, 0.98, 1.0], 0.0),
        ([0.24, 0.82, 0.96, 0.92], [0.62, 0.95, 1.00, 1.0], 0.0),
        ([0.24, 0.80, 0.96, 0.95], [0.96, 0.72, 0.30, 1.0], 0.0),
        ([0.24, 0.82, 0.94, 0.94], [0.28, 0.94, 0.68, 1.0], 0.72),
        ([0.28, 0.78, 0.96, 0.92], [0.96, 0.76, 0.34, 1.0], 0.0),
        ([0.22, 0.92, 0.70, 0.96], [0.96, 0.84, 0.44, 1.0], 0.48),
        ([0.88, 0.36, 0.40, 0.92], [0.98, 0.66, 0.34, 1.0], 0.0),
        ([0.34, 0.64, 0.78, 0.62], [0.48, 0.82, 0.94, 1.0], 0.0),
    ];
    for (m, &(color, accent, progress)) in palettes.iter().enumerate() {
        layers.push(Layer::new(
            10 + m as u64,
            -7,
            Placement::Pixels([40.0, 240.0 + m as f32 * 44.0, w as f32 - 80.0, 26.0]),
            LayerKind::DotmaxRail {
                mode: m as u8,
                color,
                accent,
                phase: 1.65,
                intensity: 0.88,
                progress,
            },
        ));
    }

    let pixels = gpu.shot_native((w, h), layers);
    if let Ok(path) = std::env::var("ANGEL_DUMP_DOTMAX_LOOP_SHEET") {
        let img = image::RgbaImage::from_raw(w, h, pixels.clone()).expect("valid rgba buffer");
        img.save(&path).expect("save dotmax+loop contact sheet");
    }

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let bg = px(10, 226);
    let bg_luma = u32::from(bg[0]) + u32::from(bg[1]) + u32::from(bg[2]);

    // LoopBloom running band should clearly illuminate above the background obsidian slab.
    let bloom_peak: u32 = (120..840)
        .step_by(4)
        .flat_map(|x| (52..122).step_by(2).map(move |y| {
            let p = px(x, y);
            u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
        }))
        .max()
        .unwrap_or(0);
    assert!(
        bloom_peak > bg_luma + 160,
        "LoopBloom must render luminous sea-coral/ambient-fire filaments: peak={bloom_peak} bg={bg_luma}"
    );

    // Every DotmaxRail mode must emit crisp non-empty optical dots above the obsidian bed.
    for m in 0..8u32 {
        let y0 = 240 + m * 44;
        let rail_peak: u32 = (120..840)
            .step_by(2)
            .flat_map(|x| (y0..(y0 + 26)).map(move |y| {
                let p = px(x, y);
                u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
            }))
            .max()
            .unwrap_or(0);
        assert!(
            rail_peak > bg_luma + 45,
            "DotmaxRail mode {m} rendered blank: peak={rail_peak} bg={bg_luma}"
        );
    }
    gpu.clean();
}
