//! Full-window frozen-lake optical backdrop, borderless subsurface Orrery,
//! top beveled optical-glass header bar, and frameless vertical Fantasia living
//! line rendered at negative `z` (`z < 0`) behind terminal text in `angel-glass`.
//!
//! Architecture:
//! - `z = -40`: Full-bleed midnight obsidian frozen-lake glass slab (step 0–1
//!   per `docs/BRAND.md`, quiet dark under transcript and CoT for razor-sharp
//!   text readability).
//! - `z = -30`: Subsurface star nodes (`Core`, `READ`, `BUILD`, `VERIFY`, `NET`,
//!   `MEM` + live subagent graph nodes) with soft wide subsurface `Glow` halos,
//!   bright pinpoint cores, and glowing subsurface trace paths/pulses.
//! - `z = -20`: Translucent dark-ice frozen glass slab over the lower-right
//!   Orrery so subsurface lights bloom softly *through* the ice.
//! - `z = -15`: Top machined beveled optical-glass bar (edge-to-edge, Concept J)
//!   + center vertical divider seam + single `[ ◈ Model ▾ ]` glass button bevel.
//! - `z = -10`: Razor-thin 45°-chamfered etched silver-cyan glass PCB circuit
//!   traces on the top surface (composer right edge → divider → `Core`,
//!   `Core` → vertical Fantasia line, and Orrery constellation routes) catching
//!   gold/mint/cyan glints as pulses glide beneath them.
//! - `z = -8`: Frameless vertical Fantasia optical soundtrack wave beside CoT
//!   (all 6 states of Concept E, whisper-thin dormant hairline at idle).
//! - `z = -5`: Frosted dark-glass popover surface behind the expanded Concept I2
//!   Model/Intelligence/Formation menu when open.
//!
//! Idle discipline:
//! When settled at rest, publishes ONE static dormant frame (zero `breathe`,
//! zero `flicker`, zero `Particles`) and blocks on a `Condvar` — 0% idle CPU
//! wakeups. Only ticks at 30 fps while a turn, pulse, breakthrough bloom, or
//! live graph run is active.

use crate::agent::harness::{GraphNodePhase, GraphRunPhase, GraphSnapshot};
use crate::ui::behavior_state::{
    BehaviorSnapshot, FantasiaState, OrreryNode, PaneRects, RETURN_PULSE_SECS, ReturnPulse,
};
#[cfg(feature = "glass")]
use crate::ui::behavior_state::{MENU_CLOSE_SECS, MENU_OPEN_SECS, MenuGeometry};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

#[cfg(feature = "glass")]
const GROUP: u32 = 0x4F52_5259;

pub(crate) const MAX_NODES: usize = 42;

pub(crate) const MAX_EDGES: usize = 96;

pub(crate) const MAX_LAYERS: usize = 300;

pub(crate) const BACKDROP_MAX_LAYERS: usize = 640;

pub(crate) const TILT: f32 = -0.05;

const DEPTH_PER_PX: f32 = 0.0005;

#[cfg(feature = "glass")]
const FPS: f32 = 30.0;

#[cfg(feature = "glass")]
const REFRESH_SECS: f32 = 0.4;

/// Launch the negative-z optical backdrop & Orrery thread in `angel-glass`.
/// Enabled by default whenever Glass is active (opt-out via `ANGEL_GLASS_ORRERY=0`
/// or `ANGEL_BACKDROP=off`).
pub(crate) fn launch_if_requested() {
    #[cfg(feature = "glass")]
    {
        use std::sync::OnceLock;
        static LAUNCHED: OnceLock<()> = OnceLock::new();
        let disabled = std::env::var("ANGEL_GLASS_ORRERY")
            .is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false" | "no"))
            || !crate::ui::surfaces::BackdropMode::from_env().shows_side_column();
        if !disabled
            && LAUNCHED.set(()).is_ok()
            && let Some(host) = crate::ui::glass::host()
        {
            let host = host.clone();
            std::thread::Builder::new()
                .name("angel-orrery".into())
                .spawn(move || run(host))
                .ok();
        }
    }
}

#[cfg(feature = "glass")]
fn run(host: angel_glass::Host) {
    let started = Instant::now();
    let showcase_mode = ShowcaseMode::from_env();
    let mut graph = crate::agent::harness::current_graph_snapshot();
    let mut refreshed = Instant::now();
    let frame_step = Duration::from_secs_f32(1.0 / FPS);
    let mut last_gen = u64::MAX;
    let mut last_grid = (0u32, 0u32, 0u16, 0u16);
    let mut last_theme = crate::ui::hud::visual_theme();
    let mut was_animating = true;
    let mut director = FantasiaDirector::new(started);

    loop {
        let now = Instant::now();
        if refreshed.elapsed().as_secs_f32() >= REFRESH_SECS {
            graph = crate::agent::harness::current_graph_snapshot();
            refreshed = now;
        }
        let mut behavior = crate::ui::behavior_state::snapshot();
        let grid_info = host.grid_size();
        let grid_key = (
            grid_info.width_px,
            grid_info.height_px,
            grid_info.cols,
            grid_info.rows,
        );
        let graph_running = graph
            .as_ref()
            .is_some_and(|s| s.phase == GraphRunPhase::Running);
        let (raw_fantasia, raw_energy_cap, showcase_active) =
            if let Some(mode) = showcase_mode {
                let elapsed = now.saturating_duration_since(started).as_secs_f32();
                let (state, cap) = mode.apply(&mut behavior, elapsed, now);
                (state, cap, true)
            } else {
                let raw = behavior.effective_fantasia(now);
                let cap = fantasia_energy_cap(&behavior, raw, now);
                (raw, cap, false)
            };
        let visual = director.advance_with_behavior(raw_fantasia, raw_energy_cap, &behavior, now);
        let animating = showcase_active
            || behavior.is_animating(now)
            || graph_running
            || visual.is_animating();

        let theme = crate::ui::hud::visual_theme();
        if animating
            || was_animating
            || behavior.generation != last_gen
            || grid_key != last_grid
            || theme != last_theme
        {
            let t = visual.silk_time;
            let layers = backdrop_layers_with_visual(
                t,
                now,
                WindowMetrics::from_grid_size(grid_info),
                &behavior,
                graph.as_ref(),
                visual,
            );
            host.set_layer_group(GROUP, layers);
            last_gen = behavior.generation;
            last_grid = grid_key;
            last_theme = theme;
            was_animating = animating;
        }

        if animating {
            let high_fps = behavior.menu_open_animating(now).is_some()
                || behavior.menu_close_animating(now).is_some()
                || behavior.stage_open_animating(now).is_some()
                || behavior.stage_close_animating(now).is_some()
                || behavior.has_active_panel_pulses(now);
            let step = if high_fps {
                Duration::from_secs_f32(1.0 / 60.0)
            } else {
                frame_step
            };
            let _ = crate::ui::behavior_state::wait_for_change(last_gen, Some(step));
        } else {
            // Parked cleanly at rest: 0% CPU wakeups until resize, prompt submit, or state change.
            let _ = crate::ui::behavior_state::wait_for_change(last_gen, None);
        }
    }
}

/// Legacy floating overlay collision query used by Heartglass.
pub(crate) fn shown_panel(grid: Grid) -> Option<Panel> {
    std::env::var("ANGEL_GLASS_ORRERY")
        .is_ok_and(|v| v == "floating")
        .then(|| Panel::for_grid(grid))
        .flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Grid {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WindowMetrics {
    pub(crate) width_px: f32,
    pub(crate) height_px: f32,
    pub(crate) cols: u16,
    pub(crate) rows: u16,
    pub(crate) cell_w: f32,
    pub(crate) cell_h: f32,
    pub(crate) origin_x: f32,
    pub(crate) origin_y: f32,
}

impl WindowMetrics {
    #[cfg(feature = "glass")]
    pub(crate) fn from_grid_size(g: angel_glass::GridSize) -> Self {
        Self::new(
            g.width_px as f32,
            g.height_px as f32,
            g.cols,
            g.rows,
            g.cell_width.max(1) as f32,
            g.cell_height.max(1) as f32,
        )
    }

    pub(crate) fn new(
        width_px: f32,
        height_px: f32,
        cols: u16,
        rows: u16,
        cell_w: f32,
        cell_h: f32,
    ) -> Self {
        let origin_x = ((width_px - f32::from(cols) * cell_w) * 0.5)
            .max(0.0)
            .floor();
        let origin_y = ((height_px - f32::from(rows) * cell_h) * 0.5)
            .max(0.0)
            .floor();
        Self {
            width_px,
            height_px,
            cols,
            rows,
            cell_w,
            cell_h,
            origin_x,
            origin_y,
        }
    }

    pub(crate) fn rect_px(self, r: Rect) -> [f32; 4] {
        [
            self.origin_x + f32::from(r.x) * self.cell_w,
            self.origin_y + f32::from(r.y) * self.cell_h,
            f32::from(r.width) * self.cell_w,
            f32::from(r.height) * self.cell_h,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Panel {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

const CELL: (f32, f32) = (12.0, 25.0);

impl Panel {
    pub(crate) fn for_grid(grid: Grid) -> Option<Self> {
        let (cols, rows) = (grid.width as f32 / CELL.0, grid.height as f32 / CELL.1);
        if cols < 46.0 || rows < 22.0 {
            return None;
        }
        let w = (cols * 0.40).min(38.0) * CELL.0;
        let h = (rows * 0.34).min(17.0) * CELL.1;
        Some(Self {
            x: grid.width as f32 - w - 2.0 * CELL.0,
            y: 4.4 * CELL.1,
            w,
            h,
        })
    }

    pub(crate) fn content(self) -> Self {
        Self {
            x: self.x + 34.0,
            y: self.y + 64.0,
            w: (self.w - 68.0).max(40.0),
            h: (self.h - 108.0).max(40.0),
        }
    }

    pub(crate) fn centre(self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }

    #[allow(dead_code)]
    fn contains(self, p: [f32; 2], slack: f32) -> bool {
        p[0] >= self.x - slack
            && p[0] <= self.x + self.w + slack
            && p[1] >= self.y - slack
            && p[1] <= self.y + self.h + slack
    }
}

pub(crate) fn phase_color(phase: GraphNodePhase) -> [f32; 4] {
    match phase {
        GraphNodePhase::Pending => [0.22, 0.42, 0.66, 1.0],
        GraphNodePhase::Running => [1.0, 0.78, 0.34, 1.0],
        GraphNodePhase::Done => [0.20, 0.95, 0.72, 1.0],
        GraphNodePhase::Failed => [1.0, 0.24, 0.28, 1.0],
        GraphNodePhase::Skipped => [0.42, 0.47, 0.52, 1.0],
    }
}

/// Brand-calibrated accent color (straight RGB) for each Orrery subsurface node,
/// harmonized live with the active `VisualTheme`.
pub(crate) fn orrery_node_rgb(node: OrreryNode) -> [f32; 3] {
    let pal = crate::ui::hud::visual_theme().palette();
    match node {
        OrreryNode::Core => pal.orrery_core,
        OrreryNode::Read => pal.orrery_read,
        OrreryNode::Build => pal.orrery_build,
        OrreryNode::Verify => pal.orrery_verify,
        OrreryNode::Net => pal.orrery_net,
        OrreryNode::Mem => pal.orrery_mem,
    }
}

/// Route a 45°-chamfered etched PCB trace from `a` to `b` (horizontal → 45° diagonal → horizontal/vertical).
pub(crate) fn chamfer_45(a: [f32; 2], b: [f32; 2]) -> Vec<[f32; 2]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let adx = dx.abs();
    let ady = dy.abs();
    if adx < 1.0 || ady < 1.0 || (adx - ady).abs() < 1.5 {
        return vec![a, b];
    }
    if adx > ady {
        let lead = (adx - ady) * 0.48;
        let sx = dx.signum();
        let p1 = [a[0] + sx * lead, a[1]];
        let p2 = [p1[0] + sx * ady, b[1]];
        vec![a, p1, p2, b]
    } else {
        let lead = (ady - adx) * 0.48;
        let sy = dy.signum();
        let p1 = [a[0], a[1] + sy * lead];
        let p2 = [b[0], p1[1] + sy * adx];
        vec![a, p1, p2, b]
    }
}

/// Sample a point at normalized progress `k` in `[0.0, 1.0]` along a polyline.
pub(crate) fn polyline_point_at(points: &[[f32; 2]], k: f32) -> [f32; 2] {
    if points.is_empty() {
        return [0.0, 0.0];
    }
    if points.len() == 1 {
        return points[0];
    }
    let k = k.clamp(0.0, 1.0);
    let mut total = 0.0f32;
    for w in points.windows(2) {
        total += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
    }
    if total <= 1e-4 {
        return points[0];
    }
    let mut target = k * total;
    for w in points.windows(2) {
        let seg = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if target <= seg || seg <= 1e-4 {
            let frac = if seg <= 1e-4 { 0.0 } else { target / seg };
            return pulse_at(w[0], w[1], frac);
        }
        target -= seg;
    }
    *points.last().unwrap()
}

/// Compute horizontal displacement in `[-1.0, 1.0]` for the vertical Fantasia living line
/// at normalized height `u` in `[0.0, 1.0]` (0 = top, 1 = bottom).
/// Uses a silky Gaussian-bell envelope so both tails melt into a straight vertical hairline.
pub(crate) fn fantasia_displacement(
    state: FantasiaState,
    u: f32,
    t: f32,
    strand: usize,
    bloom_decay: f32,
) -> f32 {
    let pi = std::f32::consts::PI;
    let h = (1.0 - u).clamp(0.0, 1.0);
    let hb = h.powf(0.86);
    let c = (h - 0.44) * 1.65;
    let env = (-c * c * 1.95).exp() * (pi * u).sin().max(0.0).powf(1.15);
    let s = strand as f32;
    match state {
        FantasiaState::Rest => 0.0,
        FantasiaState::Thinking => {
            // Hypnotic rising liquid-silk flame with fluid curl advection from initial point (`h=0 -> 1`).
            let curl = 0.085 * (hb * pi * 2.1 - t * 1.45 + s * 1.42).sin()
                + 0.040 * (hb * pi * 3.4 - t * 2.28 - s * 0.95).cos();
            let hw = hb + curl;
            let speed = 2.05 + s * 0.28;
            let f1 = 2.40 + s * 0.42;
            let wave = (hw * pi * f1 - t * speed + s * 1.31).sin() * 0.66
                + (hw * pi * (f1 * 1.618) - t * (speed * 1.42) + s * 2.47).sin() * 0.34;
            let amp = match strand {
                0 => 0.88,
                1 => 0.58,
                _ => 0.36,
            };
            env * amp * wave
        }
        FantasiaState::Reading => {
            // Fluid rising braided silk helix ascending from initial point.
            let curl = 0.068 * (hb * pi * 2.3 - t * 1.60 + s * 1.15).sin();
            let hw = hb + curl;
            let helix = (hw * pi * 2.85 - t * 2.15 + s * std::f32::consts::FRAC_PI_2).sin();
            let over = (hw * pi * 4.60 - t * 3.10 - s * 0.85).sin() * 0.22;
            let amp = 0.82 - s * 0.16;
            env * amp * (helix * 0.78 + over)
        }
        FantasiaState::Building => {
            // Convective amber-gold flame tongues rising upward away from Core.
            let curl = 0.105 * (hb * pi * 2.5 - t * 2.25 + s * 1.52).sin();
            let hw = hb + curl;
            let speed = 2.85 + s * 0.36;
            let f1 = 3.25 + s * 0.62;
            let wave = (hw * pi * f1 - t * speed + s * 1.55).sin() * 0.68
                + (hw * pi * (f1 * 1.618) - t * (speed * 1.38) + s * 2.20).sin() * 0.32;
            let amp = if strand == 0 { 0.92 } else { 0.56 };
            env * amp * wave
        }
        FantasiaState::Verified => {
            // Serene rising twin-helix harmonic bloom tapering cleanly back to stillness.
            let taper = (1.0 - bloom_decay * 0.85).clamp(0.12, 1.0);
            let sym = if strand % 2 == 0 { 1.0 } else { -1.0 };
            let curl = 0.075 * (hb * pi * 2.0 - t * 1.25 + s).sin();
            let hw = hb + curl;
            let chord = (hw * pi * 2.6 - t * 1.65).sin() * 0.68
                + (hw * pi * 4.1 - t * 2.35 + s).sin() * 0.32;
            env * taper * sym * chord * (0.88 - s * 0.16)
        }
        FantasiaState::Tension => {
            // Fast-rising coral-amber plasma ripples climbing upward away from Core.
            let hf1 = (hb * pi * 14.0 - t * 9.5 + s * 1.1).sin();
            let hf2 = (hb * pi * 9.0 - t * 7.2).cos();
            let amp = if strand == 0 { 0.85 } else { 0.52 };
            env * amp * (hf1 * 0.65 + hf2 * 0.35)
        }
    }
}

/// Pure normalized anchor in pixel space for an Orrery node inside `orrery_px`.
pub(crate) fn orrery_node_px(orrery_px: [f32; 4], node: OrreryNode) -> [f32; 2] {
    let (nx, ny) = node.anchor();
    let pad_x = (orrery_px[2] * 0.08).clamp(12.0, 36.0);
    let pad_top = (orrery_px[3] * 0.10).clamp(12.0, 28.0);
    let pad_bot = (orrery_px[3] * 0.18).clamp(24.0, 44.0);
    let usable_w = (orrery_px[2] - pad_x * 2.0).max(20.0);
    let usable_h = (orrery_px[3] - pad_top - pad_bot).max(20.0);
    [
        orrery_px[0] + pad_x + nx * usable_w,
        orrery_px[1] + pad_top + ny * usable_h,
    ]
}

const CHROME: [f32; 4] = [0.35, 0.85, 1.0, 0.85];
const PLATE: [f32; 4] = [0.012, 0.03, 0.055, 0.72];

pub(crate) fn node_depths(nodes: &[crate::agent::harness::GraphNodeSnap]) -> Vec<usize> {
    let shown = nodes.len().min(MAX_NODES);
    let index: std::collections::HashMap<&str, usize> = nodes[..shown]
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();
    let mut memo = vec![None; shown];
    fn depth_of(
        i: usize,
        nodes: &[crate::agent::harness::GraphNodeSnap],
        index: &std::collections::HashMap<&str, usize>,
        memo: &mut Vec<Option<usize>>,
        guard: usize,
    ) -> usize {
        if let Some(d) = memo[i] {
            return d;
        }
        let d = if guard == 0 {
            0
        } else {
            nodes[i]
                .deps
                .iter()
                .filter_map(|dep| index.get(dep.as_str()).copied())
                .map(|dep| depth_of(dep, nodes, index, memo, guard - 1) + 1)
                .max()
                .unwrap_or(0)
        };
        memo[i] = Some(d);
        d
    }
    (0..shown)
        .map(|i| depth_of(i, nodes, &index, &mut memo, shown))
        .collect()
}

pub(crate) fn node_positions(
    nodes: &[crate::agent::harness::GraphNodeSnap],
    content: Panel,
) -> Vec<[f32; 2]> {
    let depths = node_depths(nodes);
    let rows = depths.iter().copied().max().unwrap_or(0) + 1;
    let mut per_row = vec![0usize; rows];
    for &d in &depths {
        per_row[d] += 1;
    }
    let mut seen = vec![0usize; rows];
    depths
        .iter()
        .map(|&d| {
            let rank = seen[d];
            seen[d] += 1;
            [
                content.x + content.w * (rank + 1) as f32 / (per_row[d] + 1) as f32,
                content.y + content.h * (d as f32 + 0.5) / rows as f32,
            ]
        })
        .collect()
}

pub(crate) fn tilted_rect(rect: [f32; 4], centre: [f32; 2]) -> ([f32; 4], f32) {
    tilted_rect_in(rect, centre, (1.0, 1.0))
}

pub(crate) fn tilted_rect_in(
    rect: [f32; 4],
    centre: [f32; 2],
    unit: (f32, f32),
) -> ([f32; 4], f32) {
    tilted_rect_by(rect, centre, unit, TILT)
}

pub(crate) fn tilted_rect_by(
    rect: [f32; 4],
    centre: [f32; 2],
    unit: (f32, f32),
    tilt: f32,
) -> ([f32; 4], f32) {
    let [x, y, w, h] = rect;
    let (sin, cos) = tilt.sin_cos();
    let (dx, dy) = (
        (x + w / 2.0 - centre[0]) * unit.0,
        (y + h / 2.0 - centre[1]) * unit.1,
    );
    let (rx, ry) = (
        centre[0] + (dx * cos - dy * sin) / unit.0,
        centre[1] + (dx * sin + dy * cos) / unit.1,
    );
    ([rx - w / 2.0, ry - h / 2.0, w, h], tilt)
}

pub(crate) fn leaned_point(p: [f32; 2], centre: [f32; 2]) -> [f32; 2] {
    leaned_point_by(p, centre, TILT)
}

pub(crate) fn leaned_point_by(p: [f32; 2], centre: [f32; 2], tilt: f32) -> [f32; 2] {
    let (sin, cos) = tilt.sin_cos();
    let (dx, dy) = (p[0] - centre[0], p[1] - centre[1]);
    [
        centre[0] + dx * cos - dy * sin,
        centre[1] + dx * sin + dy * cos,
    ]
}

pub(crate) fn depth_scale(p: [f32; 2], centre: [f32; 2]) -> f32 {
    1.0 / (1.0 + DEPTH_PER_PX * (centre[1] - p[1]))
}

pub(crate) fn deep_point(p: [f32; 2], centre: [f32; 2]) -> [f32; 2] {
    let d = [p[0] - centre[0], p[1] - centre[1]];
    let s = depth_scale(p, centre);
    leaned_point([centre[0] + d[0] * s, centre[1] + d[1] * s], centre)
}

pub(crate) fn deep_rect(rect: [f32; 4], centre: [f32; 2]) -> ([f32; 4], f32) {
    let c = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
    let s = depth_scale(c, centre);
    tilted_rect(
        [
            c[0] - rect[2] * s / 2.0,
            c[1] - rect[3] * s / 2.0,
            rect[2] * s,
            rect[3] * s,
        ],
        centre,
    )
}

pub(crate) fn segment_rect(a: [f32; 2], b: [f32; 2], thick: f32) -> ([f32; 4], f32) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy).max(2.0);
    (
        [
            (a[0] + b[0]) / 2.0 - length / 2.0,
            (a[1] + b[1]) / 2.0 - thick / 2.0,
            length,
            thick,
        ],
        dy.atan2(dx),
    )
}

pub(crate) fn pulse_at(a: [f32; 2], b: [f32; 2], k: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
}

pub(crate) fn ribbon_points(content: Panel, t: f32) -> Vec<[f32; 2]> {
    const DOTS: u16 = 22;
    (0..DOTS)
        .map(|i| {
            let k = f32::from(i) / f32::from(DOTS - 1);
            let x = content.x + content.w * k;
            let y = content.y
                + content.h * 0.62
                + ((x - content.x) * 0.02 - t * 1.4).sin() * content.h * 0.12
                + ((x - content.x) * 0.05 + t * 0.6).sin() * content.h * 0.05;
            [x, y]
        })
        .collect()
}

// Smooth optical transition choreography for the vertical Fantasia line:
// - Debounces short micro tool-call blips so the line never twitches rapidly between styles.
// - Enforces a calm minimum dwell between sideways active transitions (Thinking <-> Reading <-> Building).
// - Smoothstep crossfades every transition (Rest <-> Active and Active A <-> Active B) while
//   conserving base hairline weight (`base_w_a + base_w_b == 1.0`), then parks at 0% idle CPU.
const FANTASIA_DEBOUNCE_WAKE_SECS: f32 = 0.12;
const FANTASIA_DEBOUNCE_URGENT_SECS: f32 = 0.22;
const FANTASIA_DEBOUNCE_SIDEWAYS_SECS: f32 = 0.48;
const FANTASIA_DEBOUNCE_REST_SECS: f32 = 0.55;
const FANTASIA_MIN_DWELL_SECS: f32 = 1.45;
const FANTASIA_FADE_IN_SECS: f32 = 0.85;
const FANTASIA_CROSSFADE_SECS: f32 = 1.10;
const FANTASIA_FADE_OUT_SECS: f32 = 1.15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FantasiaVisual {
    pub(crate) current: FantasiaState,
    pub(crate) current_energy: f32,
    pub(crate) current_base_w: f32,
    pub(crate) outgoing: Option<(FantasiaState, f32, f32)>,
    pub(crate) transitioning: bool,
    /// Smoothly integrated slow ambient current cycles (`~0.11..0.22 cyc/s`) locking
    /// Composer -> Core -> Fantasia conduit -> Fantasia flame in one continuous flow.
    pub(crate) flow_cycles: f32,
    /// Smoothly integrated gentle flame time passed as `FantasiaLine.phase` so speed
    /// scales organically with activity without ever jumping on state changes.
    pub(crate) flame_time: f32,
    /// Monotonic continuous silk border phase (NEVER resets to 0.35 on idle!).
    pub(crate) silk_time: f32,
    /// Smoothly damped continuous ambient work envelope (`0.0..=1.0`, zero 1-frame snaps).
    pub(crate) ambient_work: f32,
    /// Smoothly damped per-route Orrery edge heat (`Core->Read`, `Core->Build`, `Build->Verify`, `Core->Net`, `Core->Mem`).
    pub(crate) edge_heat: [f32; 5],
    /// Smoothly damped per-node Orrery activity envelope (`Core`, `Read`, `Build`, `Verify`, `Net`, `Mem`).
    pub(crate) node_heat: [f32; 6],
    /// Smoothly damped composer silk living-border energy + color + retained rect during exhale.
    pub(crate) silk_energy: f32,
    pub(crate) silk_col: [f32; 4],
    pub(crate) silk_acc: [f32; 4],
    pub(crate) silk_rect: Option<Rect>,
    /// True when live `FantasiaDirector` envelopes should drive rendering (false in stateless unit tests).
    pub(crate) use_smoothed: bool,
    /// True while any ambient envelope is still gliding smoothly toward rest/target.
    pub(crate) envelope_moving: bool,
}

impl FantasiaVisual {
    pub(crate) fn settled(state: FantasiaState, energy_cap: f32) -> Self {
        let active = !state.is_idle();
        Self {
            current: state,
            current_energy: if active { energy_cap.clamp(0.0, 1.0) } else { 0.0 },
            current_base_w: 1.0,
            outgoing: None,
            transitioning: false,
            flow_cycles: 0.0,
            flame_time: 0.0,
            silk_time: 0.35,
            ambient_work: if active { 1.0 } else { 0.0 },
            edge_heat: [0.0; 5],
            node_heat: [0.0; 6],
            silk_energy: 0.0,
            silk_col: [0.22, 0.72, 0.86, 0.78],
            silk_acc: [0.46, 0.90, 0.98, 1.0],
            silk_rect: None,
            use_smoothed: false,
            envelope_moving: false,
        }
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.transitioning || !self.current.is_idle() || self.outgoing.is_some() || self.envelope_moving
    }

    pub(crate) fn total_energy(&self) -> f32 {
        let out_e = self.outgoing.map_or(0.0, |(_, e, _)| e);
        (self.current_energy + out_e).clamp(0.0, 1.0)
    }

    pub(crate) fn blended_accent_rgb(&self) -> [f32; 3] {
        let cur_rgb = fantasia_accent_rgb(self.current);
        if let Some((out_state, out_e, _)) = self.outgoing {
            let out_rgb = fantasia_accent_rgb(out_state);
            let sum = self.current_energy + out_e;
            if sum > 1e-4 {
                let w_cur = self.current_energy / sum;
                let w_out = out_e / sum;
                return [
                    cur_rgb[0] * w_cur + out_rgb[0] * w_out,
                    cur_rgb[1] * w_cur + out_rgb[1] * w_out,
                    cur_rgb[2] * w_cur + out_rgb[2] * w_out,
                ];
            }
        }
        cur_rgb
    }
}

/// Optional live ribbon showcase controller activated strictly by
/// `ANGEL_FANTASIA_SHOWCASE=1` (full 6-state smooth crossfade loop) or a single
/// state name (`rest|thinking|reading|building|verified|tension`). Zero runtime
/// overhead when unset so idle CPU stays at 0%.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShowcaseMode {
    Cycle,
    Fixed(FantasiaState),
}

impl ShowcaseMode {
    pub(crate) fn from_env() -> Option<Self> {
        let raw = std::env::var("ANGEL_FANTASIA_SHOWCASE").ok()?;
        Self::parse(&raw)
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "false" | "off" | "no" => None,
            "1" | "true" | "yes" | "on" | "cycle" | "all" => Some(Self::Cycle),
            "rest" | "idle" => Some(Self::Fixed(FantasiaState::Rest)),
            "think" | "thinking" => Some(Self::Fixed(FantasiaState::Thinking)),
            "read" | "reading" => Some(Self::Fixed(FantasiaState::Reading)),
            "build" | "building" => Some(Self::Fixed(FantasiaState::Building)),
            "verify" | "verified" => Some(Self::Fixed(FantasiaState::Verified)),
            "tension" | "fault" | "error" => Some(Self::Fixed(FantasiaState::Tension)),
            _ => None,
        }
    }

    /// Drive `behavior` + target `(FantasiaState, energy_cap)` smoothly through every
    /// ribbon state & Orrery node so `FantasiaDirector` performs authentic 30 fps
    /// smoothstep crossfades and conductor pulses inside the real Glass window.
    pub(crate) fn apply(
        self,
        behavior: &mut BehaviorSnapshot,
        elapsed_secs: f32,
        now: Instant,
    ) -> (FantasiaState, f32) {
        const REST_SECS: f32 = 2.6;
        const STAGE_SECS: f32 = 3.6;
        const CYCLE_SECS: f32 = REST_SECS + STAGE_SECS * 5.0;

        let (state, stage_age) = match self {
            Self::Fixed(s) => (s, elapsed_secs),
            Self::Cycle => {
                let p = elapsed_secs.rem_euclid(CYCLE_SECS);
                if p < REST_SECS {
                    (FantasiaState::Rest, p)
                } else {
                    let active_p = p - REST_SECS;
                    let idx = (active_p / STAGE_SECS).floor() as usize;
                    let age = active_p - (idx as f32) * STAGE_SECS;
                    let st = match idx {
                        0 => FantasiaState::Thinking,
                        1 => FantasiaState::Reading,
                        2 => FantasiaState::Building,
                        3 => FantasiaState::Verified,
                        _ => FantasiaState::Tension,
                    };
                    (st, age)
                }
            }
        };

        let stage_started = now.checked_sub(Duration::from_secs_f32(stage_age.max(0.0)));
        behavior.fantasia = state;
        behavior.pending_approval = false;
        behavior.stuck = state == FantasiaState::Tension;
        behavior.submit_pulse_at = None;
        behavior.transition_at = None;
        behavior.breakthrough_at = None;
        behavior.fault_at = None;
        behavior.return_pulses = [None; crate::ui::behavior_state::MAX_RETURN_PULSES];
        let looped_return = |source: OrreryNode, offset: f32, verified: bool| -> Option<ReturnPulse> {
            let phase = (stage_age + offset).rem_euclid(RETURN_PULSE_SECS);
            now.checked_sub(Duration::from_secs_f32(phase)).map(|started_at| ReturnPulse {
                source,
                started_at,
                verified,
            })
        };

        match state {
            FantasiaState::Rest => {
                behavior.turn_running = false;
                behavior.active_tool = false;
                behavior.active_node = OrreryNode::Core;
                behavior.prev_node = OrreryNode::Core;
                behavior.rects.dotmax_rail_mode = 0;
                behavior.rects.dotmax_rail_intensity = 138;
                behavior.rects.dotmax_rail_progress = 0;
                (FantasiaState::Rest, 0.0)
            }
            FantasiaState::Thinking => {
                behavior.turn_running = true;
                behavior.active_tool = false;
                behavior.active_node = OrreryNode::Core;
                behavior.prev_node = OrreryNode::Core;
                behavior.submit_pulse_at = stage_started;
                behavior.rects.dotmax_rail_mode = 1;
                behavior.rects.dotmax_rail_intensity = 224;
                behavior.rects.dotmax_rail_progress = 0;
                (FantasiaState::Thinking, 1.0)
            }
            FantasiaState::Reading => {
                behavior.turn_running = true;
                behavior.active_tool = true;
                behavior.prev_node = OrreryNode::Core;
                behavior.active_node = OrreryNode::Read;
                behavior.transition_at = stage_started;
                behavior.return_pulses[0] = looped_return(OrreryNode::Read, 0.45, false);
                behavior.rects.dotmax_rail_mode = 2;
                behavior.rects.dotmax_rail_intensity = 224;
                behavior.rects.dotmax_rail_progress = 0;
                (FantasiaState::Reading, 1.0)
            }
            FantasiaState::Building => {
                behavior.turn_running = true;
                behavior.active_tool = true;
                behavior.prev_node = OrreryNode::Read;
                behavior.active_node = OrreryNode::Build;
                behavior.transition_at = stage_started;
                behavior.return_pulses[0] = looped_return(OrreryNode::Build, 0.55, false);
                behavior.rects.dotmax_rail_mode = 3;
                behavior.rects.dotmax_rail_intensity = 232;
                behavior.rects.dotmax_rail_progress = 184;
                (FantasiaState::Building, 1.0)
            }
            FantasiaState::Verified => {
                behavior.turn_running = true;
                behavior.active_tool = true;
                behavior.prev_node = OrreryNode::Build;
                behavior.active_node = OrreryNode::Verify;
                behavior.transition_at = stage_started;
                behavior.breakthrough_at = stage_started;
                behavior.return_pulses[0] = looped_return(OrreryNode::Verify, 0.35, true);
                behavior.return_pulses[1] = looped_return(OrreryNode::Core, 1.05, false);
                behavior.rects.dotmax_rail_mode = 5;
                behavior.rects.dotmax_rail_intensity = 248;
                behavior.rects.dotmax_rail_progress =
                    ((stage_age / 1.8).clamp(0.0, 1.0) * 255.0).round() as u8;
                (FantasiaState::Verified, 1.0)
            }
            FantasiaState::Tension => {
                behavior.turn_running = true;
                behavior.active_tool = true;
                behavior.prev_node = OrreryNode::Verify;
                behavior.active_node = OrreryNode::Core;
                behavior.transition_at = stage_started;
                behavior.fault_at = stage_started;
                behavior.rects.dotmax_rail_mode = 6;
                behavior.rects.dotmax_rail_intensity = 240;
                behavior.rects.dotmax_rail_progress = 0;
                (FantasiaState::Tension, 1.0)
            }
        }
    }
}

pub(crate) fn fantasia_accent_rgb(state: FantasiaState) -> [f32; 3] {
    match state {
        FantasiaState::Reading => [0.34, 0.78, 0.98],
        FantasiaState::Building => [0.96, 0.74, 0.34],
        FantasiaState::Verified => [0.22, 0.92, 0.72],
        FantasiaState::Tension => [0.94, 0.40, 0.46],
        _ => [0.32, 0.84, 0.94],
    }
}

pub(crate) fn fantasia_state_id(state: FantasiaState) -> u8 {
    match state {
        FantasiaState::Rest => 0,
        FantasiaState::Thinking => 1,
        FantasiaState::Reading => 2,
        FantasiaState::Building => 3,
        FantasiaState::Verified => 4,
        FantasiaState::Tension => 5,
    }
}

pub(crate) fn fantasia_energy_cap(
    behavior: &BehaviorSnapshot,
    state: FantasiaState,
    now: Instant,
) -> f32 {
    match state {
        FantasiaState::Rest => 0.0,
        FantasiaState::Verified => {
            let bloom_decay = behavior.breakthrough_progress(now).unwrap_or(0.0);
            (1.0 - bloom_decay * 0.88).clamp(0.10, 1.0)
        }
        FantasiaState::Tension => {
            if !behavior.turn_running
                && !behavior.active_tool
                && !behavior.pending_approval
                && !behavior.stuck
                && let Some(fault_decay) = behavior.fault_progress(now)
            {
                (1.0 - fault_decay * 0.86).clamp(0.14, 1.0)
            } else {
                1.0
            }
        }
        FantasiaState::Thinking | FantasiaState::Reading | FantasiaState::Building => 1.0,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FantasiaDirector {
    current: FantasiaState,
    from: Option<(FantasiaState, f32)>,
    current_start_energy: f32,
    current_energy_cap: f32,
    committed_at: Instant,
    fade_secs: f32,
    pending: Option<(FantasiaState, Instant)>,
    last_live_state: FantasiaState,
    last_live_energy: f32,
    last_tick: Instant,
    flow_cycles: f32,
    flame_time: f32,
    silk_time: f32,
    flow_rate: f32,
    flame_rate: f32,
    ambient_work: f32,
    edge_heat: [f32; 5],
    node_heat: [f32; 6],
    silk_energy: f32,
    silk_col: [f32; 4],
    silk_acc: [f32; 4],
    silk_rect: Option<Rect>,
}

impl FantasiaDirector {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            current: FantasiaState::Rest,
            from: None,
            current_start_energy: 0.0,
            current_energy_cap: 0.0,
            committed_at: now,
            fade_secs: 0.0,
            pending: None,
            last_live_state: FantasiaState::Rest,
            last_live_energy: 0.0,
            last_tick: now,
            flow_cycles: 0.0,
            flame_time: 0.0,
            silk_time: 0.35,
            flow_rate: 0.12,
            flame_rate: 0.65,
            ambient_work: 0.0,
            edge_heat: [0.0; 5],
            node_heat: [0.0; 6],
            silk_energy: 0.0,
            silk_col: [0.22, 0.72, 0.86, 0.78],
            silk_acc: [0.46, 0.90, 0.98, 1.0],
            silk_rect: None,
        }
    }

    pub(crate) fn advance(
        &mut self,
        raw_target: FantasiaState,
        raw_energy_cap: f32,
        now: Instant,
    ) -> FantasiaVisual {
        self.advance_inner(raw_target, raw_energy_cap, None, now)
    }

    pub(crate) fn advance_with_behavior(
        &mut self,
        raw_target: FantasiaState,
        raw_energy_cap: f32,
        behavior: &BehaviorSnapshot,
        now: Instant,
    ) -> FantasiaVisual {
        self.advance_inner(raw_target, raw_energy_cap, Some(behavior), now)
    }

    fn advance_inner(
        &mut self,
        raw_target: FantasiaState,
        raw_energy_cap: f32,
        behavior: Option<&BehaviorSnapshot>,
        now: Instant,
    ) -> FantasiaVisual {
        let dt = now
            .saturating_duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.0, 0.12);
        self.last_tick = now;
        let momentum_tier = behavior.map_or(0, |b| b.momentum_tier);
        let clamped_cap = raw_energy_cap.clamp(0.0, 1.0);
        if raw_target == self.current {
            self.pending = None;
            if !self.current.is_idle() {
                self.current_energy_cap = clamped_cap;
            }
        } else {
            let first_seen = match self.pending {
                Some((s, ts)) if s == raw_target => ts,
                _ => {
                    self.pending = Some((raw_target, now));
                    now
                }
            };
            let debounce = if self.current.is_idle() {
                FANTASIA_DEBOUNCE_WAKE_SECS
            } else if raw_target.is_idle() {
                FANTASIA_DEBOUNCE_REST_SECS
            } else if matches!(raw_target, FantasiaState::Tension | FantasiaState::Verified) {
                FANTASIA_DEBOUNCE_URGENT_SECS
            } else {
                FANTASIA_DEBOUNCE_SIDEWAYS_SECS
            };
            let sideways = !self.current.is_idle()
                && !raw_target.is_idle()
                && !matches!(raw_target, FantasiaState::Tension | FantasiaState::Verified);
            let dwell_ok = !sideways
                || now.saturating_duration_since(self.committed_at).as_secs_f32()
                    >= FANTASIA_MIN_DWELL_SECS;

            let fade_frac = if self.fade_secs > 1e-4 {
                (now.saturating_duration_since(self.committed_at).as_secs_f32() / self.fade_secs)
                    .clamp(0.0, 1.0)
            } else {
                1.0
            };
            let crossfade_clear = self.from.is_none() || fade_frac >= 0.85;

            if now.saturating_duration_since(first_seen).as_secs_f32() >= debounce
                && dwell_ok
                && crossfade_clear
            {
                self.commit(raw_target, clamped_cap, now);
            }
        }

        let (progress, still_fading) = if self.fade_secs > 1e-4 {
            let raw_p =
                (now.saturating_duration_since(self.committed_at).as_secs_f32() / self.fade_secs)
                    .clamp(0.0, 1.0);
            let eased = raw_p * raw_p * (3.0 - 2.0 * raw_p);
            (eased, raw_p < 1.0)
        } else {
            (1.0, false)
        };

        if !still_fading {
            self.from = None;
            self.fade_secs = 0.0;
        }

        // Smoothly integrate activity-scaled slow ambient flow, flame clock, and continuous
        // per-channel ambient envelopes (exponentially damped so ZERO channel ever snaps on/off
        // or interrupts another, settling cleanly to 0% idle CPU once parked).
        let (target_flow, target_flame) = match self.current {
            FantasiaState::Rest => (0.11, 0.70),
            FantasiaState::Verified => (0.15, 0.86),
            FantasiaState::Thinking => (0.18, 1.00),
            FantasiaState::Reading => (0.20, 1.05),
            FantasiaState::Building => (0.24, 1.16),
            FantasiaState::Tension => (0.28, 1.24),
        };
        let momentum_lift = f32::from(momentum_tier.min(3)) * 0.012;
        let lerp_k = (dt * 1.4).clamp(0.0, 1.0);
        self.flow_rate += ((target_flow + momentum_lift) - self.flow_rate) * lerp_k;
        self.flame_rate += ((target_flame + momentum_lift * 1.5) - self.flame_rate) * lerp_k;

        let mut envelope_moving = false;
        let use_smoothed = behavior.is_some();
        if let Some(b) = behavior {
            let damp = |cur: &mut f32, target: f32, tau: f32, moving: &mut bool| {
                let k = (1.0 - (-dt / tau).exp()).clamp(0.0, 1.0);
                *cur += (target - *cur) * k;
                if (*cur - target).abs() < 0.0035 {
                    *cur = target;
                } else {
                    *moving = true;
                }
            };
            let work_live = b.turn_running || b.active_tool;
            let bt_live = b.breakthrough_progress(now).is_some();
            damp(&mut self.ambient_work, if work_live { 1.0 } else { 0.0 }, 0.65, &mut envelope_moving);

            // Smooth per-node ambient heat (0.0 dormant, 0.42 visited, 1.0 active/verify bloom).
            for node in OrreryNode::ALL {
                let idx = node.index();
                let is_active = node == b.active_node && (work_live || bt_live);
                let is_vb = node == OrreryNode::Verify && bt_live;
                let target = if is_active || is_vb {
                    1.0
                } else if node == OrreryNode::Core {
                    if work_live { 0.85 } else { 0.0 }
                } else if b.node_visits[idx] > 0 {
                    0.42
                } else {
                    0.0
                };
                damp(&mut self.node_heat[idx], target, 0.60, &mut envelope_moving);
            }

            // Smooth per-route Orrery edge heat (zero 1-frame snaps when tools hop!).
            const ROUTES: [(OrreryNode, OrreryNode); 5] = [
                (OrreryNode::Core, OrreryNode::Read),
                (OrreryNode::Core, OrreryNode::Build),
                (OrreryNode::Build, OrreryNode::Verify),
                (OrreryNode::Core, OrreryNode::Net),
                (OrreryNode::Core, OrreryNode::Mem),
            ];
            for (i, (a, dst)) in ROUTES.into_iter().enumerate() {
                let direct = (b.active_node == dst && (b.prev_node == a || a == OrreryNode::Core))
                    || (b.active_node == a && b.prev_node == dst);
                let target = if direct && (work_live || bt_live) {
                    1.0
                } else if b.active_node == OrreryNode::Verify
                    && ((a == OrreryNode::Core && dst == OrreryNode::Build)
                        || (a == OrreryNode::Build && dst == OrreryNode::Verify))
                    && (work_live || bt_live)
                {
                    0.92
                } else if b.node_visits[dst.index()] > 0 && a == OrreryNode::Core {
                    0.30
                } else {
                    0.0
                };
                damp(&mut self.edge_heat[i], target, 0.70, &mut envelope_moving);
            }

            // Smooth composer silk living-border energy + color + monotonic phase (zero jumps!).
            let rail_spec = b.rects.dotmax_rail.filter(|r| r.width >= 4).map(|r| {
                (
                    r,
                    b.rects.dotmax_rail_mode.min(7),
                    f32::from(b.rects.dotmax_rail_intensity) / 255.0,
                )
            }).or_else(|| {
                if b.rects.loop_ticker.is_some()
                    && let Some(comp) = b.rects.composer
                    && comp.width >= 8
                {
                    Some((comp, 4u8, 0.72))
                } else {
                    None
                }
            });
            let (target_silk_e, target_col, target_acc) = if let Some((r, mode, intensity)) = rail_spec {
                self.silk_rect = Some(r);
                let (c, a) = match mode {
                    0 => ([0.22, 0.72, 0.86, 0.78], [0.46, 0.90, 0.98, 1.0]),
                    1 => ([0.24, 0.82, 0.96, 0.92], [0.62, 0.95, 1.00, 1.0]),
                    2 => ([0.24, 0.80, 0.96, 0.95], [0.96, 0.72, 0.30, 1.0]),
                    3 => ([0.24, 0.82, 0.94, 0.94], [0.28, 0.94, 0.68, 1.0]),
                    4 => ([0.28, 0.78, 0.96, 0.92], [0.96, 0.76, 0.34, 1.0]),
                    5 => ([0.22, 0.92, 0.70, 0.96], [0.96, 0.84, 0.44, 1.0]),
                    6 => ([0.88, 0.36, 0.40, 0.92], [0.98, 0.66, 0.34, 1.0]),
                    _ => ([0.34, 0.64, 0.78, 0.56], [0.48, 0.82, 0.94, 1.0]),
                };
                let e = match mode {
                    0 => (intensity * 0.36).clamp(0.14, 0.32),
                    7 => (intensity * 0.24).clamp(0.10, 0.24),
                    _ => (0.48 + intensity * 0.46).clamp(0.42, 0.96),
                };
                (e, c, a)
            } else {
                (0.0, self.silk_col, self.silk_acc)
            };
            damp(&mut self.silk_energy, target_silk_e, 0.72, &mut envelope_moving);
            let ck = (1.0 - (-dt / 0.65).exp()).clamp(0.0, 1.0);
            for ch in 0..4 {
                self.silk_col[ch] += (target_col[ch] - self.silk_col[ch]) * ck;
                self.silk_acc[ch] += (target_acc[ch] - self.silk_acc[ch]) * ck;
            }
            if self.silk_energy <= 0.003 && target_silk_e == 0.0 {
                self.silk_rect = None;
            }
        }

        if !self.current.is_idle() || self.from.is_some() || self.ambient_work > 0.004 || self.silk_energy > 0.004 {
            self.flow_cycles = (self.flow_cycles + dt * self.flow_rate).rem_euclid(1024.0);
            self.flame_time += dt * self.flame_rate;
            self.silk_time += dt * 0.78;
        }
        let flow_cycles = self.flow_cycles;
        let flame_time = self.flame_time;
        let silk_time = self.silk_time;
        let ambient_work = self.ambient_work;
        let edge_heat = self.edge_heat;
        let node_heat = self.node_heat;
        let silk_energy = self.silk_energy;
        let silk_col = self.silk_col;
        let silk_acc = self.silk_acc;
        let silk_rect = self.silk_rect;

        let visual = if self.current.is_idle() {
            if let Some((old_state, old_e0)) = self.from {
                // Smooth exhale: Active -> Rest (single layer relaxing back to hairline).
                let e_out = (old_e0 * (1.0 - progress)).clamp(0.0, 1.0);
                self.last_live_state = old_state;
                self.last_live_energy = e_out;
                FantasiaVisual {
                    current: old_state,
                    current_energy: e_out,
                    current_base_w: 1.0,
                    outgoing: None,
                    transitioning: still_fading || self.pending.is_some(),
                    flow_cycles,
                    flame_time,
                    silk_time,
                    ambient_work,
                    edge_heat,
                    node_heat,
                    silk_energy,
                    silk_col,
                    silk_acc,
                    silk_rect,
                    use_smoothed,
                    envelope_moving,
                }
            } else {
                self.last_live_state = FantasiaState::Rest;
                self.last_live_energy = 0.0;
                FantasiaVisual {
                    current: FantasiaState::Rest,
                    current_energy: 0.0,
                    current_base_w: 1.0,
                    outgoing: None,
                    transitioning: self.pending.is_some(),
                    flow_cycles,
                    flame_time,
                    silk_time,
                    ambient_work,
                    edge_heat,
                    node_heat,
                    silk_energy,
                    silk_col,
                    silk_acc,
                    silk_rect,
                    use_smoothed,
                    envelope_moving,
                }
            }
        } else if let Some((old_state, old_e0)) = self.from {
            // Smooth optical crossfade: Active A -> Active B (base_w_a + base_w_b == 1.0).
            let e_out = (old_e0 * (1.0 - progress)).clamp(0.0, 1.0);
            let e_in = (self.current_start_energy
                + (self.current_energy_cap - self.current_start_energy) * progress)
                .clamp(0.0, 1.0);
            self.last_live_state = self.current;
            self.last_live_energy = e_in;
            FantasiaVisual {
                current: self.current,
                current_energy: e_in,
                current_base_w: progress,
                outgoing: (e_out > 0.002 || (1.0 - progress) > 0.002)
                    .then_some((old_state, e_out, 1.0 - progress)),
                transitioning: still_fading || self.pending.is_some(),
                flow_cycles,
                flame_time,
                silk_time,
                ambient_work,
                edge_heat,
                node_heat,
                silk_energy,
                silk_col,
                silk_acc,
                silk_rect,
                use_smoothed,
                envelope_moving,
            }
        } else {
            // Smooth inhale (Rest -> Active) or settled Active style.
            let e_in = (self.current_start_energy
                + (self.current_energy_cap - self.current_start_energy) * progress)
                .clamp(0.0, 1.0);
            self.last_live_state = self.current;
            self.last_live_energy = e_in;
            FantasiaVisual {
                current: self.current,
                current_energy: e_in,
                current_base_w: 1.0,
                outgoing: None,
                transitioning: still_fading || self.pending.is_some(),
                flow_cycles,
                flame_time,
                silk_time,
                ambient_work,
                edge_heat,
                node_heat,
                silk_energy,
                silk_col,
                silk_acc,
                silk_rect,
                use_smoothed,
                envelope_moving,
            }
        };

        visual
    }

    fn commit(&mut self, next: FantasiaState, next_cap: f32, now: Instant) {
        self.pending = None;
        let live_state = self.last_live_state;
        let live_energy = self.last_live_energy;
        self.committed_at = now;

        if next.is_idle() {
            // Active -> Rest smooth exhale.
            self.current = FantasiaState::Rest;
            self.current_start_energy = 0.0;
            self.current_energy_cap = 0.0;
            if !live_state.is_idle() && live_energy > 0.01 {
                self.from = Some((live_state, live_energy));
                self.fade_secs = FANTASIA_FADE_OUT_SECS * live_energy.clamp(0.35, 1.0);
            } else {
                self.from = None;
                self.fade_secs = 0.0;
            }
            return;
        }

        // Re-entering the same active style mid-exhale: smoothly reverse upward without dipping!
        if live_state == next && live_energy > 0.01 {
            self.current = next;
            self.from = None;
            self.current_start_energy = live_energy;
            self.current_energy_cap = next_cap;
            self.fade_secs = FANTASIA_FADE_IN_SECS * (1.0 - live_energy).clamp(0.25, 1.0);
            return;
        }

        if live_state.is_idle() || live_energy <= 0.01 {
            // Rest -> Active smooth bloom out of the hairline.
            self.current = next;
            self.from = None;
            self.current_start_energy = 0.0;
            self.current_energy_cap = next_cap;
            self.fade_secs = FANTASIA_FADE_IN_SECS;
        } else {
            // Active A -> Active B smooth crossfade.
            self.from = Some((live_state, live_energy));
            self.current = next;
            self.current_start_energy = 0.0;
            self.current_energy_cap = next_cap;
            self.fade_secs = FANTASIA_CROSSFADE_SECS;
        }
    }
}

#[cfg(feature = "glass")]
#[inline]
fn menu_span(t: f32, (from, to): (f32, f32)) -> f32 {
    ((t - from) / (to - from).max(1e-6)).clamp(0.0, 1.0)
}

#[cfg(feature = "glass")]
#[inline]
fn menu_ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[cfg(feature = "glass")]
#[inline]
fn menu_ease_out_quint(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv * inv
}

#[cfg(feature = "glass")]
#[inline]
fn menu_ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

#[cfg(feature = "glass")]
#[derive(Clone, Copy, Debug, PartialEq)]
struct MenuChoreo {
    collar_draw: f32,
    collar_alpha: f32,
    flange_alpha: f32,
    housing_unfold: f32,
    housing_alpha: f32,
    interior_alpha: f32,
    tabs_alpha: f32,
    led_alpha: f32,
    bus_draw: f32,
    bus_alpha: f32,
    bus_glint: f32,
    orb_alpha: f32,
}

#[cfg(feature = "glass")]
impl MenuChoreo {
    const fn settled() -> Self {
        Self {
            collar_draw: 1.0,
            collar_alpha: 1.0,
            flange_alpha: 1.0,
            housing_unfold: 1.0,
            housing_alpha: 1.0,
            interior_alpha: 1.0,
            tabs_alpha: 1.0,
            led_alpha: 1.0,
            bus_draw: 1.0,
            bus_alpha: 1.0,
            bus_glint: 0.0,
            orb_alpha: 1.0,
        }
    }

    fn opening(progress: f32) -> Self {
        if progress >= 1.0 {
            return Self::settled();
        }
        let t = progress.clamp(0.0, 1.0) * MENU_OPEN_SECS;
        let collar_u = menu_span(t, (0.00, 0.12));
        let h_e = menu_ease_out_quint(menu_span(t, (0.04, 0.20)));
        let bus_u = menu_span(t, (0.10, 0.25));
        Self {
            collar_draw: menu_ease_out_quint(collar_u),
            collar_alpha: menu_ease_out_cubic(menu_span(t, (0.00, 0.04))),
            flange_alpha: menu_ease_out_cubic(menu_span(t, (0.04, 0.13))),
            housing_unfold: 0.06 + 0.94 * h_e,
            housing_alpha: menu_ease_out_cubic(menu_span(t, (0.04, 0.16))),
            interior_alpha: menu_ease_out_cubic(menu_span(t, (0.08, 0.20))),
            tabs_alpha: menu_ease_out_cubic(menu_span(t, (0.09, 0.16))),
            led_alpha: menu_ease_out_cubic(menu_span(t, (0.10, 0.18))),
            bus_draw: menu_ease_out_quint(bus_u),
            bus_alpha: menu_ease_out_cubic(menu_span(t, (0.10, 0.14))),
            bus_glint: (bus_u * std::f32::consts::PI).sin().max(0.0)
                * (1.0 - menu_span(t, (0.22, MENU_OPEN_SECS))),
            orb_alpha: menu_ease_out_cubic(menu_span(t, (0.19, MENU_OPEN_SECS))),
        }
    }

    fn closing(progress: f32) -> Self {
        let t = progress.clamp(0.0, 1.0) * MENU_CLOSE_SECS;
        let ret_bus_u = menu_span(t, (0.00, 0.11));
        let fold_u = menu_ease_in_out_cubic(menu_span(t, (0.04, 0.16)));
        let ret_col_u = menu_span(t, (0.08, MENU_CLOSE_SECS));
        Self {
            collar_draw: 1.0 - menu_ease_in_out_cubic(ret_col_u),
            collar_alpha: (1.0 - menu_span(t, (0.14, MENU_CLOSE_SECS))).clamp(0.0, 1.0),
            flange_alpha: 1.0 - menu_ease_out_cubic(menu_span(t, (0.08, 0.16))),
            housing_unfold: 1.0 - 0.94 * fold_u,
            housing_alpha: 1.0 - fold_u,
            interior_alpha: 1.0 - menu_ease_out_cubic(menu_span(t, (0.02, 0.10))),
            tabs_alpha: 1.0 - menu_ease_out_cubic(menu_span(t, (0.04, 0.11))),
            led_alpha: 1.0 - menu_ease_out_cubic(menu_span(t, (0.03, 0.10))),
            bus_draw: 1.0 - menu_ease_in_out_cubic(ret_bus_u),
            bus_alpha: (1.0 - menu_span(t, (0.08, 0.11))).clamp(0.0, 1.0),
            bus_glint: (ret_bus_u * std::f32::consts::PI).sin().max(0.0) * 0.68,
            orb_alpha: 1.0 - menu_ease_out_cubic(menu_span(t, (0.00, 0.055))),
        }
    }
}

/// Build the full negative-z (`z < 0`) Concept J + I2 + E + G optical layer stack.
/// Every emitted layer has `z < 0` so terminal text floats razor-sharp on top, and
/// when idle (`!behavior.is_animating(now)`) every layer is strictly non-animating.
#[cfg(feature = "glass")]
pub(crate) fn backdrop_layers(
    t: f32,
    now: Instant,
    win: WindowMetrics,
    behavior: &BehaviorSnapshot,
    graph: Option<&GraphSnapshot>,
) -> Vec<angel_glass::Layer> {
    let raw = behavior.effective_fantasia(now);
    let cap = fantasia_energy_cap(behavior, raw, now);
    backdrop_layers_with_visual(t, now, win, behavior, graph, FantasiaVisual::settled(raw, cap))
}

#[cfg(feature = "glass")]
pub(crate) fn backdrop_layers_with_visual(
    t: f32,
    now: Instant,
    win: WindowMetrics,
    behavior: &BehaviorSnapshot,
    graph: Option<&GraphSnapshot>,
    visual: FantasiaVisual,
) -> Vec<angel_glass::Layer> {
    use angel_glass::{Layer, LayerKind, Placement, Stroke, StrokeShape};

    if win.width_px < 120.0 || win.height_px < 100.0 {
        return Vec::new();
    }

    let mut out: Vec<Layer> = Vec::with_capacity(200);
    let mut next_id = 1000u64;
    let mut id = || {
        next_id += 1;
        next_id
    };

    let push_stroke = |out: &mut Vec<Layer>,
                       lid: u64,
                       z: i32,
                       a: [f32; 2],
                       b: [f32; 2],
                       color: [f32; 4],
                       width: f32,
                       glow: f32,
                       additive: bool| {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 0.75 {
            return;
        }
        let (rect, angle) = segment_rect(a, b, width.max(1.0));
        let mut layer = Layer::new(
            lid,
            z,
            Placement::Pixels(rect),
            LayerKind::Stroke(Stroke {
                shape: StrokeShape::Line,
                color,
                width,
                glow,
            }),
        );
        layer.angle = angle.rem_euclid(std::f32::consts::TAU);
        layer.additive = additive;
        out.push(layer);
    };

    let push_trace = |out: &mut Vec<Layer>,
                      lid: u64,
                      z: i32,
                      a: [f32; 2],
                      b: [f32; 2],
                      color: [f32; 4],
                      width: [f32; 2],
                      ramp: [f32; 2],
                      glow: f32,
                      pulse: f32,
                      additive: bool| {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 0.75 {
            return;
        }
        let max_w = width[0].max(width[1]).max(0.75);
        let (rect, angle) = segment_rect(a, b, max_w);
        let mut layer = Layer::new(
            lid,
            z,
            Placement::Pixels(rect),
            LayerKind::GlassTrace {
                color,
                width,
                ramp,
                glow,
                pulse,
            },
        );
        layer.angle = angle.rem_euclid(std::f32::consts::TAU);
        layer.additive = additive;
        out.push(layer);
    };

    let push_gradient_polyline = |out: &mut Vec<Layer>,
                                  id_gen: &mut dyn FnMut() -> u64,
                                  z: i32,
                                  pts: &[[f32; 2]],
                                  color: [f32; 4],
                                  width: [f32; 2],
                                  ramp: [f32; 2],
                                  glow: f32,
                                  pulse: Option<f32>,
                                  additive: bool| {
        let total: f32 = pts
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        if total < 0.75 {
            return;
        }
        let mut acc = 0.0f32;
        for (seg_idx, seg) in pts.windows(2).enumerate() {
            let dx = seg[1][0] - seg[0][0];
            let dy = seg[1][1] - seg[0][1];
            let seg_len = dx.hypot(dy);
            if seg_len < 0.75 {
                acc += seg_len;
                continue;
            }
            let u0 = acc / total;
            let u1 = (acc + seg_len) / total;
            let w0 = width[0] + (width[1] - width[0]) * u0;
            let w1 = width[0] + (width[1] - width[0]) * u1;
            let r0 = ramp[0] + (ramp[1] - ramp[0]) * u0;
            let r1 = ramp[0] + (ramp[1] - ramp[0]) * u1;
            // Trim interior joint overlap by half a stroke width so adjacent rounded caps
            // blend at 100% uniform intensity instead of creating a double-bright corner dot.
            let a_pt = if seg_idx > 0 && seg_len > 2.2 {
                let trim = (w0 * 0.55 + 0.30).min(seg_len * 0.35);
                [seg[0][0] + dx / seg_len * trim, seg[0][1] + dy / seg_len * trim]
            } else {
                seg[0]
            };
            let local_pulse = match pulse {
                Some(p) => {
                    let span = (u1 - u0).max(1e-4);
                    let lp = (p - u0) / span;
                    if (-0.25..=1.45).contains(&lp) { lp } else { -1.0 }
                }
                None => -1.0,
            };
            push_trace(
                out,
                id_gen(),
                z,
                a_pt,
                seg[1],
                color,
                [w0, w1],
                [r0, r1],
                glow,
                local_pulse,
                additive,
            );
            acc += seg_len;
        }
    };

    // Continuous velvety ambient liquid-light flow along any multi-segment polyline
    // (exact 190px arc-length phase continuity across every 45° corner — zero pulse bullets!).
    const FLOW_WAVELENGTH_PX: f32 = 190.0;
    let push_flow_polyline = |out: &mut Vec<Layer>,
                              id_gen: &mut dyn FnMut() -> u64,
                              z: i32,
                              pts: &[[f32; 2]],
                              color: [f32; 4],
                              width: [f32; 2],
                              ramp: [f32; 2],
                              glow: f32,
                              base_phase: f32| {
        if pts.len() < 2 {
            return;
        }
        let total: f32 = pts
            .windows(2)
            .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
            .sum();
        if total < 0.75 {
            return;
        }
        let mut acc = 0.0f32;
        for (seg_idx, seg) in pts.windows(2).enumerate() {
            let dx = seg[1][0] - seg[0][0];
            let dy = seg[1][1] - seg[0][1];
            let seg_len = dx.hypot(dy);
            if seg_len < 0.75 {
                acc += seg_len;
                continue;
            }
            let u0 = acc / total;
            let u1 = (acc + seg_len) / total;
            let w0 = width[0] + (width[1] - width[0]) * u0;
            let w1 = width[0] + (width[1] - width[0]) * u1;
            let r0 = ramp[0] + (ramp[1] - ramp[0]) * u0;
            let r1 = ramp[0] + (ramp[1] - ramp[0]) * u1;
            let (a_pt, s_start) = if seg_idx > 0 && seg_len > 2.2 {
                let trim = (w0 * 0.55 + 0.30).min(seg_len * 0.35);
                (
                    [seg[0][0] + dx / seg_len * trim, seg[0][1] + dy / seg_len * trim],
                    acc + trim,
                )
            } else {
                (seg[0], acc)
            };
            let phase0 = (s_start / FLOW_WAVELENGTH_PX + base_phase).rem_euclid(1.0);
            push_trace(
                out,
                id_gen(),
                z,
                a_pt,
                seg[1],
                color,
                [w0, w1],
                [r0, r1],
                glow,
                -2.0 - phase0,
                true,
            );
            acc += seg_len;
        }
    };

    let push_glow = |out: &mut Vec<Layer>,
                     lid: u64,
                     z: i32,
                     center: [f32; 2],
                     rx: f32,
                     ry: f32,
                     color: [f32; 4]| {
        let mut layer = Layer::new(
            lid,
            z,
            Placement::Pixels([center[0] - rx, center[1] - ry, rx * 2.0, ry * 2.0]),
            LayerKind::Glow(color),
        );
        layer.additive = true;
        out.push(layer);
    };

    // Needle-sharp 4-point crystalline diffraction star (Concept J optical star flare).
    let push_star = |out: &mut Vec<Layer>,
                     id_gen: &mut dyn FnMut() -> u64,
                     z: i32,
                     center: [f32; 2],
                     arm: f32,
                     rgb: [f32; 3],
                     alpha: f32| {
        let bright = [
            (rgb[0] * 0.35 + 0.65).min(1.0),
            (rgb[1] * 0.35 + 0.65).min(1.0),
            (rgb[2] * 0.35 + 0.65).min(1.0),
            alpha,
        ];
        // Four razor-tapered outward arms (wide specular center -> needle vanish at tips).
        for dir in [[1.0f32, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
            let tip = [center[0] + dir[0] * arm, center[1] + dir[1] * arm];
            push_trace(
                out,
                id_gen(),
                z,
                center,
                tip,
                bright,
                [0.92, 0.12],
                [1.02, 0.0],
                1.10,
                -1.0,
                true,
            );
        }
        // Subtle 45° secondary diamond glints for authentic diffraction sparkle.
        let diag = arm * 0.40;
        for dir in [[0.707f32, 0.707], [-0.707, 0.707], [0.707, -0.707], [-0.707, -0.707]] {
            let tip = [center[0] + dir[0] * diag, center[1] + dir[1] * diag];
            push_trace(
                out,
                id_gen(),
                z,
                center,
                tip,
                [rgb[0], rgb[1], rgb[2], alpha * 0.62],
                [0.62, 0.08],
                [0.82, 0.0],
                0.85,
                -1.0,
                true,
            );
        }
        push_glow(
            out,
            id_gen(),
            z,
            center,
            (arm * 0.30).clamp(2.4, 5.5),
            (arm * 0.30).clamp(2.4, 5.5),
            [0.96, 0.98, 1.0, (alpha * 0.76).min(0.84)],
        );
    };

    // Smooth luminous optical glass bead/orb (used for READ, MEM, NET & dormant BUILD/VERIFY).
    let push_orb = |out: &mut Vec<Layer>,
                    id_gen: &mut dyn FnMut() -> u64,
                    z: i32,
                    center: [f32; 2],
                    radius: f32,
                    rgb: [f32; 3],
                    alpha: f32| {
        push_glow(
            out,
            id_gen(),
            z,
            center,
            radius * 1.35,
            radius * 1.35,
            [rgb[0], rgb[1], rgb[2], (alpha * 0.90).min(1.0)],
        );
        push_glow(
            out,
            id_gen(),
            z,
            center,
            radius * 0.62,
            radius * 0.62,
            [
                (rgb[0] * 0.35 + 0.65).min(1.0),
                (rgb[1] * 0.35 + 0.65).min(1.0),
                (rgb[2] * 0.35 + 0.65).min(1.0),
                alpha.min(1.0),
            ],
        );
    };

    // Crisp pinpoint PCB terminal via dot at trace landings around Core's optical halo moat.
    let push_via_dot = |out: &mut Vec<Layer>,
                        id_gen: &mut dyn FnMut() -> u64,
                        z: i32,
                        center: [f32; 2],
                        rgb: [f32; 3],
                        alpha: f32| {
        push_glow(
            out,
            id_gen(),
            z,
            center,
            2.3,
            2.3,
            [
                (rgb[0] * 0.45 + 0.55).min(1.0),
                (rgb[1] * 0.45 + 0.55).min(1.0),
                (rgb[2] * 0.45 + 0.55).min(1.0),
                alpha.clamp(0.0, 0.95),
            ],
        );
    };

    let rects: PaneRects = behavior.rects;
    let header_px = rects.header.map(|r| win.rect_px(r)).unwrap_or([
        0.0,
        0.0,
        win.width_px,
        (win.cell_h * 2.0).min(win.height_px * 0.10),
    ]);
    // Frame row 0 with exact symmetric glass padding above (`origin_y`) and below
    // so the top beveled optical glass bar sits cleanly above row 2 (Transcript top)
    // with a crisp obsidian air gap beneath the cyan specular bevel seam.
    let header_bottom = if rects.header.is_some() {
        let pad_below = win.origin_y.clamp(10.0, 22.0);
        (header_px[1] + win.cell_h + pad_below)
            .min(header_px[1] + win.cell_h * 1.90)
            .clamp(win.cell_h + 10.0, win.height_px * 0.14)
    } else {
        (header_px[1] + header_px[3]).clamp(win.cell_h, win.height_px * 0.14)
    };

    let has_side_column =
        rects.transcript.is_some() && (rects.orrery_canvas.is_some() || rects.agent_bay.is_some());
    // Center vertical divider X (between left column and right column).
    let divider_x = if has_side_column {
        rects
            .transcript
            .map(|r| {
                let px = win.rect_px(r);
                px[0] + px[2] - win.cell_w * 0.5
            })
            .or_else(|| rects.orrery_canvas.map(|r| win.rect_px(r)[0]))
            .unwrap_or(win.width_px * 0.74)
    } else {
        win.width_px * 0.50
    };
    let sheen_x = (divider_x / win.width_px.max(1.0)).clamp(0.18, 0.84);

    let cell_star_px = |orrery_rect: Rect, node: OrreryNode| -> [f32; 2] {
        let (cx, cy) = node.cell_anchor(orrery_rect);
        [
            win.origin_x + (cx as f32 + 0.5) * win.cell_w,
            win.origin_y + (cy as f32 + 0.5) * win.cell_h,
        ]
    };

    // Focal point for the deep obsidian slab (centered softly on the lower-right Orrery).
    let orrery_focus = if let Some(or) = rects.orrery_canvas {
        let core = cell_star_px(or, OrreryNode::Core);
        [
            (core[0] / win.width_px).clamp(0.0, 1.0),
            (core[1] / win.height_px).clamp(0.0, 1.0),
        ]
    } else {
        [0.72, 0.72]
    };

    let visual_theme = crate::ui::hud::visual_theme();
    let pal = visual_theme.palette();
    let deep_dark = visual_theme.is_deep_dark();
    let motion_scale = crate::ui::hud::ambient_motion().scale();
    let theme_shadow = [
        pal.card_shadow_rgb[0],
        pal.card_shadow_rgb[1],
        pal.card_shadow_rgb[2],
        pal.card_shadow_strength,
    ];

    // -------------------------------------------------------------------------
    // z = -40: Full-Window Slab (Frost / Dark / Neon frost-glass.css / Matrix)
    // -------------------------------------------------------------------------
    out.push(Layer::new(
        id(),
        -40,
        Placement::Pixels([0.0, 0.0, win.width_px, win.height_px]),
        LayerKind::FrostSlab {
            color: pal.slab_color,
            frost: pal.slab_frost,
            depth: pal.slab_depth,
            focus: orrery_focus,
        },
    ));

    // Compute independent concurrent behavioral streams: NO pulse ever cancels, overwrites,
    // or interrupts another pulse or continuous ambient flow!
    let fantasia_energy = visual.total_energy();
    let accent_rgb = visual.blended_accent_rgb();
    let (submit_pulses, submit_pulse_count) = behavior.active_submit_pulses(now);
    let (transition_pulses, transition_pulse_count) = behavior.active_transition_pulses(now);
    let breakthrough_pulse = behavior.breakthrough_progress(now);
    let (panel_pulses, panel_pulse_count) = behavior.active_panel_pulses(now);
    let active_work = behavior.turn_running || behavior.active_tool;
    let ambient_work = if visual.use_smoothed {
        visual.ambient_work
    } else if active_work {
        1.0
    } else {
        0.0
    };
    let soft_add = |acc: f32, v: f32| -> f32 { 1.0 - (1.0 - acc.clamp(0.0, 1.0)) * (1.0 - v.clamp(0.0, 1.0)) };

    // Reusable sleek photonic comet gliding smoothly along any circuit polyline (`u: 0..1`).
    let push_reactive_comet = |out: &mut Vec<Layer>,
                               id_gen: &mut dyn FnMut() -> u64,
                               z: i32,
                               pts: &[[f32; 2]],
                               u: f32,
                               rgb: [f32; 3],
                               strength: f32| {
        if pts.len() < 2 || strength <= 0.01 {
            return;
        }
        let u = u.clamp(0.0, 1.0);
        let env = ((u / 0.10).min(1.0) * ((1.0 - u) / 0.18).min(1.0)).clamp(0.0, 1.0) * strength;
        if env <= 0.01 {
            return;
        }
        let total: f32 = pts
            .windows(2)
            .map(|sg| (sg[1][0] - sg[0][0]).hypot(sg[1][1] - sg[0][1]))
            .sum();
        if total < 2.0 {
            return;
        }
        let head_s = u * total;
        let tail_px = (total * 0.44).clamp(42.0, 136.0);
        let mut acc = 0.0f32;
        let mut head_pt = pts[0];
        for sg in pts.windows(2) {
            let dx = sg[1][0] - sg[0][0];
            let dy = sg[1][1] - sg[0][1];
            let len = dx.hypot(dy);
            if len < 0.75 {
                acc += len;
                continue;
            }
            let s0 = acc;
            let s1 = acc + len;
            if head_s >= s0 && head_s <= s1 + 0.5 {
                let f = ((head_s - s0) / len).clamp(0.0, 1.0);
                head_pt = [sg[0][0] + dx * f, sg[0][1] + dy * f];
            }
            let c0 = s0.max(head_s - tail_px);
            let c1 = s1.min(head_s);
            if c1 > c0 + 0.5 {
                let f0 = ((c0 - s0) / len).clamp(0.0, 1.0);
                let f1 = ((c1 - s0) / len).clamp(0.0, 1.0);
                let pa = [sg[0][0] + dx * f0, sg[0][1] + dy * f0];
                let pb = [sg[0][0] + dx * f1, sg[0][1] + dy * f1];
                let r0 = (1.0 - (head_s - c0) / tail_px).clamp(0.0, 1.0).powf(1.45);
                let r1 = (1.0 - (head_s - c1) / tail_px).clamp(0.0, 1.0).powf(1.45);
                push_trace(
                    out,
                    id_gen(),
                    z,
                    pa,
                    pb,
                    [rgb[0], rgb[1], rgb[2], 0.92 * env],
                    [1.35, 1.35],
                    [r0, r1],
                    1.95,
                    -1.0,
                    true,
                );
            }
            acc += len;
        }
        push_glow(out, id_gen(), z + 1, head_pt, 6.2, 6.2, [rgb[0], rgb[1], rgb[2], 0.54 * env]);
        push_glow(out, id_gen(), z + 1, head_pt, 2.2, 2.2, [0.94, 0.99, 1.0, 0.92 * env]);
    };

    // -------------------------------------------------------------------------
    // z = -15: Top Beveled Optical Glass Bar (Concept J, edge-to-edge)
    // Quiet machined dark-glass edge at rest (zero arbitrary ping hotspot!);
    // lower chamfer seam catches dynamic light ONLY during real activity.
    // -------------------------------------------------------------------------
    // Independent additive superposition for the top optical glass bar (ZERO `if / else if`
    // mutexes, ZERO 1-frame jumps when a pulse starts or finishes!).
    let ambient_header = (fantasia_energy * (0.28 + 0.05 * (-visual.flow_cycles * std::f32::consts::TAU).sin()))
        .max(ambient_work * 0.16);
    let mut pulse_header = 0.0f32;
    for k in submit_pulses.into_iter().take(submit_pulse_count).flatten() {
        let bell = (k * std::f32::consts::PI).sin().max(0.0).powf(1.2);
        pulse_header = soft_add(pulse_header, bell * 0.34);
    }
    if let Some(k) = breakthrough_pulse {
        let rise = (k / 0.12).min(1.0);
        let tail = (1.0 - k).clamp(0.0, 1.0).powf(1.3);
        pulse_header = soft_add(pulse_header, rise * tail * 0.38);
    }
    for (_, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
        let bell = (u * std::f32::consts::PI).sin().max(0.0);
        pulse_header = soft_add(pulse_header, bell * 0.10);
    }
    let header_activity: f32 = (ambient_header + pulse_header * (1.0 - ambient_header * 0.5)).clamp(0.0, 0.62);
    let header_specular = (0.16 + header_activity).clamp(0.16, 0.78);
    out.push(Layer::new(
        id(),
        -15,
        Placement::Pixels([0.0, 0.0, win.width_px, header_bottom]),
        LayerKind::GlassBar {
            color: pal.header_color,
            specular: header_specular,
            sheen_x,
            bevel_px: 1.4,
        },
    ));
    // Dynamic lower bevel resonance along the header bar ONLY when work/pulse is live.
    if header_activity > 0.04 {
        let seam_rgb = accent_rgb;
        let span = (win.width_px * 0.12).clamp(56.0, 150.0);
        push_trace(
            &mut out,
            id(),
            -14,
            [(divider_x - span).max(0.0), header_bottom - 0.5],
            [divider_x, header_bottom - 0.5],
            [seam_rgb[0], seam_rgb[1], seam_rgb[2], (header_activity * 0.36).min(0.24)],
            [0.40, 0.78],
            [0.0, 0.85],
            1.4,
            -1.0,
            true,
        );
        push_trace(
            &mut out,
            id(),
            -14,
            [divider_x, header_bottom - 0.5],
            [(divider_x + span).min(win.width_px), header_bottom - 0.5],
            [seam_rgb[0], seam_rgb[1], seam_rgb[2], (header_activity * 0.36).min(0.24)],
            [0.78, 0.40],
            [0.85, 0.0],
            1.4,
            -1.0,
            true,
        );
    }

    // Single `[ ◈ Model ▾ ]` rounded frosted optical-glass pill behind the top model button.
    let menu_lit = if rects.menu_open {
        match behavior.menu_open_animating(now) {
            Some(p) => menu_ease_out_cubic(menu_span(p * MENU_OPEN_SECS, (0.0, 0.10))),
            None => 1.0,
        }
    } else if let Some(p) = behavior.menu_close_animating(now) {
        1.0 - menu_ease_out_cubic(menu_span(p * MENU_CLOSE_SECS, (0.08, MENU_CLOSE_SECS)))
    } else {
        0.0
    };
    if let Some(btn) = rects.model_button {
        let px = win.rect_px(btn);
        let pad_x = 7.5;
        let top = (px[1] - 5.0).max(2.0).round();
        let bot = (px[1] + px[3] + 5.5).min(header_bottom - 2.0).round();
        let lerp4 = |a: [f32; 4], b: [f32; 4], u: f32| -> [f32; 4] {
            if u <= 0.0 {
                a
            } else if u >= 1.0 {
                b
            } else {
                [
                    a[0] + (b[0] - a[0]) * u,
                    a[1] + (b[1] - a[1]) * u,
                    a[2] + (b[2] - a[2]) * u,
                    a[3] + (b[3] - a[3]) * u,
                ]
            }
        };
        let pill_fill = lerp4(pal.pill_idle_fill, pal.pill_lit_fill, menu_lit);
        let pill_border = lerp4(pal.pill_idle_border, pal.pill_lit_border, menu_lit);
        let pill_shadow = [
            theme_shadow[0],
            theme_shadow[1],
            theme_shadow[2],
            (theme_shadow[3] * (0.55 + 0.45 * menu_lit)).clamp(0.0, 1.0),
        ];
        out.push(Layer::new(
            id(),
            -12,
            Placement::Pixels([
                (px[0] - pad_x).max(0.0),
                top,
                px[2] + pad_x * 2.0,
                (bot - top).max(win.cell_h),
            ]),
            LayerKind::NotchedFrame {
                color: pill_fill,
                border: pill_border,
                shadow: pill_shadow,
                notch_px: 5.5,
                style: 2,
            },
        ));
    }

    // Integrated top-left sci-fi tool action dock tab (`style == 3`, fused directly onto
    // `[comp_left, comp_top]`) + upward-expanding thin-bordered sci-fi action drawer (`style == 4`)
    // that unfolds smoothly UPWARD out of the docked tab and compresses back down at 0% idle CPU.
    let mut tool_tab_right_foot: Option<f32> = None;
    if let Some(pill) = rects.tool_pill {
        let ppx = win.rect_px(pill);
        let (comp_left, comp_top, comp_right) = if let Some(comp) = rects.composer {
            let cpx = win.rect_px(comp);
            (
                cpx[0] + win.cell_w * 0.5,
                cpx[1] + win.cell_h * 0.5,
                cpx[0] + cpx[2] - win.cell_w * 0.5,
            )
        } else {
            (
                ppx[0] + win.cell_w * 0.5,
                ppx[1] + ppx[3] + 3.0,
                (divider_x - 8.0).max(ppx[0] + ppx[2] + 32.0),
            )
        };
        let tone_accent: [f32; 3] = match rects.tool_pill_tone {
            2 => {
                if visual_theme.is_matrix() {
                    [0.20, 0.96, 0.52]
                } else {
                    [0.22, 0.88, 0.64] // Passed: refined alchemical emerald
                }
            }
            3 => [0.92, 0.34, 0.40], // Failed: crisp coral
            4 => [0.94, 0.72, 0.28], // Warn/Waiting: warm gold
            _ => {
                if visual_theme.is_matrix() {
                    [0.24, 0.94, 0.56]
                } else if visual_theme.is_neon() {
                    [0.34, 0.88, 1.00]
                } else {
                    [0.30, 0.84, 0.96] // Running: cool optical cyan
                }
            }
        };
        let tab_base = if deep_dark {
            [0.012, 0.020, 0.028, 0.96]
        } else if visual_theme.is_matrix() {
            [0.014, 0.042, 0.026, 0.95]
        } else if visual_theme.is_neon() {
            [0.044, 0.040, 0.088, 0.93]
        } else {
            [0.036, 0.064, 0.088, 0.93]
        };
        let tab_fill = [
            (tab_base[0] + tone_accent[0] * 0.036).min(1.0),
            (tab_base[1] + tone_accent[1] * 0.036).min(1.0),
            (tab_base[2] + tone_accent[2] * 0.036).min(1.0),
            tab_base[3],
        ];
        let rim_base = pal.pill_idle_border;
        let tab_border = [
            rim_base[0] * 0.74 + tone_accent[0] * 0.26,
            rim_base[1] * 0.74 + tone_accent[1] * 0.26,
            rim_base[2] * 0.74 + tone_accent[2] * 0.26,
            if rects.tool_pill_open { 0.94 } else { 0.84 },
        ];
        let base_elec: f32 = if visual_theme.is_neon() {
            0.54
        } else if visual_theme.is_matrix() {
            0.40
        } else {
            0.22
        };
        let tab_elec = (base_elec + if rects.tool_pill_open { 0.16 } else { 0.0 }).clamp(0.0, 1.0);

        // Align the tab's 0.75px left optical hairline subpixel-exact onto `comp_left`,
        // and fuse its bottom flush onto `comp_top` (zero floating gap, zero dangling pin!).
        let tab_x = (comp_left - 0.75).max(0.0);
        let tab_top = (ppx[1] - 3.0).max(header_bottom + 2.0);
        let docked_on_comp = comp_top > ppx[1] + win.cell_h * 0.55
            && comp_top - (ppx[1] + ppx[3]) < win.cell_h * 2.2;
        let tab_bot = if docked_on_comp {
            comp_top
        } else {
            ppx[1] + ppx[3] + 3.0
        };
        let tab_h = (tab_bot - tab_top).max(win.cell_h + 2.0);
        let bevel_px = (tab_h * 0.60).clamp(11.0, 20.0);
        let text_right = ppx[0] + ppx[2];
        let tab_right = (text_right + bevel_px + 2.0)
            .min(comp_right - 10.0)
            .max(tab_x + ppx[2] + 6.0);
        let tab_w = (tab_right - tab_x).max(32.0);
        if docked_on_comp {
            tool_tab_right_foot = Some(tab_x + tab_w - 0.75);
        }

        out.push(Layer::new(
            id(),
            -12,
            Placement::Pixels([tab_x, tab_top, tab_w, tab_h]),
            LayerKind::NotchedFrame {
                color: tab_fill,
                border: tab_border,
                shadow: [tone_accent[0], tone_accent[1], tone_accent[2], tab_elec],
                notch_px: bevel_px,
                style: 3,
            },
        ));

        // Upward-expanding thin-bordered sci-fi action drawer (both live open + smooth close retract).
        let drawer_anim: Option<(Rect, f32, bool)> = if let Some(ledger) = rects.tool_pill_ledger {
            let unfold = match behavior.tool_ledger_open_animating(now) {
                Some(p) => menu_ease_out_quint(p).clamp(0.04, 1.0),
                None => 1.0,
            };
            Some((ledger, unfold, false))
        } else if let Some(p) = behavior.tool_ledger_close_animating(now) {
            behavior
                .last_tool_ledger
                .map(|ledger| (ledger, (1.0 - menu_ease_in_out_cubic(p)).clamp(0.0, 1.0), true))
        } else {
            None
        };
        if let Some((ledger, unfold, _closing)) = drawer_anim
            && unfold > 0.015
        {
            let lpx = win.rect_px(ledger);
            // Seat bottom hairline (`drawer_bot - 0.75`) pixel-exact onto tab's top hairline (`tab_top + 0.75`).
            let drawer_bot = tab_top + 1.5;
            let full_top = (lpx[1] - 4.0).max(header_bottom + 4.0);
            let full_h = (drawer_bot - full_top).max(win.cell_h + 6.0);
            let drawer_x = tab_x;
            let max_drawer_w = (comp_right - drawer_x + 0.75)
                .min(divider_x - drawer_x - 6.0)
                .max(tab_w + 8.0);
            let drawer_w = (lpx[0] + lpx[2] - drawer_x + 8.0)
                .max(tab_w + 16.0)
                .min(max_drawer_w);

            let cur_h = (full_h * unfold).max(2.0);
            let cur_top = (drawer_bot - cur_h).max(header_bottom + 2.0);
            let fade = (unfold / 0.22).clamp(0.0, 1.0);
            let drawer_base = if deep_dark {
                [0.008, 0.013, 0.019, 0.96 * fade]
            } else if visual_theme.is_matrix() {
                [0.010, 0.032, 0.020, 0.95 * fade]
            } else if visual_theme.is_neon() {
                [0.032, 0.030, 0.072, 0.94 * fade]
            } else {
                [
                    pal.popover_color[0],
                    pal.popover_color[1],
                    pal.popover_color[2],
                    0.94 * fade,
                ]
            };
            let drawer_border = [
                rim_base[0] * 0.78 + tone_accent[0] * 0.22,
                rim_base[1] * 0.78 + tone_accent[1] * 0.22,
                rim_base[2] * 0.78 + tone_accent[2] * 0.22,
                0.90 * fade,
            ];
            let notch_px = (cur_h * 0.22).clamp(6.0, 12.0);
            out.push(Layer::new(
                id(),
                -11,
                Placement::Pixels([drawer_x, cur_top, drawer_w, cur_h]),
                LayerKind::NotchedFrame {
                    color: drawer_base,
                    border: drawer_border,
                    shadow: [tone_accent[0], tone_accent[1], tone_accent[2], base_elec * fade],
                    notch_px,
                    style: 4,
                },
            ));
            // Subtle rising/compressing horizontal optical borderline sweep during expand/retract.
            if unfold < 0.995 {
                let sweep_a = (1.0 - unfold).powf(0.75) * 0.52 * fade;
                if sweep_a > 0.01 {
                    push_trace(
                        &mut out,
                        id(),
                        -10,
                        [drawer_x + 1.0, cur_top + 0.75],
                        [drawer_x + drawer_w - notch_px, cur_top + 0.75],
                        [tone_accent[0], tone_accent[1], tone_accent[2], sweep_a],
                        [0.85, 0.55],
                        [0.95, 0.35],
                        2.0,
                        -1.0,
                        true,
                    );
                }
            }
        }
    }

    // Silky living-border breakout (`LayerKind::LoopBloom`) directly along the chat
    // composer's top hairline — uses monotonic `visual.silk_time` and smoothly damped
    // `silk_energy` / colors so it NEVER snaps on/off or resets phase when turns finish!
    let live_composer_rail = rects.dotmax_rail.filter(|r| r.width >= 4).map(|r| {
        (
            r,
            rects.dotmax_rail_mode.min(7),
            f32::from(rects.dotmax_rail_intensity) / 255.0,
            f32::from(rects.dotmax_rail_progress) / 255.0,
        )
    }).or_else(|| {
        if rects.loop_ticker.is_some()
            && let Some(comp) = rects.composer
            && comp.width >= 8
        {
            Some((comp, 4u8, 0.72, 0.0))
        } else {
            None
        }
    });
    let active_composer_rail = live_composer_rail.or_else(|| {
        if visual.use_smoothed && visual.silk_energy > 0.004 {
            visual.silk_rect.map(|r| (r, 0u8, visual.silk_energy, 0.0))
        } else {
            None
        }
    });
    if let Some((rail, mode, intensity, progress)) = active_composer_rail {
        let rpx = win.rect_px(rail);
        let (raw_color, raw_accent) = match mode {
            0 => ([0.22, 0.72, 0.86, 0.78], [0.46, 0.90, 0.98, 1.0]),
            1 => ([0.24, 0.82, 0.96, 0.92], [0.62, 0.95, 1.00, 1.0]),
            2 => ([0.24, 0.80, 0.96, 0.95], [0.96, 0.72, 0.30, 1.0]),
            3 => ([0.24, 0.82, 0.94, 0.94], [0.28, 0.94, 0.68, 1.0]),
            4 => ([0.28, 0.78, 0.96, 0.92], [0.96, 0.76, 0.34, 1.0]),
            5 => ([0.22, 0.92, 0.70, 0.96], [0.96, 0.84, 0.44, 1.0]),
            6 => ([0.88, 0.36, 0.40, 0.92], [0.98, 0.66, 0.34, 1.0]),
            _ => ([0.34, 0.64, 0.78, 0.56], [0.48, 0.82, 0.94, 1.0]),
        };
        let color = if visual.use_smoothed { visual.silk_col } else { raw_color };
        let accent = if visual.use_smoothed { visual.silk_acc } else { raw_accent };
        let rail_phase = if visual.use_smoothed { visual.silk_time } else if t > 0.001 { t } else { 0.35 };
        let classic_dotmax = std::env::var("ANGEL_CLASSIC_DOTMAX_RAIL")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        if classic_dotmax {
            let rail_h = (rpx[3] + 1.0).clamp(15.0, 22.0);
            let (rail_x, rail_y, rail_w) = if let Some(comp) = rects.composer {
                let cpx = win.rect_px(comp);
                let comp_top = cpx[1] + win.cell_h * 0.5;
                let comp_left = cpx[0] + win.cell_w * 0.5;
                let comp_right = cpx[0] + cpx[2] - win.cell_w * 0.5;
                let rx = rpx[0].max(comp_left);
                let rw = (comp_right - rx).max(16.0);
                let ry = (comp_top - rail_h * 0.5 - 5.5).max(header_bottom + 2.0);
                (rx, ry, rw)
            } else {
                let ry = (rpx[1] - 1.0).max(header_bottom + 2.0);
                (rpx[0], ry, rpx[2])
            };
            let rail_mid_y = rail_y + rail_h * 0.5;
            let rail_right = rail_x + rail_w;
            out.push(Layer::new(
                id(),
                -7,
                Placement::Pixels([rail_x, rail_y, rail_w, rail_h]),
                LayerKind::DotmaxRail {
                    mode,
                    color,
                    accent,
                    phase: rail_phase,
                    intensity,
                    progress,
                },
            ));
            if has_side_column && divider_x > rail_right - 4.0 && divider_x - rail_right < 48.0 {
                if divider_x > rail_right + 1.0 {
                    push_stroke(
                        &mut out,
                        id(),
                        -8,
                        [rail_right - 1.0, rail_mid_y],
                        [divider_x, rail_mid_y],
                        [0.44, 0.74, 0.86, 0.36],
                        0.70,
                        0.4,
                        false,
                    );
                }
                push_via_dot(
                    &mut out,
                    &mut id,
                    -8,
                    [divider_x, rail_mid_y],
                    [0.48, 0.82, 0.94],
                    if mode == 0 || mode == 7 { 0.44 } else { 0.72 },
                );
            }
        } else {
            // Default: silky living-border breakout seated pixel-exact ON `comp_top`
            // (`y_base = lh - 2.0` aligns directly with the composer's top hairline seam!).
            let bloom_h = (win.cell_h * 2.20).clamp(40.0, 54.0);
            let (rail_x, rail_y, rail_w, seam_y) = if let Some(comp) = rects.composer {
                let cpx = win.rect_px(comp);
                let comp_top = cpx[1] + win.cell_h * 0.5;
                let comp_left = cpx[0] + win.cell_w * 0.5;
                let comp_right = cpx[0] + cpx[2] - win.cell_w * 0.5;
                let rx = tool_tab_right_foot
                    .map(|foot| foot.clamp(comp_left, (comp_right - 32.0).max(comp_left)))
                    .unwrap_or(comp_left);
                let rw = (comp_right - rx).max(32.0);
                let ry = (comp_top - bloom_h + 2.0).max(header_bottom + 2.0);
                (rx, ry, rw, comp_top)
            } else {
                let seam_y = rpx[1] + rpx[3] * 0.5;
                let ry = (seam_y - bloom_h + 2.0).max(header_bottom + 2.0);
                (rpx[0], ry, rpx[2], seam_y)
            };
            let rail_right = rail_x + rail_w;
            let bp = pal.bloom_primary;
            let ba = pal.bloom_accent;
            let (bloom_col, bloom_acc) = if visual_theme.is_neon() || visual_theme.is_matrix() {
                (
                    [bp[0], bp[1], bp[2], color[3]],
                    if mode == 6 {
                        accent
                    } else {
                        [ba[0], ba[1], ba[2], 1.0]
                    },
                )
            } else {
                (color, accent)
            };
            let hairline_only = matches!(
                crate::ui::hud::border_bloom(),
                crate::ui::hud::BorderBloom::Hairline
            );
            let base_silk = if visual.use_smoothed {
                visual.silk_energy
            } else {
                match mode {
                    0 => (intensity * 0.36).clamp(0.14, 0.32),
                    7 => (intensity * 0.24).clamp(0.10, 0.24),
                    _ => (0.48 + intensity * 0.46).clamp(0.42, 0.96),
                }
            };
            // Smooth bell-shaped submit ripple layered independently on top (ZERO hard cliff!).
            let mut submit_silk = 0.0f32;
            for k in submit_pulses.into_iter().take(submit_pulse_count).flatten() {
                submit_silk = soft_add(submit_silk, (k * std::f32::consts::PI).sin().max(0.0) * 0.26);
            }
            let live_breath = soft_add(fantasia_energy.max(ambient_work * 0.85), submit_silk);
            let breath_gate = if mode == 0 || mode == 7 {
                1.0
            } else {
                (0.28 + 0.72 * live_breath).clamp(0.28, 1.0)
            };
            let energy = if hairline_only {
                (0.04 * (base_silk / 0.20).min(1.0)).clamp(0.0, 0.04)
            } else {
                (base_silk * breath_gate * motion_scale).clamp(0.0, 0.96)
            };
            if energy > 0.004 {
                out.push(Layer::new(
                    id(),
                    -7,
                    Placement::Pixels([rail_x, rail_y, rail_w, bloom_h]),
                    LayerKind::LoopBloom {
                        color: bloom_col,
                        accent: bloom_acc,
                        phase: rail_phase,
                        progress,
                        energy,
                    },
                ));
            }
            // Weld the composer's silky border hairline cleanly into the center vertical divider seam.
            if has_side_column && divider_x > rail_right - 4.0 && divider_x - rail_right < 48.0 {
                if divider_x > rail_right + 1.0 {
                    push_stroke(
                        &mut out,
                        id(),
                        -8,
                        [rail_right - 1.0, seam_y],
                        [divider_x, seam_y],
                        [pal.pcb_dim[0], pal.pcb_dim[1], pal.pcb_dim[2], 0.38],
                        0.72,
                        0.4,
                        false,
                    );
                }
                push_via_dot(
                    &mut out,
                    &mut id,
                    -8,
                    [divider_x, seam_y],
                    pal.card_accent_rgb,
                    if mode == 0 || mode == 7 { 0.44 } else { 0.76 },
                );
            }
        }
    }

    // Single ultra-clean etched center vertical hairline seam (zero double border).
    // When a running loop docks its quiet telemetry strip beneath the header, draw one
    // calm flat etched hairline (zero wavy top-bar action) and weld `divider_x` cleanly.
    let body_top = rects.loop_ticker.map_or(header_bottom, |tk| {
        let tpx = win.rect_px(tk);
        (tpx[1] + tpx[3] - 2.0).max(header_bottom)
    });
    if rects.loop_ticker.is_some() {
        push_stroke(
            &mut out,
            id(),
            -14,
            [0.0, body_top],
            [win.width_px, body_top],
            [pal.etched_quiet[0], pal.etched_quiet[1], pal.etched_quiet[2], 0.34],
            0.85,
            0.40,
            false,
        );
    }
    if has_side_column {
        push_stroke(
            &mut out,
            id(),
            -14,
            [divider_x, body_top],
            [divider_x, win.height_px],
            [pal.etched_quiet[0], pal.etched_quiet[1], pal.etched_quiet[2], 0.30],
            0.85,
            0.45,
            false,
        );
        if rects.loop_ticker.is_some() {
            push_via_dot(&mut out, &mut id, -11, [divider_x, body_top], pal.card_accent_rgb, 0.64);
        }
    }

    // -------------------------------------------------------------------------
    // Borderless Lower-Right Subsurface Frozen-Lake Orrery (z = -30, -20, -10)
    // -------------------------------------------------------------------------

    let mut core_center = None;
    let mut read_center = None;
    if rects.orrery_borderless
        && let Some(orrery_rect) = rects.orrery_canvas
    {
        let opx = win.rect_px(orrery_rect);
        let core = cell_star_px(orrery_rect, OrreryNode::Core);
        let read = cell_star_px(orrery_rect, OrreryNode::Read);
        let build = cell_star_px(orrery_rect, OrreryNode::Build);
        let verify = cell_star_px(orrery_rect, OrreryNode::Verify);
        let net = cell_star_px(orrery_rect, OrreryNode::Net);
        let mem = cell_star_px(orrery_rect, OrreryNode::Mem);
        core_center = Some(core);
        read_center = Some(read);

        let pos_of = |n: OrreryNode| match n {
            OrreryNode::Core => core,
            OrreryNode::Read => read,
            OrreryNode::Build => build,
            OrreryNode::Verify => verify,
            OrreryNode::Net => net,
            OrreryNode::Mem => mem,
        };

        // Determine smoothly damped edge heat (in live mode) so edges NEVER snap on/off.
        let active_node = behavior.active_node;
        let prev_node = behavior.prev_node;
        let routes: [(OrreryNode, OrreryNode); 5] = [
            (OrreryNode::Core, OrreryNode::Read),
            (OrreryNode::Core, OrreryNode::Build),
            (OrreryNode::Build, OrreryNode::Verify),
            (OrreryNode::Core, OrreryNode::Net),
            (OrreryNode::Core, OrreryNode::Mem),
        ];
        let edge_hot = |a: OrreryNode, b: OrreryNode| -> f32 {
            if visual.use_smoothed
                && let Some(idx) = routes.iter().position(|&(ra, rb)| ra == a && rb == b)
            {
                return visual.edge_heat[idx];
            }
            let direct = (active_node == b && (prev_node == a || a == OrreryNode::Core))
                || (active_node == a && prev_node == b);
            if direct && (active_work || transition_pulse_count > 0 || breakthrough_pulse.is_some())
            {
                return 1.0;
            }
            if active_node == OrreryNode::Verify
                && ((a == OrreryNode::Core && b == OrreryNode::Build)
                    || (a == OrreryNode::Build && b == OrreryNode::Verify))
                && (active_work || breakthrough_pulse.is_some())
            {
                return 0.92;
            }
            if behavior.node_visits[b.index()] > 0 && a == OrreryNode::Core {
                return 0.30;
            }
            0.0
        };

        // --- z = -30: UNDER THE ICE — Subsurface Glows & Active Subsurface Traces ---

        // Reference Concept J central hub architecture:
        // - Every trace starts cleanly outside Core's 16px optical halo moat (never stabbing the star center)
        // - Core -> READ: vertical up from Core moat then 45° up-right into READ orb
        // - Core -> BUILD: horizontal right from Core moat -> 45° up-right -> horizontal into left of BUILD
        //   (paired with upper 45° -> horizontal companion rail forming Parallelogram Eye #1)
        // - BUILD -> VERIFY: upper 45° -> horizontal rail (gold) + lower horizontal -> 45° rail (mint)
        //   forming Parallelogram Eye #2
        // - Core -> MEM: dead horizontal right from Core moat
        // - Core -> NET: horizontal right from Core moat clearing "Core" label -> 45° down-right into NET
        let moat = 16.0f32;
        let route_pts = |from: OrreryNode, to: OrreryNode| -> Vec<[f32; 2]> {
            let a = pos_of(from);
            let b = pos_of(to);
            match (from, to) {
                (OrreryNode::Core, OrreryNode::Read) => {
                    let start = [a[0], a[1] - moat];
                    let dx = (b[0] - start[0]).max(0.0);
                    let dy = (start[1] - b[1]).max(0.0);
                    if dx > 4.0 && dy > dx + 4.0 {
                        vec![start, [start[0], b[1] + dx], b]
                    } else {
                        chamfer_45(start, b)
                    }
                }
                (OrreryNode::Core, OrreryNode::Build) => {
                    let start = [a[0] + moat, a[1] - 4.0];
                    let entry = [b[0] - 10.0, b[1]];
                    let dx = (entry[0] - start[0]).max(0.0);
                    let dy = (start[1] - entry[1]).max(0.0);
                    if dx > dy + 4.0 && dy > 4.0 {
                        // Horizontal right out of Core moat, true 45° climb, short horizontal into BUILD
                        // (100% clearing the "BUILD" label underneath).
                        let p1 = [entry[0] - dy, start[1]];
                        vec![start, p1, entry, b]
                    } else if dx > 4.0 && dy > 4.0 {
                        let diag = dx.min(dy);
                        let p1 = [start[0] + (dx - diag) * 0.5, start[1]];
                        let p2 = [p1[0] + diag, start[1] - diag];
                        vec![start, p1, p2, b]
                    } else {
                        chamfer_45(start, b)
                    }
                }
                (OrreryNode::Build, OrreryNode::Verify) => {
                    // Upper rail of Parallelogram Eye #2: 45° up-right from BUILD -> horizontal right into VERIFY.
                    let start = [a[0] + 5.0, a[1] - 3.0];
                    let dx = (b[0] - start[0]).max(0.0);
                    let dy = (start[1] - b[1]).max(0.0);
                    if dx > dy + 4.0 && dy > 4.0 {
                        vec![start, [start[0] + dy, b[1]], b]
                    } else if dx > 4.0 && dy > dx + 4.0 {
                        let lead_v = (dy - dx) * 0.45;
                        let p1 = [start[0], start[1] - lead_v];
                        let p2 = [b[0], p1[1] - dx];
                        vec![start, p1, p2, b]
                    } else {
                        chamfer_45(start, b)
                    }
                }
                (OrreryNode::Core, OrreryNode::Mem) => {
                    vec![[a[0] + moat, a[1]], b]
                }
                (OrreryNode::Core, OrreryNode::Net) => {
                    let start = [a[0] + moat - 1.0, a[1] + 9.0];
                    let dx = (b[0] - start[0]).max(0.0);
                    let dy = (b[1] - start[1]).max(0.0);
                    if dx > dy + 6.0 && dy > 6.0 {
                        // Sleek horizontal bus clearing "Core" label, then true 45° down-right into NET.
                        vec![start, [b[0] - dy, start[1]], b]
                    } else if dx > 6.0 && dy > 6.0 {
                        let diag = dx.min(dy);
                        let p1 = [start[0] + (dx - diag).max(10.0).min(dx), start[1]];
                        let p2 = [b[0], (p1[1] + (b[0] - p1[0])).min(b[1])];
                        vec![start, p1, p2, b]
                    } else {
                        chamfer_45(start, b)
                    }
                }
                _ => chamfer_45(a, b),
            }
        };

        for (from, to) in routes {
            let hot = edge_hot(from, to);
            let pts = route_pts(from, to);
            let rgb = orrery_node_rgb(to);
            // 1. Continuous slow ambient current under the ice — NEVER paused or cancelled when
            //    a transition comet fires!
            if hot > 0.04 {
                let flow_a = (hot * 0.22 * (0.35 + 0.65 * ambient_work)).min(0.30);
                if ambient_work > 0.01 {
                    push_flow_polyline(
                        &mut out,
                        &mut id,
                        -29,
                        &pts,
                        [rgb[0], rgb[1], rgb[2], flow_a],
                        [1.00, 1.22],
                        [0.54, 0.82],
                        3.6,
                        -visual.flow_cycles + to.index() as f32 * 0.21,
                    );
                } else {
                    push_gradient_polyline(
                        &mut out,
                        &mut id,
                        -29,
                        &pts,
                        [rgb[0], rgb[1], rgb[2], flow_a],
                        [1.00, 1.22],
                        [0.54, 0.82],
                        3.6,
                        None,
                        true,
                    );
                }
            }
            // 2. Every concurrent node -> node transition comet layers independently ON TOP of
            //    its own edge without disturbing the continuous ambient stream or sibling edges!
            for (t_from, t_to, tp) in transition_pulses.into_iter().take(transition_pulse_count).flatten() {
                if (t_from == from && t_to == to) || (from == OrreryNode::Core && t_to == to) {
                    push_reactive_comet(&mut out, &mut id, -28, &pts, tp, rgb, 0.62);
                }
            }
        }

        // Subsurface star node halos (`z = -30`) — smoothly damped continuous envelopes +
        // independent soft-saturating resonance for EVERY arriving pulse!
        for node in OrreryNode::ALL {
            let p = pos_of(node);
            let rgb = orrery_node_rgb(node);
            let is_core = node == OrreryNode::Core;
            let is_active = node == active_node && (active_work || breakthrough_pulse.is_some());
            let is_verify_bloom = node == OrreryNode::Verify && breakthrough_pulse.is_some();
            let visited = behavior.node_visits[node.index()] > 0;
            let n_heat = if visual.use_smoothed {
                visual.node_heat[node.index()]
            } else if is_active || is_verify_bloom {
                1.0
            } else if visited {
                0.42
            } else {
                0.0
            };

            let mut core_react = 0.0f32;
            if is_core {
                for k in submit_pulses.into_iter().take(submit_pulse_count).flatten() {
                    let b = (1.0 - (k - 0.78).abs() * 3.5).clamp(0.0, 1.0);
                    core_react = soft_add(core_react, b * b);
                }
                for (_, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                    if (0.56..=0.98).contains(&u) {
                        let d = (u - 0.72).abs() / 0.24;
                        let b = (1.0 - d).clamp(0.0, 1.0).powi(2);
                        core_react = soft_add(core_react, b * 0.90);
                    }
                }
            }

            let flow_breath = 1.0
                + 0.05
                    * ambient_work.max(fantasia_energy)
                    * ((-visual.flow_cycles * std::f32::consts::TAU) + node.index() as f32 * 0.9).sin();
            let (halo_r, halo_a, star_arm, star_a) = if is_core {
                let boost = (1.0 + core_react * 0.36) * flow_breath;
                (
                    (20.0 + 8.0 * ambient_work) * boost,
                    (0.10 + 0.07 * ambient_work) + core_react * 0.18,
                    (9.5 + 2.0 * ambient_work) * boost,
                    (0.52 + 0.22 * ambient_work + core_react * 0.26).min(0.88),
                )
            } else {
                let breath = 1.0 + (flow_breath - 1.0) * n_heat;
                (
                    (12.0 + 18.0 * n_heat) * breath,
                    0.05 + 0.13 * n_heat,
                    (3.0 + 8.5 * n_heat) * breath,
                    0.26 + 0.48 * n_heat,
                )
            };

            // Restrained diffused subsurface bloom (under the ice).
            push_glow(
                &mut out,
                id(),
                -30,
                p,
                halo_r,
                halo_r * 0.86,
                [rgb[0], rgb[1], rgb[2], halo_a],
            );
            // Independent translucent resonance rings around Core — EVERY arriving panel pulse
            // emits its own ripple in its own color so overlapping clicks shimmer together!
            if is_core {
                for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                    if !(0.56..=0.98).contains(&u) {
                        continue;
                    }
                    let d = (u - 0.72).abs() / 0.24;
                    let pb = (1.0 - d).clamp(0.0, 1.0).powi(2);
                    if pb <= 0.02 {
                        continue;
                    }
                    let ring_rgb = match route {
                        crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane: 2 } => [1.0, 0.80, 0.38],
                        _ => pal.card_accent_rgb,
                    };
                    let ring_u = ((u - 0.56) / 0.42).clamp(0.0, 1.0);
                    let ring_r = 14.0 + ring_u * 24.0;
                    push_glow(
                        &mut out,
                        id(),
                        -28,
                        p,
                        ring_r,
                        ring_r * 0.90,
                        [ring_rgb[0], ring_rgb[1], ring_rgb[2], 0.26 * pb],
                    );
                }
            }
            // Tight inner star radiance.
            push_glow(
                &mut out,
                id(),
                -28,
                p,
                halo_r * 0.25,
                halo_r * 0.25,
                [
                    (rgb[0] * 0.55 + 0.45).min(1.0),
                    (rgb[1] * 0.55 + 0.45).min(1.0),
                    (rgb[2] * 0.55 + 0.45).min(1.0),
                    (halo_a * 0.90).min(0.42),
                ],
            );
            // Concept J node visual hierarchy:
            // - Core, active/visited BUILD, and active/visited VERIFY render as crisp 4-point
            //   crystalline diffraction stars.
            // - READ, MEM, NET (and dormant BUILD/VERIFY) render as smooth luminous glass orbs
            //   (quiet at idle, brightening dynamically when visited/active).
            let is_star_node = is_core
                || (matches!(node, OrreryNode::Build | OrreryNode::Verify) && n_heat > 0.12);
            if is_star_node {
                push_star(&mut out, &mut id, -27, p, star_arm, rgb, star_a);
            } else {
                let orb_r = 3.6 + 2.4 * n_heat;
                let orb_a = 0.46 + 0.46 * n_heat;
                push_orb(&mut out, &mut id, -27, p, orb_r, rgb, orb_a);
            }
        }

        // Optional live subagent / GraphSnapshot companion stars softly under the ice.
        if let Some(snap) = graph.filter(|s| !s.nodes.is_empty()) {
            let shown = snap.nodes.len().min(6);
            for (idx, gnode) in snap.nodes.iter().take(shown).enumerate() {
                let angle = -0.8 + idx as f32 * 0.52;
                let r = 46.0 + (idx % 2) as f32 * 18.0;
                let p = [core[0] + angle.cos() * r, core[1] + angle.sin() * r * 0.72];
                let c = phase_color(gnode.phase);
                push_glow(&mut out, id(), -29, p, 14.0, 14.0, [c[0], c[1], c[2], 0.35]);
                push_glow(&mut out, id(), -27, p, 4.5, 4.5, [1.0, 0.98, 0.95, 0.72]);
            }
        }

        // --- z = -20: THE FROZEN GLASS SLAB (Translucent Frost Diffuser over z = -30) ---
        // Spans the entire right column beneath the top beveled glass bar in Frost / Neon / Matrix;
        // omitted in Deep Dark so the borderless Orrery floats over pure pitch black (#000000).
        if let Some((rs_col, rs_frost, rs_depth)) = pal.right_slab {
            let slab_x = divider_x;
            let slab_y = body_top;
            let slab_w = (win.width_px - slab_x).max(1.0);
            let slab_h = (win.height_px - slab_y).max(1.0);
            out.push(Layer::new(
                id(),
                -20,
                Placement::Pixels([slab_x, slab_y, slab_w, slab_h]),
                LayerKind::FrostSlab {
                    color: rs_col,
                    frost: rs_frost,
                    depth: rs_depth,
                    focus: [
                        ((core[0] - slab_x) / slab_w).clamp(0.0, 1.0),
                        ((core[1] - slab_y) / slab_h).clamp(0.0, 1.0),
                    ],
                },
            ));
        }

        // --- z = -10: ETCHED TOP-SURFACE 45°-CHAMFERED PCB TRACES (Concept J) ---
        let etched_dim = pal.etched_dim;
        let etched_quiet = pal.etched_quiet;

        for (from, to) in routes {
            let pts = route_pts(from, to);
            let hot = edge_hot(from, to);
            push_gradient_polyline(
                &mut out,
                &mut id,
                -10,
                &pts,
                etched_dim,
                [0.90, 0.75],
                [0.86, 0.68],
                0.75,
                None,
                false,
            );
            if hot > 0.06 {
                let rgb = orrery_node_rgb(to);
                let top_a = (hot * 0.38 * (0.35 + 0.65 * ambient_work)).min(0.44);
                if ambient_work > 0.01 {
                    push_flow_polyline(
                        &mut out,
                        &mut id,
                        -9,
                        &pts,
                        [rgb[0], rgb[1], rgb[2], top_a],
                        [0.76, 0.90],
                        [0.52, 0.82],
                        1.25,
                        -visual.flow_cycles + to.index() as f32 * 0.21,
                    );
                } else {
                    push_gradient_polyline(
                        &mut out,
                        &mut id,
                        -9,
                        &pts,
                        [rgb[0], rgb[1], rgb[2], top_a],
                        [0.76, 0.90],
                        [0.52, 0.82],
                        1.25,
                        None,
                        true,
                    );
                }
            }
        }

        // Parallelogram Eye #1 upper etched rail: Core moat -> 45° up-right -> horizontal into BUILD.
        let cb_up_start = [core[0] + moat - 5.0, core[1] - 10.0];
        let cb_up_y = build[1] - 5.0;
        let cb_up_dy = (cb_up_start[1] - cb_up_y).max(0.0);
        let cb_up_pts = if build[0] - 10.0 > cb_up_start[0] + cb_up_dy + 4.0 && cb_up_dy > 4.0 {
            vec![
                cb_up_start,
                [cb_up_start[0] + cb_up_dy, cb_up_y],
                [build[0] - 8.0, cb_up_y],
            ]
        } else {
            chamfer_45(cb_up_start, [build[0] - 8.0, cb_up_y])
        };
        push_gradient_polyline(
            &mut out,
            &mut id,
            -10,
            &cb_up_pts,
            etched_quiet,
            [0.76, 0.66],
            [0.78, 0.58],
            0.55,
            None,
            false,
        );

        // Quiet stacked companion rail beneath Core -> MEM feathering softly into dark ice.
        let mem_sub_pts = [
            [core[0] + moat, core[1] + 4.5],
            [core[0] + (mem[0] - core[0]) * 0.56, core[1] + 4.5],
        ];
        push_gradient_polyline(
            &mut out,
            &mut id,
            -10,
            &mem_sub_pts,
            etched_quiet,
            [0.72, 0.36],
            [0.72, 0.0],
            0.48,
            None,
            false,
        );

        // Parallelogram Eye #2 lower rail (BUILD -> VERIFY mint bridge):
        // leaves BUILD horizontally right -> climbs true 45° up-right into VERIFY!
        let bv_low_start = [build[0] + 8.0, build[1] + 3.0];
        let bv_low_end = [verify[0] - 6.0, verify[1] + 5.0];
        let bv_dx = (bv_low_end[0] - bv_low_start[0]).max(0.0);
        let bv_dy = (bv_low_start[1] - bv_low_end[1]).max(0.0);
        let bv_pts: Vec<[f32; 2]> = if bv_dx > bv_dy + 4.0 && bv_dy > 4.0 {
            vec![
                bv_low_start,
                [bv_low_end[0] - bv_dy, bv_low_start[1]],
                bv_low_end,
                verify,
            ]
        } else {
            let bv_main = route_pts(OrreryNode::Build, OrreryNode::Verify);
            if bv_main.len() == 4 {
                let off = 5.0f32;
                let m = off * 0.414_213_57;
                vec![
                    [bv_main[0][0] + off, bv_main[0][1]],
                    [bv_main[1][0] + off, bv_main[1][1] + m],
                    [bv_main[2][0] + off, bv_main[2][1] + m],
                    [bv_main[3][0] + off, bv_main[3][1]],
                ]
            } else {
                vec![bv_low_start, verify]
            }
        };
        let bv_hot = edge_hot(OrreryNode::Build, OrreryNode::Verify);
        push_gradient_polyline(
            &mut out,
            &mut id,
            -10,
            &bv_pts,
            etched_quiet,
            [0.76, 0.68],
            [0.74, 0.66],
            0.55,
            None,
            false,
        );
        if bv_hot > 0.06 {
            let bv_a = (bv_hot * 0.62 * (0.35 + 0.65 * ambient_work)).min(0.62);
            if ambient_work > 0.01 {
                push_flow_polyline(
                    &mut out,
                    &mut id,
                    -9,
                    &bv_pts,
                    [0.24, 0.94, 0.66, bv_a],
                    [0.92, 1.18],
                    [0.60, 1.05],
                    2.1,
                    -visual.flow_cycles + 0.35,
                );
            } else {
                push_gradient_polyline(
                    &mut out,
                    &mut id,
                    -9,
                    &bv_pts,
                    [0.24, 0.94, 0.66, bv_a],
                    [0.92, 1.18],
                    [0.60, 1.05],
                    2.1,
                    None,
                    true,
                );
            }
        }

        // Delicate architectural etched PCB fan-outs & hub roots (reference Concept J detail):
        // every trace clears all node labels cleanly and feathers smoothly to 0% alpha into obsidian ice.
        // Note: VERIFY's horizontal centerline, MEM's horizontal centerline, and Core's right-lower
        // root are promoted into live whisper-thin peripheral return threads immediately below.
        let right_edge = (opx[0] + opx[2] - 4.0).min(win.width_px - 4.0);
        let fan_r_verify = (verify[0] + 42.0).min(right_edge - 14.0);
        let fan_r_mem = (mem[0] + 40.0).min(right_edge - 14.0);
        let fan_stubs: Vec<Vec<[f32; 2]>> = vec![
            // VERIFY delicate flanking whiskers (framing the live VERIFY return thread)
            vec![
                [verify[0] + 10.0, verify[1] - 4.0],
                [verify[0] + 21.0, verify[1] - 15.0],
                [fan_r_verify, verify[1] - 15.0],
            ],
            vec![
                [verify[0] + 7.0, verify[1] + 8.0],
                [verify[0] + 20.0, verify[1] + 21.0],
                [fan_r_verify, verify[1] + 21.0],
            ],
            // MEM delicate flanking fork whiskers (framing the live MEM return thread)
            vec![
                [mem[0] + 6.0, mem[1] - 5.0],
                [mem[0] + 19.0, mem[1] - 18.0],
                [fan_r_mem, mem[1] - 18.0],
            ],
            vec![
                [mem[0] + 6.0, mem[1] + 5.0],
                [mem[0] + 19.0, mem[1] + 18.0],
                [fan_r_mem, mem[1] + 18.0],
            ],
            // Delicate twin upward etched whiskers above BUILD
            vec![
                [build[0] - 2.5, build[1] - 11.0],
                [build[0] - 2.5, build[1] - 26.0],
                [build[0] - 14.0, build[1] - 37.5],
                [build[0] - 14.0, build[1] - 54.0],
            ],
            vec![
                [build[0] + 2.5, build[1] - 11.0],
                [build[0] + 2.5, build[1] - 26.0],
                [build[0] + 14.0, build[1] - 37.5],
                [build[0] + 14.0, build[1] - 54.0],
            ],
            // Delicate lower Core circuit roots starting outside Core's halo moat (100% clear of "Core" text!)
            vec![
                [core[0] - 12.0, core[1] + 10.0],
                [core[0] - 26.0, core[1] + 24.0],
                [core[0] - 26.0, (core[1] + 56.0).min(win.height_px - 28.0)],
            ],
            vec![
                [core[0] + 14.0, core[1] + 12.0],
                [core[0] + 36.0, core[1] + 34.0],
                [core[0] + 36.0, (core[1] + 54.0).min(win.height_px - 28.0)],
            ],
        ];
        for stub in &fan_stubs {
            push_gradient_polyline(
                &mut out,
                &mut id,
                -10,
                stub,
                etched_quiet,
                [0.72, 0.34],
                [0.64, 0.0],
                0.48,
                None,
                false,
            );
        }

        // ---------------------------------------------------------------------
        // Whisper-Thin Peripheral Return Circuit Bus:
        // Every Orrery node (READ / VERIFY / BUILD / MEM / NET / Core) extends
        // a razor-thin 45°-chamfered circuit thread out to the right & bottom
        // window perimeter rail, turns cleanly around the bottom-right 45° corner,
        // and welds straight into the bottom border of the main chat bar — closing
        // the full feedback loop so verified tasks, finished tools, and streaming
        // model responses glide smoothly back into the chat bar!
        // ---------------------------------------------------------------------
        if let Some(comp) = rects.composer {
            let cpx = win.rect_px(comp);
            let comp_left = (cpx[0] + win.cell_w * 0.5).round();
            let comp_right = (cpx[0] + cpx[2] - win.cell_w * 0.5).round();
            let comp_bot = (cpx[1] + cpx[3] - win.cell_h * 0.5).round();
            let rail_r_x = (win.width_px - 10.0)
                .max(verify[0].max(mem[0]) + 18.0)
                .min(win.width_px - 4.0)
                .round();
            let rail_b_y = ((comp_bot + win.height_px) * 0.5)
                .clamp(comp_bot + 12.0, (win.height_px - 8.0).max(comp_bot + 10.0))
                .round();
            let corner_c = 16.0f32.min((rail_b_y - mem[1]).max(8.0) * 0.45);
            let step_h = (rail_b_y - comp_bot).max(6.0);
            let weld_x = (comp_right - 56.0).max(comp_left + 48.0).round();
            let step_foot_x = (weld_x + step_h).min(core[0] - 20.0).round();

            if rail_r_x > verify[0] + 16.0 && rail_b_y > comp_bot + 5.0 && step_foot_x < rail_r_x - corner_c - 12.0 {
                // Ghost tracers: ZERO static lines are drawn at rest — the thin node-to-border
                // tracers, perimeter border flow, and chatbox return weld remain 100% invisible
                // until a live completion / verification / model-response pulse travels through!
                let (pulses, pulse_count) = behavior.active_return_pulses(now);
                if pulse_count > 0 {
                    // 1. READ -> climbs 45° cleanly between "READ" & "VERIFY" labels -> top of right rail
                    let read_top_y = (read[1].min(verify[1]) - 54.0).max(body_top + 16.0).round();
                    let read_elbow_x = (read[0] + 18.0).min(rail_r_x - 32.0);
                    let read_climb = (read[1] - read_top_y)
                        .max(0.0)
                        .min((rail_r_x - 24.0 - read_elbow_x).max(0.0));
                    let read_lane_y = (read[1] - read_climb).round();
                    let read_join_y = (read_lane_y + 12.0).min(verify[1] - 12.0);
                    let read_thread: Vec<[f32; 2]> = vec![
                        [read[0] + 6.0, read[1]],
                        [read_elbow_x, read[1]],
                        [read_elbow_x + read_climb, read_lane_y],
                        [rail_r_x - (read_join_y - read_lane_y).max(4.0), read_lane_y],
                        [rail_r_x, read_join_y],
                    ];

                    // 2. VERIFY -> straight horizontal out to right rail -> 45° down-right join
                    let verify_j = 12.0f32.min((rail_r_x - verify[0] - 10.0).max(4.0));
                    let verify_join_y = (verify[1] + verify_j).min(rail_b_y - corner_c - 12.0);
                    let verify_thread: Vec<[f32; 2]> = vec![
                        [verify[0] + 7.0, verify[1]],
                        [rail_r_x - verify_j, verify[1]],
                        [rail_r_x, verify_join_y],
                    ];

                    // 3. BUILD -> leaves lower-right star center cleanly at 45° clearing bv_pts above
                    //    & "BUILD" label below -> horizontal out to right border rail
                    let build_lane_y = (build[1] + 9.0).round();
                    let build_j = 12.0f32.min((rail_r_x - build[0] - 16.0).max(4.0));
                    let build_join_y = (build_lane_y + build_j).min(rail_b_y - corner_c - 10.0);
                    let build_thread: Vec<[f32; 2]> = vec![
                        [build[0] + 3.0, build[1] + 3.0],
                        [build[0] + 9.0, build_lane_y],
                        [rail_r_x - build_j, build_lane_y],
                        [rail_r_x, build_join_y],
                    ];

                    // 4. MEM -> straight horizontal above "MEM" label -> 45° down-right onto right rail
                    let mem_j = 12.0f32.min((rail_r_x - mem[0] - 10.0).max(4.0));
                    let mem_join_y = (mem[1] + mem_j).min(rail_b_y - corner_c - 4.0);
                    let mem_thread: Vec<[f32; 2]> = vec![
                        [mem[0] + 6.0, mem[1]],
                        [rail_r_x - mem_j, mem[1]],
                        [rail_r_x, mem_join_y],
                    ];

                    // 5. NET -> clears "NET" label on right -> drops at 45° cleanly into bottom rail
                    let net_drop = (rail_b_y - (net[1] + 3.0)).max(12.0);
                    let net_d1 = (net_drop * 0.38).clamp(8.0, 22.0);
                    let net_d2 = (net_drop * 0.22).clamp(6.0, 12.0);
                    let net_clear_x = (net[0] + 22.0).min(rail_r_x - corner_c - net_d1 - 8.0);
                    let net_vert_x = net_clear_x + net_d1;
                    let net_join_x = (net_vert_x - net_d2).max(step_foot_x + 24.0);
                    let net_thread: Vec<[f32; 2]> = vec![
                        [net[0] + 6.0, net[1] + 3.0],
                        [net_clear_x, net[1] + 3.0],
                        [net_vert_x, net[1] + 3.0 + net_d1],
                        [net_vert_x, rail_b_y - net_d2],
                        [net_join_x, rail_b_y],
                    ];

                    // 6. Core -> delicate right-lower root clearing "Core" label -> 45° into bottom rail
                    let core_vert_x = core[0] + 26.0;
                    let core_d2 = 10.0f32.min(((rail_b_y - (core[1] + 24.0)) * 0.4).max(4.0));
                    let core_join_x = (core_vert_x - core_d2).max(step_foot_x + 12.0);
                    let core_thread: Vec<[f32; 2]> = vec![
                        [core[0] + 12.0, core[1] + 10.0],
                        [core_vert_x, core[1] + 24.0],
                        [core_vert_x, (rail_b_y - core_d2).max(core[1] + 26.0)],
                        [core_join_x, rail_b_y],
                    ];

                    let chat_tail_x = (comp_left + 14.0).min(weld_x - 24.0);

                    // Helper: materialize a ghostly whisper-thin tracer window + focused photonic
                    // comet smoothly gliding around 45° corners, melting back to 0% once passed.
                    let push_ghost_return_comet =
                        |out: &mut Vec<Layer>,
                         id_gen: &mut dyn FnMut() -> u64,
                         pts: &[[f32; 2]],
                         u: f32,
                         rgb: [f32; 3]| {
                            let total: f32 = pts
                                .windows(2)
                                .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
                                .sum();
                            if total < 2.0 {
                                return;
                            }
                            let env = ((u / 0.07).min(1.0) * ((1.0 - u) / 0.14).min(1.0))
                                .clamp(0.0, 1.0);
                            if env <= 0.01 {
                                return;
                            }
                            let head_s = u * total;
                            let ghost_tail_px = 380.0f32;
                            let ghost_ahead_px = 105.0f32;
                            let comet_tail_px = 145.0f32;
                            let g_start = (head_s - ghost_tail_px).max(0.0);
                            let g_end = (head_s + ghost_ahead_px).min(total);
                            let c_start = (head_s - comet_tail_px).max(0.0);
                            let c_span = (head_s - c_start).max(1.0);
                            let ghost_col = [
                                (rgb[0] * 0.50 + 0.30).min(1.0),
                                (rgb[1] * 0.56 + 0.30).min(1.0),
                                (rgb[2] * 0.62 + 0.28).min(1.0),
                                0.42 * env,
                            ];

                            let ghost_weight = |s: f32| -> f32 {
                                if s <= head_s {
                                    let d = head_s - s;
                                    (1.0 - d / ghost_tail_px).clamp(0.0, 1.0).powf(1.45)
                                } else {
                                    let d = s - head_s;
                                    (1.0 - d / ghost_ahead_px).clamp(0.0, 1.0).powf(1.65)
                                }
                            };

                            let mut acc = 0.0f32;
                            let mut head_pt = pts[0];
                            for seg in pts.windows(2) {
                                let dx = seg[1][0] - seg[0][0];
                                let dy = seg[1][1] - seg[0][1];
                                let len = dx.hypot(dy);
                                if len < 0.5 {
                                    acc += len;
                                    continue;
                                }
                                let s0 = acc;
                                let s1 = acc + len;
                                if head_s >= s0 && head_s <= s1 + 0.5 {
                                    let frac = ((head_s - s0) / len).clamp(0.0, 1.0);
                                    head_pt = [seg[0][0] + dx * frac, seg[0][1] + dy * frac];
                                }

                                // 1. Ghosted whisper-thin tracer window (`z = -10`):
                                //    splits cleanly at `head_s` if the head lies inside this segment
                                //    so both the leading preview and trailing afterglow taper smoothly.
                                let gs0 = s0.max(g_start);
                                let gs1 = s1.min(g_end);
                                if gs1 > gs0 + 0.5 {
                                    let sub_ranges: [(f32, f32); 2] =
                                        if head_s > gs0 + 0.5 && head_s < gs1 - 0.5 {
                                            [(gs0, head_s), (head_s, gs1)]
                                        } else {
                                            [(gs0, gs1), (0.0, 0.0)]
                                        };
                                    for (ra, rb) in sub_ranges {
                                        if rb <= ra + 0.5 {
                                            continue;
                                        }
                                        let fa = ((ra - s0) / len).clamp(0.0, 1.0);
                                        let fb = ((rb - s0) / len).clamp(0.0, 1.0);
                                        let a = [seg[0][0] + dx * fa, seg[0][1] + dy * fa];
                                        let b = [seg[0][0] + dx * fb, seg[0][1] + dy * fb];
                                        push_trace(
                                            out,
                                            id_gen(),
                                            -10,
                                            a,
                                            b,
                                            ghost_col,
                                            [0.64, 0.64],
                                            [ghost_weight(ra), ghost_weight(rb)],
                                            0.55,
                                            -1.0,
                                            false,
                                        );
                                    }
                                }

                                // 2. Focused photonic signal comet riding inside the ghost tracer (`z = -9`).
                                let cs0 = s0.max(c_start);
                                let cs1 = s1.min(head_s);
                                if cs1 > cs0 + 0.5 {
                                    let f0 = ((cs0 - s0) / len).clamp(0.0, 1.0);
                                    let f1 = ((cs1 - s0) / len).clamp(0.0, 1.0);
                                    let a = [seg[0][0] + dx * f0, seg[0][1] + dy * f0];
                                    let b = [seg[0][0] + dx * f1, seg[0][1] + dy * f1];
                                    let r0 = ((cs0 - c_start) / c_span).powf(1.65);
                                    let r1 = ((cs1 - c_start) / c_span).powf(1.65);
                                    push_trace(
                                        out,
                                        id_gen(),
                                        -9,
                                        a,
                                        b,
                                        [rgb[0], rgb[1], rgb[2], 0.84 * env],
                                        [0.78 + 0.34 * r0, 0.78 + 0.34 * r1],
                                        [r0, r1],
                                        1.55,
                                        -1.0,
                                        true,
                                    );
                                }
                                acc = s1;
                            }
                            // 3. Pinpoint optical head spark gliding cleanly along the ghost wire.
                            push_glow(
                                out,
                                id_gen(),
                                -8,
                                head_pt,
                                5.5,
                                5.5,
                                [rgb[0], rgb[1], rgb[2], 0.48 * env],
                            );
                            push_glow(
                                out,
                                id_gen(),
                                -8,
                                head_pt,
                                2.0,
                                2.0,
                                [
                                    (rgb[0] * 0.35 + 0.65).min(1.0),
                                    (rgb[1] * 0.35 + 0.65).min(1.0),
                                    (rgb[2] * 0.35 + 0.65).min(1.0),
                                    0.90 * env,
                                ],
                            );
                        };

                    for slot in pulses.into_iter().take(pulse_count).flatten() {
                        let (source, progress, verified) = slot;
                        let mut route: Vec<[f32; 2]> = match source {
                            OrreryNode::Read => {
                                let mut v = read_thread.clone();
                                v.extend_from_slice(&[
                                    [rail_r_x, rail_b_y - corner_c],
                                    [rail_r_x - corner_c, rail_b_y],
                                    [step_foot_x, rail_b_y],
                                    [weld_x, comp_bot],
                                    [chat_tail_x, comp_bot],
                                ]);
                                v
                            }
                            OrreryNode::Verify => {
                                let mut v = verify_thread.clone();
                                v.extend_from_slice(&[
                                    [rail_r_x, rail_b_y - corner_c],
                                    [rail_r_x - corner_c, rail_b_y],
                                    [step_foot_x, rail_b_y],
                                    [weld_x, comp_bot],
                                    [chat_tail_x, comp_bot],
                                ]);
                                v
                            }
                            OrreryNode::Build => {
                                let mut v = build_thread.clone();
                                v.extend_from_slice(&[
                                    [rail_r_x, rail_b_y - corner_c],
                                    [rail_r_x - corner_c, rail_b_y],
                                    [step_foot_x, rail_b_y],
                                    [weld_x, comp_bot],
                                    [chat_tail_x, comp_bot],
                                ]);
                                v
                            }
                            OrreryNode::Mem => {
                                let mut v = mem_thread.clone();
                                v.extend_from_slice(&[
                                    [rail_r_x, rail_b_y - corner_c],
                                    [rail_r_x - corner_c, rail_b_y],
                                    [step_foot_x, rail_b_y],
                                    [weld_x, comp_bot],
                                    [chat_tail_x, comp_bot],
                                ]);
                                v
                            }
                            OrreryNode::Net => {
                                let mut v = net_thread.clone();
                                v.extend_from_slice(&[
                                    [step_foot_x, rail_b_y],
                                    [weld_x, comp_bot],
                                    [chat_tail_x, comp_bot],
                                ]);
                                v
                            }
                            OrreryNode::Core => {
                                let mut v = core_thread.clone();
                                v.extend_from_slice(&[
                                    [step_foot_x, rail_b_y],
                                    [weld_x, comp_bot],
                                    [chat_tail_x, comp_bot],
                                ]);
                                v
                            }
                        };
                        route.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.75);
                        let rgb = if verified {
                            [0.24, 0.96, 0.70]
                        } else if source == OrreryNode::Build {
                            [1.0, 0.78, 0.34]
                        } else {
                            [0.44, 0.92, 1.0]
                        };
                        push_ghost_return_comet(&mut out, &mut id, &route, progress, rgb);

                        // Subtle arrival weld shimmer right where the signal docks into the chatbox!
                        if route.len() >= 2 {
                            let tail_len = (weld_x - chat_tail_x).max(0.0);
                            let total_len: f32 = route
                                .windows(2)
                                .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
                                .sum();
                            if total_len > tail_len + 10.0 {
                                let weld_u = (total_len - tail_len) / total_len;
                                let dist = (progress - weld_u).abs();
                                if dist < 0.14 {
                                    let k = (1.0 - dist / 0.14).powi(2);
                                    push_glow(
                                        &mut out,
                                        id(),
                                        -8,
                                        [weld_x, comp_bot],
                                        7.0 * (0.6 + 0.4 * k),
                                        7.0 * (0.6 + 0.4 * k),
                                        [rgb[0], rgb[1], rgb[2], 0.48 * k],
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // ---------------------------------------------------------------------
        // Composer Right Rail → Center Divider → Core Left Halo Moat Wiring
        // 3x dead-straight, airy, constant-perpendicular-spacing parallel PCB bus lanes
        // (-6.5, 0.0, +6.5 px) welded flush to the outer face of the composer right border,
        // crossing the divider horizontally, climbing at an exact 45.0° parallel miter
        // (zero lane clamping!), and landing cleanly at Core's left halo moat via dots.
        // ---------------------------------------------------------------------
        if let Some(comp) = rects.composer {
            let cpx = win.rect_px(comp);
            // Outer face of the rightmost terminal box border cell `│` (zero bleed inside box).
            let exit_x = cpx[0] + cpx[2] - win.cell_w * 0.5 + 1.0;
            let exit_y = cpx[1] + cpx[3] * 0.50;
            let core_left_moat = core[0] - (moat + 1.0);
            if exit_x < core_left_moat - 24.0 {
                let arrive_x = core_left_moat;
                let dy = core[1] - exit_y; // negative when climbing up-right into Core
                let ady = dy.abs();
                let max_off = 6.5f32;
                let lead_in_x = (divider_x + 14.0).max(exit_x + 18.0);
                let lead_out_x = arrive_x - 16.0;

                // Solve center-line bend X coordinates with explicit miter clearance for all
                // 3 lanes so NO lane ever clamps independently and perpendicular spacing stays
                // 100% constant across exit, diagonal, and Core arrival.
                let (x_b1_c, x_b2_c, miter_signed) = if ady > 6.0 {
                    let k45 = 0.414_213_57f32; // tan(22.5°) for exact 45.0° bend
                    let min_b1_45 = lead_in_x + max_off * k45;
                    let max_b2_45 = lead_out_x - max_off * k45;
                    if max_b2_45 - min_b1_45 >= ady {
                        let slack = (max_b2_45 - min_b1_45) - ady;
                        let b1 = min_b1_45 + (slack * 0.28).clamp(0.0, 28.0);
                        let b2 = b1 + ady;
                        (b1, b2, if dy <= 0.0 { k45 } else { -k45 })
                    } else {
                        // Tight-aspect fallback: compute exact unclamped angle & miter for all 3 lanes.
                        let raw_b1 = lead_in_x.min(arrive_x - 30.0).max(exit_x + 14.0);
                        let raw_b2 = (arrive_x - 14.0).max(raw_b1 + 12.0);
                        let theta = ady.atan2((raw_b2 - raw_b1).max(1.0));
                        let mk = (theta * 0.5).tan().clamp(0.15, 0.72);
                        let b1 = (lead_in_x + max_off * mk).min(arrive_x - 24.0 - max_off * mk);
                        let b2 = (arrive_x - 12.0 - max_off * mk).max(b1 + 8.0);
                        let theta2 = ady.atan2((b2 - b1).max(1.0));
                        let mk2 = (theta2 * 0.5).tan().clamp(0.15, 0.72);
                        (b1, b2, if dy <= 0.0 { mk2 } else { -mk2 })
                    }
                } else {
                    (exit_x + (arrive_x - exit_x) * 0.45, exit_x + (arrive_x - exit_x) * 0.55, 0.0)
                };

                // Smooth independent superposition of continuous ambient flow + concurrent submit
                // pulses + concurrent panel pulses across the 3x composer -> Core bus (ZERO mutexes!).
                let mut via_boost = 0.0f32;
                let mut moat_boost = 0.0f32;
                let mut panel_bus_energy = 0.0f32;
                for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                    if route == crate::ui::behavior_state::PanelPulseRoute::ComposerBus
                        && (0.24..=0.78).contains(&u)
                    {
                        let bu = ((u - 0.24) / 0.54).clamp(0.0, 1.0);
                        panel_bus_energy = soft_add(panel_bus_energy, (bu * std::f32::consts::PI).sin().max(0.0));
                        via_boost = soft_add(via_boost, (1.0 - bu).clamp(0.0, 1.0) * 0.42);
                        moat_boost = soft_add(moat_boost, ((bu - 0.65) / 0.35).clamp(0.0, 1.0) * 0.48);
                    }
                }
                let mut submit_bus_energy = 0.0f32;
                for k in submit_pulses.into_iter().take(submit_pulse_count).flatten() {
                    submit_bus_energy = soft_add(submit_bus_energy, (k * std::f32::consts::PI).sin().max(0.0));
                }
                let bus_lift = soft_add(ambient_work, soft_add(submit_bus_energy, panel_bus_energy));
                for (lane, off) in [-max_off, 0.0, max_off].into_iter().enumerate() {
                    let is_center = lane == 1;
                    let p0 = [exit_x, exit_y + off];
                    let p1 = [x_b1_c + off * miter_signed, exit_y + off];
                    let p2 = [x_b2_c + off * miter_signed, core[1] + off];
                    // Stop cleanly at Core's optical halo moat with a crisp pinpoint via dot.
                    let p3 = [arrive_x, core[1] + off];
                    let pts = if ady > 6.0 {
                        vec![p0, p1, p2, p3]
                    } else {
                        vec![p0, p3]
                    };

                    let base_a = if is_center {
                        0.46 + 0.16 * bus_lift
                    } else {
                        0.38 + 0.14 * bus_lift
                    };
                    push_gradient_polyline(
                        &mut out,
                        &mut id,
                        -10,
                        &pts,
                        [pal.etched_dim[0], pal.etched_dim[1], pal.etched_dim[2], base_a],
                        if is_center { [0.88, 0.80] } else { [0.78, 0.72] },
                        if is_center { [0.96, 0.88] } else { [0.90, 0.82] },
                        if is_center { 0.72 } else { 0.56 },
                        None,
                        false,
                    );
                    push_via_dot(
                        &mut out,
                        &mut id,
                        -9,
                        p0,
                        pal.card_rim_rgb,
                        (0.36 + 0.28 * ambient_work + via_boost + 0.22 * submit_bus_energy).min(0.92),
                    );
                    push_via_dot(
                        &mut out,
                        &mut id,
                        -9,
                        p3,
                        pal.card_accent_rgb,
                        (0.40 + 0.30 * ambient_work + moat_boost + 0.24 * submit_bus_energy).min(0.95),
                    );

                    // 1. Continuous slow ambient liquid-light flow — runs INDEPENDENTLY whenever
                    //    ambient_work > 0.005 (NEVER paused or replaced by submit or panel pulses!).
                    if ambient_work > 0.005 {
                        let stance_col = if is_center {
                            [pal.card_accent_rgb[0], pal.card_accent_rgb[1], pal.card_accent_rgb[2], 0.18 * ambient_work]
                        } else {
                            [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.11 * ambient_work]
                        };
                        push_trace(
                            &mut out,
                            id(),
                            -9,
                            p0,
                            p1,
                            stance_col,
                            if is_center { [0.88, 0.70] } else { [0.74, 0.56] },
                            if is_center { [0.80, 0.18] } else { [0.65, 0.14] },
                            if is_center { 0.95 } else { 0.75 },
                            -1.0,
                            true,
                        );
                        let bus_len: f32 = pts
                            .windows(2)
                            .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
                            .sum();
                        let lane_lag = match lane {
                            1 => 0.0,
                            0 => -0.06,
                            _ => -0.11,
                        };
                        let flow_base = -bus_len / FLOW_WAVELENGTH_PX - visual.flow_cycles + lane_lag;
                        push_flow_polyline(
                            &mut out,
                            &mut id,
                            -8,
                            &pts,
                            [
                                pal.card_accent_rgb[0],
                                pal.card_accent_rgb[1],
                                pal.card_accent_rgb[2],
                                (if is_center { 0.34 } else { 0.18 }) * ambient_work,
                            ],
                            if is_center { [0.84, 0.76] } else { [0.68, 0.60] },
                            [0.58, 0.88],
                            if is_center { 1.25 } else { 0.90 },
                            flow_base,
                        );
                    }

                    // 2. Independent concurrent submit surges (layered additively ON TOP).
                    for k in submit_pulses.into_iter().take(submit_pulse_count).flatten() {
                        let lag = match lane {
                            1 => 0.0,
                            0 => 0.06,
                            _ => 0.11,
                        };
                        let lk = ((k - lag) / (1.0 - lag)).clamp(0.0, 1.0);
                        let pu = 1.0 - (1.0 - lk).powi(2);
                        push_reactive_comet(
                            &mut out,
                            &mut id,
                            -8,
                            &pts,
                            pu,
                            pal.card_accent_rgb,
                            if is_center { 0.82 } else { 0.46 },
                        );
                    }

                    // 3. Independent concurrent `/settings` or `/loop` reactive comets (layered ON TOP).
                    for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                        if route != crate::ui::behavior_state::PanelPulseRoute::ComposerBus
                            || !(0.24..=0.78).contains(&u)
                        {
                            continue;
                        }
                        let bu = ((u - 0.24) / 0.54).clamp(0.0, 1.0);
                        let lag = match lane {
                            1 => 0.0,
                            0 => 0.07,
                            _ => 0.12,
                        };
                        let lu = ((bu - lag) / (1.0 - lag)).clamp(0.0, 1.0);
                        let lu_e = 1.0 - (1.0 - lu).powi(2);
                        push_reactive_comet(
                            &mut out,
                            &mut id,
                            -8,
                            &pts,
                            lu_e,
                            pal.card_accent_rgb,
                            if is_center { 0.92 } else { 0.52 },
                        );
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // z = -8: Upper-Right Frameless Vertical Fantasia Living Line (Concept E + J)
    // Connected from Core via a 45° chamfered PCB conduit that starts perfectly
    // razor-thin in Core's stacked bus, hits the exact 45° corner on `cx`, and
    // hands off seamlessly into ONE continuous vertical FantasiaLine shader
    // spanning from `bend_y` all the way to `y_top` — ZERO mid-line seam!
    // -------------------------------------------------------------------------
    let mut fantasia_lower: Option<(f32, f32, Vec<[f32; 2]>)> = None;
    if let Some(gutter) = rects.fantasia_gutter {
        let gpx = win.rect_px(gutter);
        let cx = gpx[0] + gpx[2] * 0.50;
        let y_top = (gpx[1] + win.cell_h * 0.35).max(header_bottom + 8.0);
        let gutter_bot = (gpx[1] + gpx[3] - win.cell_h * 0.15).max(y_top + 28.0);
        let half_w = (gpx[2] * 0.44).clamp(12.0, 40.0);

        let mut fantasia_bot = gutter_bot;
        let mut conduit_top_down: Vec<[f32; 2]> = Vec::new();
        let mut conduit_len = 0.0f32;
        if let Some(core) = core_center {
            // Exact reference Concept J 2-step S-conduit:
            // Starts at Core's upper-left optical halo moat with a crisp via dot, climbs 45° up-left,
            // takes a crisp horizontal shelf left, climbs 45° up-left straight to `x = cx`,
            // and welds seamlessly into the continuous vertical FantasiaLine at `fantasia_bot`!
            let p_core = [core[0] - 11.5, core[1] - 11.5];
            let dx = (p_core[0] - cx).max(0.0);
            let h_step = if dx > 28.0 {
                (dx * 0.30).clamp(12.0, 26.0)
            } else {
                0.0
            };
            let diag_total = (dx - h_step).max(0.0);
            let d2 = diag_total * 0.52;
            let d1 = diag_total - d2;
            let p_step_r = [p_core[0] - d2, p_core[1] - d2];
            let p_step_l = [p_step_r[0] - h_step, p_step_r[1]];
            let raw_bend_y = p_step_l[1] - d1;
            let bend_y = raw_bend_y.clamp(y_top + 80.0, (core[1] - 28.0).max(y_top + 80.0));
            fantasia_bot = bend_y.max(gutter_bot);
            let p_bend = [cx, fantasia_bot];

            let has_s_step = h_step >= 10.0 && (fantasia_bot - raw_bend_y).abs() < 2.0;
            let conduit_pts = if has_s_step {
                vec![p_core, p_step_r, p_step_l, p_bend]
            } else if dx > 6.0 && fantasia_bot < p_core[1] - 4.0 {
                vec![p_core, [p_core[0] - (dx * 0.22).clamp(6.0, 18.0), p_core[1]], p_bend]
            } else {
                chamfer_45(p_core, p_bend)
            };
            conduit_len = conduit_pts
                .windows(2)
                .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
                .sum();
            conduit_top_down = conduit_pts.iter().rev().copied().collect();

            push_gradient_polyline(
                &mut out,
                &mut id,
                -10,
                &conduit_pts,
                [pal.etched_dim[0], pal.etched_dim[1], pal.etched_dim[2], 0.50],
                [0.64, 0.68],
                [0.62, 0.66],
                0.70,
                None,
                false,
            );
            let core_via_breath = if fantasia_energy > 0.05 {
                0.56 + 0.16 * (0.5 + 0.5 * (-visual.flow_cycles * std::f32::consts::TAU).sin())
            } else {
                0.38
            };
            push_via_dot(
                &mut out,
                &mut id,
                -9,
                p_core,
                if fantasia_energy > 0.05 { accent_rgb } else { pal.card_accent_rgb },
                core_via_breath,
            );
            // Independent concurrent reactive Fantasia S-conduit comets traveling cleanly DOWN
            // into Core (never cancelling each other or the upward continuous flame feed!).
            if conduit_top_down.len() >= 2 {
                for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                    if let crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane } = route
                        && (0.34..=0.78).contains(&u)
                    {
                        let du = ((u - 0.34) / 0.44).clamp(0.0, 1.0);
                        let comet_rgb = if lane == 2 { [1.0, 0.80, 0.38] } else { pal.card_accent_rgb };
                        push_reactive_comet(&mut out, &mut id, -8, &conduit_top_down, du, comet_rgb, 0.94);
                    }
                }
            }
            // Continuous velvety ambient stream flowing calmly UPWARD from Core through the
            // S-conduit straight into the base of the Fantasia flame (`p_bend`), phase-locked
            // to `FantasiaLine` at the exact same 190px wavelength!
            if fantasia_energy > 0.02 {
                let feed_alpha = (0.44 * fantasia_energy).clamp(0.0, 0.46);
                push_flow_polyline(
                    &mut out,
                    &mut id,
                    -8,
                    &conduit_pts,
                    [accent_rgb[0], accent_rgb[1], accent_rgb[2], feed_alpha],
                    [0.58, 0.80],
                    [0.44, 0.96],
                    1.35,
                    -visual.flow_cycles,
                );
            }
            // Independent concurrent ignition surges layered additively when submitting prompts.
            for k in submit_pulses.into_iter().take(submit_pulse_count).flatten() {
                if k > 0.65 {
                    let pu = ((k - 0.65) / 0.35).clamp(0.0, 1.0);
                    push_reactive_comet(&mut out, &mut id, -8, &conduit_pts, pu, accent_rgb, 0.66);
                }
            }

            // Whisper-thin strictly-parallel 5px outer PCB echo trace around the exact 2-step S-conduit
            // with companion via dot outside Core's halo moat, feathering smoothly to 0% into dark ice.
            if has_s_step {
                let off = 5.0f32;
                let m = off * 0.414_213_57;
                let e0 = [p_core[0] + 3.5, p_core[1] - 3.5];
                let echo_pts = [
                    e0,
                    [p_step_r[0] + m, p_step_r[1] - off],
                    [p_step_l[0] + m, p_step_l[1] - off],
                    [cx + off, fantasia_bot - m],
                    [cx + off, (fantasia_bot - 42.0).max(y_top + 48.0)],
                ];
                push_gradient_polyline(
                    &mut out,
                    &mut id,
                    -10,
                    &echo_pts,
                    [pal.etched_quiet[0], pal.etched_quiet[1], pal.etched_quiet[2], 0.36],
                    [0.56, 0.26],
                    [0.62, 0.0],
                    0.45,
                    None,
                    false,
                );
                if fantasia_energy > 0.04 {
                    push_flow_polyline(
                        &mut out,
                        &mut id,
                        -9,
                        &echo_pts,
                        [accent_rgb[0], accent_rgb[1], accent_rgb[2], (0.20 * fantasia_energy).clamp(0.0, 0.22)],
                        [0.50, 0.28],
                        [0.56, 0.0],
                        0.95,
                        -visual.flow_cycles - 0.08,
                    );
                }
                push_via_dot(
                    &mut out,
                    &mut id,
                    -9,
                    e0,
                    pal.card_rim_rgb,
                    if fantasia_energy > 0.05 { 0.48 } else { 0.34 },
                );
            }
        }

        // Generous quad width so soft atmospheric blooms and Verified dotted rings never clip.
        let quad_w = (half_w * 2.0 + 76.0).clamp(92.0, 184.0);
        let quad_h = (fantasia_bot - y_top).max(28.0);
        // `color[0]` welds bottom hairline cleanly into the 45° Core conduit corner AND packs the
        // exact conduit arrival phase (`2.0 + entry_phase`) so the Core -> Fantasia slow liquid
        // current flows seamlessly through `p_bend` up into the Fantasia flame with zero seam!
        let entry_phase = (conduit_len / FLOW_WAVELENGTH_PX - visual.flow_cycles).rem_euclid(1.0);
        let bottom_weld = if core_center.is_some() {
            2.0 + entry_phase
        } else {
            0.0
        };
        let flame_phase = if visual.current.is_idle() && visual.current_energy <= 0.001 {
            0.0
        } else {
            visual.flame_time
        };

        if let Some((out_state, out_energy, out_base_w)) = visual.outgoing {
            let mut out_line = Layer::new(
                id(),
                -8,
                Placement::Pixels([cx - quad_w * 0.5, y_top, quad_w, quad_h]),
                LayerKind::FantasiaLine {
                    state: fantasia_state_id(out_state),
                    color: [bottom_weld, out_base_w, pal.fantasia_theme_slot, 1.0],
                    phase: flame_phase,
                    energy: (out_energy * motion_scale).clamp(0.0, 1.0),
                },
            );
            out_line.additive = true;
            out.push(out_line);
        }

        let mut line = Layer::new(
            id(),
            -8,
            Placement::Pixels([cx - quad_w * 0.5, y_top, quad_w, quad_h]),
            LayerKind::FantasiaLine {
                state: fantasia_state_id(visual.current),
                color: [bottom_weld, visual.current_base_w, pal.fantasia_theme_slot, 1.0],
                phase: flame_phase,
                energy: (visual.current_energy * motion_scale).clamp(0.0, 1.0),
            },
        );
        line.additive = true;
        out.push(line);
        fantasia_lower = Some((cx, fantasia_bot, conduit_top_down));
    }

    // -------------------------------------------------------------------------
    // z = -19..-11: WAVE 3 STAGE C+D MASHUP — Borderless Subsurface Optical Bay,
    // Whisper Flower-of-Life Lattice, 45°-Notched Optical Corner Mounts, and
    // Single Photonic Filename Chip + ◂/▸ R/L Stepper Docked Cleanly into READ
    // (100% clear of Core & the 3 composer->Core main circuit wires!).
    // Expands smoothly out of a razor-thin optical borderline on open and
    // compresses cleanly back into a converging optical seam on close.
    // -------------------------------------------------------------------------
    let active_stage = if let Some(stage) = rects.stage_panel {
        let (unfold, alpha, closing, close_p) = match behavior.stage_open_animating(now) {
            Some(p) => (
                0.04 + 0.96 * menu_ease_out_quint(p),
                menu_ease_out_cubic(menu_span(p, (0.0, 0.45))),
                false,
                0.0f32,
            ),
            None => (1.0f32, 1.0f32, false, 0.0f32),
        };
        Some((stage, unfold, alpha, closing, close_p))
    } else if let Some(p) = behavior.stage_close_animating(now) {
        behavior.last_stage_panel.map(|stage| {
            let fold = menu_ease_in_out_cubic(p);
            (
                stage,
                (1.0 - 0.97 * fold).clamp(0.03, 1.0),
                (1.0 - menu_ease_in_out_cubic(menu_span(p, (0.18, 1.0)))).clamp(0.0, 1.0),
                true,
                p,
            )
        })
    } else {
        None
    };
    if let Some((stage, stage_unfold, stage_alpha, stage_closing, stage_close_p)) = active_stage
        && stage.panel.width >= 10
        && stage.panel.height >= 6
        && stage_alpha > 0.004
    {
        let spx = win.rect_px(stage.panel);
        let p_l = spx[0] + 2.0;
        let p_t = spx[1] - 2.0;
        let p_w = (spx[2] - 4.0).max(40.0);
        let p_h = (spx[3] + 2.0).max(40.0);
        let p_r = p_l + p_w;
        let p_b = p_t + p_h;
        let p_cx = p_l + p_w * 0.5;
        let ch = win.cell_h;
        let stage_detail_a = if stage_unfold >= 0.999 {
            1.0
        } else if stage_closing {
            (1.0 - menu_ease_out_cubic(menu_span(stage_close_p, (0.0, 0.35)))).clamp(0.0, 1.0)
        } else {
            menu_ease_out_cubic(menu_span(stage_unfold, (0.35, 0.95)))
        };

        // 1. Borderless Concept C+D Subsurface Whisper Flower-of-Life Sacred Lattice
        //    floating organically behind the Stage without any boxy outer wall!
        //    On full-screen shell (kind == 8), keep lattice extra quiet for crisp terminal clarity.
        let lattice_intensity = (if stage.kind == 8 {
            if deep_dark { 0.055 } else { 0.075 }
        } else if deep_dark {
            0.10
        } else {
            0.12
        } * motion_scale)
            .clamp(0.03, 0.20);
        if stage_detail_a > 0.005 {
            let mut lat = Layer::new(
                id(),
                -18,
                Placement::Pixels([p_l - 8.0, p_t, p_w + 16.0, p_h + 12.0]),
                LayerKind::SacredLattice {
                    color: [
                        pal.lattice_color[0],
                        pal.lattice_color[1],
                        pal.lattice_color[2],
                        if deep_dark { 0.14 } else { 0.16 },
                    ],
                    accent: pal.lattice_accent,
                    phase: t * 0.25,
                    intensity: lattice_intensity,
                    scale: 1.0,
                    center: [0.5, 0.48],
                    notch_clip: 0,
                },
            );
            lat.opacity = stage_detail_a;
            out.push(lat);
        }

        // 2. Machined 45°-chamfered top optical header crown cleanly ABOVE row 0 text
        //    + subtle underline rail + delicate 45° chassis grounding thread to right edge.
        if stage_detail_a > 0.005 {
        let hdr_sep_y = (spx[1] + ch * 1.08).min(p_b - 18.0);
        let cap_in = (p_w * 0.12).clamp(22.0, 52.0);
        let crown_y = (p_t - 5.0).max(header_bottom + 4.0);
        let cap_pts = [
            [p_l + 6.0, p_t + 1.0],
            [p_l + cap_in, p_t + 1.0],
            [p_l + cap_in + 6.0, crown_y],
            [p_r - cap_in - 6.0, crown_y],
            [p_r - cap_in, p_t + 1.0],
            [p_r - 6.0, p_t + 1.0],
        ];
        push_gradient_polyline(
            &mut out,
            &mut id,
            -16,
            &cap_pts,
            [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.46 * stage_detail_a],
            [0.85, 0.85],
            [0.78, 0.78],
            0.50,
            None,
            false,
        );
        push_stroke(
            &mut out,
            id(),
            -16,
            [p_l + 8.0, hdr_sep_y],
            [p_r - 8.0, hdr_sep_y],
            [pal.pcb_dim[0], pal.pcb_dim[1], pal.pcb_dim[2], 0.26 * stage_detail_a],
            0.70,
            0.25,
            false,
        );
        // Subtle 45° chassis grounding thread from header right shoulder onto right rail.
        let rail_r_x = win.width_px - 10.0;
        if rail_r_x > p_r + 2.0 {
            let sr_y = p_t + 1.0;
            let dx = (rail_r_x - (p_r - 6.0)).clamp(6.0, 22.0);
            let chassis_pts = [
                [p_r - 6.0, sr_y],
                [p_r - 6.0 + dx, sr_y + dx],
                [p_r - 6.0 + dx, (sr_y + dx + 68.0).min(p_b - 10.0)],
            ];
            push_gradient_polyline(
                &mut out,
                &mut id,
                -16,
                &chassis_pts,
                [pal.pcb_dim[0], pal.pcb_dim[1], pal.pcb_dim[2], 0.32 * stage_detail_a],
                [0.75, 0.48],
                [0.76, 0.0],
                0.35,
                None,
                false,
            );
            push_via_dot(&mut out, &mut id, -16, [p_r - 6.0, sr_y], pal.card_accent_rgb, 0.52 * stage_detail_a);
        }
        }

        // 3. Concept C 45°-notched optical specimen plate & 4 corner mounts framing `viewport`
        //    (SINGLE clean optical boundary — expands out of a razor-thin centerline borderline!).
        let mut vp_bot_y = p_b - 10.0;
        let mut vp_cx = p_cx;
        let mut vp_w_px = p_w - 20.0;
        if let Some(vp) = stage.viewport {
            let vpx = win.rect_px(vp);
            let vl = vpx[0] + 1.0;
            let full_vt = vpx[1] + 2.0;
            let vw = (vpx[2] - 2.0).max(24.0);
            let full_vh = (vpx[3] - 4.0).max(24.0);
            let cur_vh = (full_vh * stage_unfold).max(4.0);
            let vt = full_vt + (full_vh - cur_vh) * 0.5;
            let vh = cur_vh;
            let vr = vl + vw;
            let vb = vt + vh;
            vp_bot_y = full_vt + full_vh;
            vp_cx = vl + vw * 0.5;
            vp_w_px = vw;

            // Single translucent smoked-obsidian specimen glass plate inside viewport.
            let mut plate = Layer::new(
                id(),
                -16,
                Placement::Pixels([vl, vt, vw, vh]),
                LayerKind::NotchedFrame {
                    color: pal.stage_plate_fill,
                    border: [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.34],
                    shadow: [
                        theme_shadow[0],
                        theme_shadow[1],
                        theme_shadow[2],
                        theme_shadow[3] * 0.65,
                    ],
                    notch_px: 11.0 * stage_unfold.clamp(0.0, 1.0),
                    style: 1,
                },
            );
            plate.opacity = stage_alpha;
            out.push(plate);

            // Twin luminous horizontal seams splitting apart on open / converging on close!
            if stage_unfold < 0.96 {
                let seam_a = ((1.0 - stage_unfold) * 1.35).clamp(0.0, 1.0)
                    * if stage_closing {
                        (1.0 - menu_ease_in_out_cubic(menu_span(stage_close_p, (0.65, 1.0)))).clamp(0.0, 1.0)
                    } else {
                        stage_alpha
                    };
                if seam_a > 0.01 {
                    let w_env = if stage_closing {
                        1.0 - 0.85 * menu_ease_in_out_cubic(menu_span(stage_close_p, (0.58, 1.0)))
                    } else {
                        0.28 + 0.72 * menu_ease_out_cubic((stage_unfold * 2.2).min(1.0))
                    };
                    let sw = (vw * w_env).max(12.0);
                    let sx = vl + (vw - sw) * 0.5;
                    for sy in [vt, vb] {
                        push_trace(
                            &mut out,
                            id(),
                            -12,
                            [sx, sy],
                            [sx + sw, sy],
                            [pal.card_accent_rgb[0], pal.card_accent_rgb[1], pal.card_accent_rgb[2], 0.92 * seam_a],
                            [1.30, 1.30],
                            [0.24, 0.24],
                            2.2,
                            -1.0,
                            true,
                        );
                    }
                }
            }

            // 4 precision machined 45°-notched optical L-bracket corner mounts (TL, TR, BL, BR).
            if vh >= 16.0 {
            let arm = (vw.min(vh) * 0.12).clamp(16.0, 28.0).min(vh * 0.42);
            let bevel = (arm * 0.44).clamp(5.0, 12.0);
            let mount_col = [pal.pcb_hi[0], pal.pcb_hi[1], pal.pcb_hi[2], 0.78 * stage_alpha];
            let mount_inner = [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.42 * stage_alpha];
            let corners: [([f32; 2], f32, f32); 4] = [
                ([vl, vt], 1.0, 1.0),   // TL
                ([vr, vt], -1.0, 1.0),  // TR
                ([vl, vb], 1.0, -1.0),  // BL
                ([vr, vb], -1.0, -1.0), // BR
            ];
            for (c, sx, sy) in corners {
                let outer = [
                    [c[0] + sx * arm, c[1]],
                    [c[0] + sx * bevel, c[1]],
                    [c[0], c[1] + sy * bevel],
                    [c[0], c[1] + sy * arm],
                ];
                push_gradient_polyline(
                    &mut out,
                    &mut id,
                    -14,
                    &outer,
                    mount_col,
                    [1.32, 1.32],
                    [0.94, 0.94],
                    0.90,
                    None,
                    false,
                );
                let inner_bar = [
                    [c[0] + sx * (bevel + 5.0), c[1] + sy * 4.5],
                    [c[0] + sx * 4.5, c[1] + sy * (bevel + 5.0)],
                ];
                push_stroke(
                    &mut out,
                    id(),
                    -14,
                    inner_bar[0],
                    inner_bar[1],
                    mount_inner,
                    0.88,
                    0.45,
                    false,
                );
                push_via_dot(
                    &mut out,
                    &mut id,
                    -14,
                    [c[0] + sx * (bevel * 0.5), c[1] + sy * (bevel * 0.5)],
                    pal.card_accent_rgb,
                    0.60 * stage_alpha,
                );
            }
            }
        }

        // 4. Single Centered Photonic Filename Chip + Flanking ◂ / ▸ R/L Stepper Capsules.
        let mut dock_anchor: [f32; 2] = [p_cx, p_b + 2.0];
        if stage_detail_a > 0.005 {
        let stage_detail_start = out.len();
        if let Some(chip) = stage.chip {
            let cpx = win.rect_px(chip);
            let cl = cpx[0] + 1.0;
            let ct = cpx[1] + 3.0;
            let cw = (cpx[2] - 2.0).max(36.0);
            let ch_px = (cpx[3] - 6.0).max(28.0);
            let cr = cl + cw;
            let cb = ct + ch_px;
            let chip_cx = cl + cw * 0.5;
            let chip_cy = ct + ch_px * 0.5;
            let rail_y = cb + 6.5;
            let multi = stage.item_count > 1;

            // 4 delicate upper signal taps descending from viewport bottom into the photonic chip top.
            if ct > vp_bot_y + 4.0 {
                let mid_y = (vp_bot_y + ct) * 0.5;
                let span_top = (vp_w_px * 0.22).min(cw * 0.42);
                let span_bot = cw * 0.30;
                for idx in [-1.5f32, -0.5, 0.5, 1.5] {
                    let tx = vp_cx + idx * (span_top / 1.5);
                    let bx = chip_cx + idx * (span_bot / 1.5);
                    let dx = (bx - tx).abs();
                    let y1 = (mid_y - dx * 0.5).max(vp_bot_y + 2.0);
                    let y2 = (y1 + dx).min(ct - 2.0);
                    push_gradient_polyline(
                        &mut out,
                        &mut id,
                        -14,
                        &[[tx, vp_bot_y], [tx, y1], [bx, y2], [bx, ct]],
                        [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.40],
                        [0.74, 0.74],
                        [0.72, 0.88],
                        0.45,
                        None,
                        false,
                    );
                }
            }

            // Thin horizontal PCB dock rail beneath the chip & steppers.
            push_stroke(
                &mut out,
                id(),
                -14,
                [p_l + 16.0, rail_y],
                [p_r - 16.0, rail_y],
                [pal.pcb_dim[0], pal.pcb_dim[1], pal.pcb_dim[2], 0.32],
                0.76,
                0.35,
                false,
            );
            push_via_dot(&mut out, &mut id, -14, [p_l + 16.0, rail_y], pal.card_rim_rgb, 0.46);
            push_via_dot(&mut out, &mut id, -14, [p_r - 16.0, rail_y], pal.card_rim_rgb, 0.46);

            // Flanking ◂ (prev) and ▸ (next) optical stepper capsules.
            let step_fill = pal.stage_step_fill;
            let step_rim = if multi {
                [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.74]
            } else {
                [pal.pcb_sub[0], pal.pcb_sub[1], pal.pcb_sub[2], 0.30]
            };
            for (step_opt, is_prev) in [(stage.chip_prev, true), (stage.chip_next, false)] {
                if let Some(sr) = step_opt {
                    let rpx = win.rect_px(sr);
                    let sx = rpx[0] + 1.0;
                    let sy = ct + 2.0;
                    let sw = (rpx[2] - 2.0).max(18.0);
                    let sh = (ch_px - 4.0).max(22.0);
                    out.push(Layer::new(
                        id(),
                        -13,
                        Placement::Pixels([sx, sy, sw, sh]),
                        LayerKind::NotchedFrame {
                            color: step_fill,
                            border: step_rim,
                            shadow: [
                                theme_shadow[0],
                                theme_shadow[1],
                                theme_shadow[2],
                                if multi { theme_shadow[3] * 0.75 } else { theme_shadow[3] * 0.25 },
                            ],
                            notch_px: 4.5,
                            style: 2,
                        },
                    ));
                    // Delicate horizontal optical bus bridge linking stepper capsule to central chip.
                    let bridge_a = if is_prev { [sx + sw, chip_cy] } else { [cr, chip_cy] };
                    let bridge_b = if is_prev { [cl, chip_cy] } else { [sx, chip_cy] };
                    push_stroke(
                        &mut out,
                        id(),
                        -13,
                        bridge_a,
                        bridge_b,
                        if multi { [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.58] } else { [pal.pcb_sub[0], pal.pcb_sub[1], pal.pcb_sub[2], 0.28] },
                        0.82,
                        0.45,
                        false,
                    );
                }
            }

            // Single centered frosted smoked-glass photonic filename chip.
            let chip_fill = pal.stage_chip_fill;
            let chip_rim = if stage.chip_active {
                [pal.pcb_hi[0], pal.pcb_hi[1], pal.pcb_hi[2], 0.86]
            } else {
                [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.54]
            };
            out.push(Layer::new(
                id(),
                -13,
                Placement::Pixels([cl, ct, cw, ch_px]),
                LayerKind::NotchedFrame {
                    color: chip_fill,
                    border: chip_rim,
                    shadow: [
                        theme_shadow[0],
                        theme_shadow[1],
                        theme_shadow[2],
                        if stage.chip_active { theme_shadow[3] } else { theme_shadow[3] * 0.45 },
                    ],
                    notch_px: 5.5,
                    style: 2,
                },
            ));

            // Signature illuminated theme-accent bottom edge bar + subtle downward optical glow.
            let chip_rim_b = cb - 1.5;
            if stage.chip_active {
                push_trace(
                    &mut out,
                    id(),
                    -12,
                    [cl + 7.5, chip_rim_b],
                    [cr - 7.5, chip_rim_b],
                    [pal.card_accent_rgb[0], pal.card_accent_rgb[1], pal.card_accent_rgb[2], 0.92],
                    [1.35, 1.35],
                    [0.95, 0.95],
                    1.35,
                    -1.0,
                    true,
                );
                push_glow(
                    &mut out,
                    id(),
                    -13,
                    [chip_cx, chip_rim_b + 1.5],
                    (cw * 0.34).min(90.0),
                    9.5,
                    [pal.card_shadow_rgb[0], pal.card_shadow_rgb[1], pal.card_shadow_rgb[2], 0.24],
                );
            }

            // Precision micro-pin comb (7 tiny vertical IC pins) connecting chip bottom -> dock rail.
            let pin_step = 6.0f32;
            for p_idx in -3i32..=3 {
                let px = chip_cx + p_idx as f32 * pin_step;
                if px > cl + 8.0 && px < cr - 8.0 {
                    let is_mid = p_idx == 0;
                    push_stroke(
                        &mut out,
                        id(),
                        -13,
                        [px, chip_rim_b],
                        [px, rail_y],
                        if is_mid {
                            [pal.pcb_hi[0], pal.pcb_hi[1], pal.pcb_hi[2], 0.86]
                        } else {
                            [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.44]
                        },
                        if is_mid { 0.95 } else { 0.70 },
                        if is_mid { 0.75 } else { 0.30 },
                        false,
                    );
                }
            }
            dock_anchor = [chip_cx, rail_y];
        } else if read_center.is_some() {
            // Non-chip right-column Stage bay: quiet thin horizontal grounding rail beneath footer row.
            push_stroke(
                &mut out,
                id(),
                -14,
                [p_l + 18.0, dock_anchor[1]],
                [p_r - 18.0, dock_anchor[1]],
                [pal.pcb_dim[0], pal.pcb_dim[1], pal.pcb_dim[2], 0.24 * stage_detail_a],
                0.72,
                0.28,
                false,
            );
        }

        // 5. Ultra-clean 1-angle motherboard branch from the Stage's center pin/rail
        //    (45° down-left clearing above "READ" -> straight vertical down left of "READ"
        //    -> welded cleanly onto the Core -> READ 45° diagonal in a crisp r/k fork:
        //    ZERO extra horizontal stubs, ZERO double-dot next to READ, ZERO text clash!).
        if let Some(read) = read_center
            && let Some(core) = core_center
            && read[1] > dock_anchor[1] + 22.0
        {
            let rail_y = dock_anchor[1];
            let has_chip = stage.chip.is_some();
            // Compute the exact Core -> READ polyline and intersect `x = x_stem` on it
            // so the vertical stem welds 0.0px flush with zero overshoot across any aspect.
            let core_read_pts: Vec<[f32; 2]> = {
                let c_start = [core[0], core[1] - 16.0];
                let c_dx = (read[0] - c_start[0]).max(0.0);
                let c_dy = (c_start[1] - read[1]).max(0.0);
                if c_dx > 4.0 && c_dy > c_dx + 4.0 {
                    vec![c_start, [c_start[0], read[1] + c_dx], read]
                } else {
                    chamfer_45(c_start, read)
                }
            };
            let min_x = core_read_pts
                .first()
                .map_or(core[0], |p| p[0])
                + 8.0;
            let x_stem = (read[0] - 40.0).max(min_x).min(read[0] - 28.0);
            let mut y_weld = read[1] + (read[0] - x_stem);
            for seg in core_read_pts.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                let lo = a[0].min(b[0]);
                let hi = a[0].max(b[0]);
                if x_stem >= lo - 0.5 && x_stem <= hi + 0.5 && (b[0] - a[0]).abs() > 0.5 {
                    let frac = ((x_stem - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
                    y_weld = a[1] + (b[1] - a[1]) * frac;
                    break;
                }
            }
            // Keep the single 45° break cleanly above the "READ" label (`read[1] - 40px`).
            let max_bend_y = (read[1] - 42.0).max(rail_y + 12.0);
            let max_dx = (max_bend_y - rail_y).max(12.0);
            let dock_x = dock_anchor[0].clamp(x_stem + 12.0, x_stem + max_dx);
            let y_bend = rail_y + (dock_x - x_stem);

            let pts = [
                [dock_x, rail_y],
                [x_stem, y_bend],
                [x_stem, y_weld],
            ];
            push_via_dot(
                &mut out,
                &mut id,
                -12,
                [dock_x, rail_y],
                pal.card_accent_rgb,
                if has_chip { 0.54 } else { 0.44 },
            );
            push_gradient_polyline(
                &mut out,
                &mut id,
                -11,
                &pts,
                if has_chip {
                    [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.52]
                } else {
                    [pal.pcb_dim[0], pal.pcb_dim[1], pal.pcb_dim[2], 0.42]
                },
                [0.90, 0.78],
                [0.92, 0.72],
                0.55,
                None,
                false,
            );
            push_via_dot(
                &mut out,
                &mut id,
                -11,
                [x_stem, y_weld],
                pal.card_accent_rgb,
                if has_chip { 0.46 } else { 0.38 },
            );
            // Independent concurrent reactive comets when stepping Stage C+D (`◂` / `▸`):
            // every step glides down the READ fork straight into Core without cancelling prior steps!
            let stage_route = vec![
                [dock_x, rail_y],
                [x_stem, y_bend],
                [x_stem, y_weld],
                [core[0], core[1] - 16.0],
            ];
            for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                if route == crate::ui::behavior_state::PanelPulseRoute::StageRead && u <= 0.76 {
                    let su = (u / 0.76).clamp(0.0, 1.0);
                    push_reactive_comet(&mut out, &mut id, -10, &stage_route, su, pal.card_accent_rgb, 0.90);
                }
            }
        }
        if stage_detail_a < 0.999 {
            for layer in &mut out[stage_detail_start..] {
                layer.opacity *= stage_detail_a;
            }
        }
        }
    }

    // -------------------------------------------------------------------------
    // z = -5: CONCEPT D — "MOTHERBOARD POPOVER" (Expanded /model Optical Module)
    // Micro-chamfered double-bezel smoked glass housing, 5-wire parallel header
    // bus collar from `[ ◈ Model ▾ ]`, 3 notched right-edge PCB connector tabs,
    // 4-wire parallel MODEL highway routing down into lower Fantasia, plus
    // gold INTELLIGENCE and cyan FORMATION 3-wire buses!
    // Animated with crisp quintic optical unfold on open (0.26s) and reverse
    // retract on close (0.18s), 100% pixel-identical at rest (`progress == 1.0`).
    // -------------------------------------------------------------------------
    let active_menu: Option<(Rect, MenuGeometry, MenuChoreo)> = if rects.menu_open {
        rects.model_menu.map(|menu| {
            let choreo = match behavior.menu_open_animating(now) {
                Some(p) => MenuChoreo::opening(p),
                None => MenuChoreo::settled(),
            };
            (menu, rects.menu_geom, choreo)
        })
    } else if let Some(p) = behavior.menu_close_animating(now) {
        behavior
            .last_menu_rect
            .map(|menu| (menu, behavior.last_menu_geom, MenuChoreo::closing(p)))
    } else {
        None
    };

    if let Some((menu, menu_geom, choreo)) = active_menu {
        let mpx = win.rect_px(menu);
        // Align tightly to the Ratatui `Clear` rect so background composer/transcript borders
        // terminate flush against Concept D's rounded outer bezel (zero empty gutter gap!).
        let pop_px = [
            mpx[0] + 1.5,
            mpx[1] + 2.0,
            (mpx[2] - 3.0).max(24.0),
            (mpx[3] - 4.0).max(24.0),
        ];
        let cur_pop_h = (pop_px[3] * choreo.housing_unfold).max(24.0);
        let cur_pop_px = [pop_px[0], pop_px[1], pop_px[2], cur_pop_h];
        let pop_l = pop_px[0];
        let pop_t = pop_px[1];
        let pop_r = pop_px[0] + pop_px[2];
        let pop_b = pop_px[1] + pop_px[3];
        let cur_pop_b = pop_t + cur_pop_h;
        let ch = win.cell_h;
        let miter = 0.41421356f32;

        // Smoked optical-glass Concept D housing (`NotchedFrame { style: 1 }`):
        // unfolds cleanly downward from top socket flange (`pop_t`) with frost-glass.css lighting.
        if choreo.housing_alpha > 0.004 {
            let mut housing = Layer::new(
                id(),
                -5,
                Placement::Pixels(cur_pop_px),
                LayerKind::NotchedFrame {
                    color: pal.popover_color,
                    border: pal.popover_border,
                    shadow: theme_shadow,
                    notch_px: 0.0,
                    style: 1,
                },
            );
            housing.opacity = choreo.housing_alpha;
            out.push(housing);
            // Crisp moving borderline seam riding the expanding / compressing bottom edge.
            if choreo.housing_unfold < 0.96 {
                let seam_a = ((1.0 - choreo.housing_unfold) * 1.4).clamp(0.0, 1.0) * choreo.housing_alpha;
                if seam_a > 0.01 {
                    push_trace(
                        &mut out,
                        id(),
                        -3,
                        [pop_l + 6.0, cur_pop_b],
                        [pop_r - 6.0, cur_pop_b],
                        [pal.card_accent_rgb[0], pal.card_accent_rgb[1], pal.card_accent_rgb[2], 0.92 * seam_a],
                        [1.35, 1.35],
                        [0.35, 0.35],
                        2.0,
                        -1.0,
                        true,
                    );
                }
            }
        }

        let scale_a = |c: [f32; 4], a: f32| -> [f32; 4] {
            if a >= 0.999 {
                c
            } else {
                [c[0], c[1], c[2], (c[3] * a).clamp(0.0, 1.0)]
            }
        };
        let push_polyline_progress = |out: &mut Vec<Layer>,
                                      id: &mut dyn FnMut() -> u64,
                                      z: i32,
                                      pts: &[[f32; 2]],
                                      color: [f32; 4],
                                      thick: f32,
                                      glow: f32,
                                      additive: bool,
                                      alpha: f32,
                                      progress: f32| -> Option<[f32; 2]> {
            if alpha <= 0.003 || progress <= 0.001 || pts.len() < 2 {
                return None;
            }
            let col = scale_a(color, alpha);
            let prog = progress.clamp(0.0, 1.0);
            if prog >= 0.999 {
                for pair in pts.windows(2) {
                    push_stroke(out, id(), z, pair[0], pair[1], col, thick, glow, additive);
                }
                return None;
            }
            let total: f32 = pts
                .windows(2)
                .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
                .sum();
            if total < 0.75 {
                return None;
            }
            let target = total * prog;
            let mut acc = 0.0f32;
            for pair in pts.windows(2) {
                let dx = pair[1][0] - pair[0][0];
                let dy = pair[1][1] - pair[0][1];
                let len = dx.hypot(dy);
                if len < 0.75 {
                    acc += len;
                    continue;
                }
                if acc >= target {
                    break;
                }
                if acc + len <= target {
                    push_stroke(out, id(), z, pair[0], pair[1], col, thick, glow, additive);
                    acc += len;
                } else {
                    let frac = ((target - acc) / len).clamp(0.0, 1.0);
                    let tip = [pair[0][0] + dx * frac, pair[0][1] + dy * frac];
                    push_stroke(out, id(), z, pair[0], tip, col, thick, glow, additive);
                    return Some(tip);
                }
            }
            None
        };
        let push_bus_glint = |out: &mut Vec<Layer>,
                              id: &mut dyn FnMut() -> u64,
                              pt: [f32; 2],
                              rgb: [f32; 3],
                              strength: f32| {
            if strength <= 0.01 {
                return;
            }
            push_glow(out, id(), -3, pt, 6.2, 6.2, [rgb[0], rgb[1], rgb[2], 0.56 * strength]);
            push_glow(out, id(), -3, pt, 2.2, 2.2, [0.94, 0.99, 1.0, 0.92 * strength]);
        };

        let pcb_dim = pal.pcb_dim;
        let pcb_sub = pal.pcb_sub;
        let pcb_hi = pal.pcb_hi;
        let gold_rgb = [1.0, 0.80, 0.38];
        let cyan_rgb = pal.card_accent_rgb;

        // 1. 5-Wire Parallel Bus Collar docking `[ ◈ Model ▾ ]` visibly into `pop_t`
        if let Some(btn) = rects.model_button {
            let bpx = win.rect_px(btn);
            let btn_cx = (bpx[0] + bpx[2] * 0.5).clamp(pop_l + 32.0, pop_r - 32.0);
            let btn_bot = (bpx[1] + bpx[3] + 5.5).min(header_bottom - 2.0).round() - 1.5;
            if pop_t >= btn_bot + 4.0 {
                // Raised 45°-chamfered socket flange seated cleanly on `pop_t`
                let fl_h = 5.5;
                let fl_half = 26.0;
                if choreo.flange_alpha > 0.004 {
                    let mut fl_bg = Layer::new(
                        id(),
                        -5,
                        Placement::Pixels([btn_cx - fl_half, pop_t - fl_h, fl_half * 2.0, fl_h + 1.0]),
                        LayerKind::Solid(pal.popover_ear_color),
                    );
                    fl_bg.opacity = choreo.flange_alpha;
                    out.push(fl_bg);
                    let _ = push_polyline_progress(
                        &mut out,
                        &mut id,
                        -4,
                        &[
                            [btn_cx - fl_half - fl_h, pop_t],
                            [btn_cx - fl_half, pop_t - fl_h],
                            [btn_cx + fl_half, pop_t - fl_h],
                            [btn_cx + fl_half + fl_h, pop_t],
                        ],
                        [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.80],
                        1.05,
                        0.85,
                        false,
                        choreo.flange_alpha,
                        1.0,
                    );
                }
                // 5 crisp parallel vertical optical traces extending downward from `[ ◈ Model ▾ ]`
                // pill and docking cleanly flush on the raised chamfered flange (`pop_t - fl_h`)!
                if choreo.collar_alpha > 0.004 && choreo.collar_draw > 0.002 {
                    let sp = 5.0;
                    let wire_top = btn_bot + 0.5;
                    let flange_y = pop_t - fl_h;
                    let span_y = (flange_y - wire_top).max(4.0);
                    let mid_y = wire_top + span_y * 0.42;
                    for idx in [-2i32, -1, 0, 1, 2] {
                        let x_top = btn_cx + idx as f32 * sp;
                        let fan = idx as f32 * 2.6;
                        let x_bot = x_top + fan;
                        let is_c = idx == 0;
                        let col = if is_c { pcb_hi } else if idx.abs() == 1 { pcb_dim } else { pcb_sub };
                        let w = if is_c { 1.12 } else { 0.88 };
                        if idx == 0 {
                            let tip = push_polyline_progress(
                                &mut out,
                                &mut id,
                                -4,
                                &[[x_top, wire_top], [x_bot, flange_y]],
                                col,
                                w,
                                1.15,
                                true,
                                choreo.collar_alpha,
                                choreo.collar_draw,
                            );
                            if let Some(pt) = tip {
                                let g = (choreo.collar_draw * std::f32::consts::PI).sin().max(0.0);
                                push_bus_glint(&mut out, &mut id, pt, cyan_rgb, g * 0.80);
                            }
                            let via_a = choreo.flange_alpha * menu_ease_out_cubic(menu_span(choreo.collar_draw, (0.82, 1.0)));
                            if via_a > 0.01 {
                                push_via_dot(&mut out, &mut id, -4, [x_bot, flange_y], pal.card_accent_rgb, 0.44 * via_a);
                            }
                        } else {
                            let y_land = (mid_y + fan.abs()).min(flange_y);
                            let _ = push_polyline_progress(
                                &mut out,
                                &mut id,
                                -4,
                                &[
                                    [x_top, wire_top],
                                    [x_top, mid_y],
                                    [x_bot, y_land],
                                    [x_bot, flange_y],
                                ],
                                col,
                                w,
                                0.72,
                                false,
                                choreo.collar_alpha,
                                choreo.collar_draw,
                            );
                        }
                    }
                }
            }
        }

        // Helper: solid smoked-glass outward-stepped 45°-chamfered PCB connector ear tab on `pop_r`
        let push_right_tab = |out: &mut Vec<Layer>,
                              id: &mut dyn FnMut() -> u64,
                              cy: f32,
                              half_h: f32,
                              w_out: f32,
                              rim: [f32; 4],
                              led: Option<([f32; 3], f32)>,
                              tab_a: f32,
                              led_a: f32| {
            if tab_a <= 0.004 || cy + half_h > cur_pop_b + 2.0 {
                return;
            }
            let chm = (w_out * 0.72).min(half_h * 0.45);
            // Solid smoked obsidian ear tab backing fusing seamlessly into the popover outer wall
            let mut ear = Layer::new(
                id(),
                -5,
                Placement::Pixels([
                    pop_r - 1.5,
                    cy - half_h + chm * 0.4,
                    w_out + 1.5,
                    (half_h * 2.0 - chm * 0.8).max(6.0),
                ]),
                LayerKind::Solid(pal.popover_ear_color),
            );
            ear.opacity = tab_a;
            out.push(ear);
            // Outer machined chamfered bezel of the protruding ear tab
            let _ = push_polyline_progress(
                out,
                id,
                -4,
                &[
                    [pop_r - 0.5, cy - half_h],
                    [pop_r + w_out, cy - half_h + chm],
                    [pop_r + w_out, cy + half_h - chm],
                    [pop_r - 0.5, cy + half_h],
                ],
                rim,
                1.15,
                0.85,
                false,
                tab_a,
                1.0,
            );
            // Polished resting machined micro-LED slit along the tab's contact lip:
            // quiet precision indicator at rest (NO blown-out 13px headlight!), flaring cleanly
            // ONLY when a reactive pulse fires from this tab (`led_boost > 0`).
            if let Some((rgb, led_boost)) = led
                && led_a > 0.004
            {
                let led_h = (half_h * 0.44).clamp(4.0, 8.5);
                let b = led_boost.clamp(0.0, 1.0);
                push_stroke(
                    out,
                    id(),
                    -3,
                    [pop_r + w_out * 0.35, cy - led_h],
                    [pop_r + w_out * 0.35, cy + led_h],
                    [rgb[0], rgb[1], rgb[2], (0.64 + 0.34 * b) * led_a],
                    1.15 + 0.45 * b,
                    0.75 + 1.25 * b,
                    b > 0.12,
                );
                push_glow(out, id(), -4, [pop_r + w_out * 0.5, cy], 5.2 + 7.0 * b, 5.2 + 6.5 * b, [rgb[0], rgb[1], rgb[2], (0.20 + 0.42 * b) * led_a]);
                push_glow(out, id(), -3, [pop_r + w_out * 0.4, cy], 1.8 + 2.2 * b, 1.8 + 2.2 * b, [0.96, 0.99, 1.0, (0.46 + 0.46 * b) * led_a]);
            }
        };

        // 2. Exact Row-Locked Concept D Multi-Wire Right-Edge Buses — ALL Branching Cleanly
        //    Off the LOWER PART OF THE FANTASIA LINE (zero wires bypassing Fantasia to exit Core!)
        let f_cx = fantasia_lower.as_ref().map_or(divider_x + 28.0, |g| g.0);
        let f_bot = fantasia_lower.as_ref().map_or(pop_b - 96.0, |g| g.1);
        // Evaluate exact X strictly ON the lower vertical Fantasia stem or upper/middle S-conduit
        // (always well clear of Core's halo moat so nothing ever exits from Core directly).
        let fantasia_x_at_y = |y: f32| -> f32 {
            if let Some((cx, bot_y, ref pts)) = fantasia_lower {
                if y <= bot_y || pts.len() < 2 {
                    return cx;
                }
                for seg in pts.windows(2) {
                    let (a, b) = (seg[0], seg[1]);
                    if y >= a[1].min(b[1]) - 0.5 && y <= a[1].max(b[1]) + 0.5 {
                        let dy = b[1] - a[1];
                        if dy.abs() < 0.5 {
                            return (a[0] + b[0]) * 0.5;
                        }
                        let t = ((y - a[1]) / dy).clamp(0.0, 1.0);
                        return a[0] + (b[0] - a[0]) * t;
                    }
                }
                // Clamp strictly before Core if y exceeds the S-conduit's safe upper/mid range
                let last_safe = pts.get(pts.len().saturating_sub(2)).copied().unwrap_or([cx, bot_y]);
                last_safe[0]
            } else {
                f_cx
            }
        };

        let gap_to_spine = divider_x - pop_r;
        let row_center_y = |row: u16| win.origin_y + (f32::from(row) + 0.5) * ch;
        let model_y = menu_geom
            .selected_row
            .map(row_center_y)
            .unwrap_or_else(|| pop_t + ch * 5.2)
            .clamp(pop_t + 34.0, pop_b - ch * 9.5);
        let intel_y = menu_geom
            .intel_row
            .map(row_center_y)
            .unwrap_or_else(|| pop_b - ch * 7.2)
            .clamp(model_y + 32.0, pop_b - 44.0);
        let form_y = menu_geom
            .form_row
            .map(row_center_y)
            .unwrap_or_else(|| pop_b - ch * 4.2)
            .clamp(intel_y + 24.0, pop_b - 20.0);
        let tab_w = 8.5;

        if gap_to_spine > 36.0 && pop_px[3] > ch * 10.0 && (choreo.tabs_alpha > 0.004 || choreo.bus_alpha > 0.004) {
            // Independent concurrent `/model` popover pulses (`lane`: 1 = MODEL, 2 = INTELLIGENCE,
            // 3 = FORMATION): tapping Intelligence and Formation back-to-back launches BOTH buses
            // simultaneously with soft-saturating tab/orb superposition (ZERO cancellations!).
            let tab_led_boost = |want_lane: u8| -> f32 {
                let mut acc = 0.0f32;
                for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                    if let crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane } = route
                        && lane == want_lane
                        && u <= 0.24
                    {
                        acc = soft_add(acc, (1.0 - u / 0.24).powi(2));
                    }
                }
                acc
            };
            let orb_j_boost = |want_lane: u8| -> f32 {
                let mut acc = 0.0f32;
                for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                    if let crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane } = route
                        && lane == want_lane
                        && (0.18..=0.50).contains(&u)
                    {
                        let d = (u - 0.34).abs() / 0.16;
                        acc = soft_add(acc, (1.0 - d).clamp(0.0, 1.0).powi(2));
                    }
                }
                acc
            };
            let model_led_boost = tab_led_boost(1);
            let intel_led_boost = tab_led_boost(2);
            let form_led_boost = tab_led_boost(3);
            let m_j = orb_j_boost(1);
            let i_j = orb_j_boost(2);
            let f_j = orb_j_boost(3);

            // --- PORT 1: MODEL 4-Wire Parallel Highway -> Branches cleanly into LOWER FANTASIA LINE! ---
            push_right_tab(
                &mut out,
                &mut id,
                model_y,
                20.0,
                tab_w,
                [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], 0.84],
                if model_led_boost > 0.01 {
                    Some((cyan_rgb, model_led_boost))
                } else {
                    None
                },
                choreo.tabs_alpha,
                choreo.led_alpha,
            );
            let port_x = pop_r + tab_w;
            let sp4 = 4.4;
            // Keep all 4 vertical lanes neatly on the left side of the Fantasia line so they NEVER
            // cross `f_cx` or `Core`, then angle 45° cleanly INTO the lower vertical Fantasia stem!
            let lane_center_x = (f_cx - 24.0).max(port_x + 36.0);
            let turn_x = lane_center_x - 20.0;
            // Branch point sits cleanly in the lower section of the vertical Fantasia line,
            // directly above the INTELLIGENCE gold junction (`f_bot - 42..64`).
            let merge_y_center = (f_bot - 48.0)
                .min(intel_y - 26.0)
                .max(model_y + 72.0);

            let mut outer_vert_x = lane_center_x - 1.5 * sp4;
            let mut outer_vert_top = model_y + 24.0;
            let mut outer_vert_bot = merge_y_center - 30.0;
            for idx in 0..4i32 {
                let off = (idx as f32 - 1.5) * sp4;
                let y0 = model_y + off;
                let x_vert = lane_center_x - off;
                let x_bend = turn_x - off * miter;
                let y_vert_start = y0 + (x_vert - x_bend).max(6.0);
                // Exact 45° parallel merge straight onto the vertical Fantasia line (`x = f_cx`)!
                let dx_to_f = (f_cx - x_vert).max(8.0);
                let y_land = merge_y_center + off * 1.41421356;
                let y_bend2 = (y_land - dx_to_f).max(y_vert_start + 14.0);
                let y_hit = y_bend2 + dx_to_f;
                if idx == 3 {
                    // Track the leftmost vertical rail for the clean mid-spine 45° via branch stub
                    outer_vert_x = x_vert;
                    outer_vert_top = y_vert_start;
                    outer_vert_bot = y_bend2;
                }
                let col = if idx == 1 || idx == 2 { pcb_dim } else { pcb_sub };
                let w = if idx == 1 { 1.02 } else { 0.84 };
                let wire_pts = [
                    [port_x, y0],
                    [x_bend, y0],
                    [x_vert, y_vert_start],
                    [x_vert, y_bend2],
                    [f_cx, y_hit],
                ];
                let tip = push_polyline_progress(
                    &mut out,
                    &mut id,
                    -4,
                    &wire_pts,
                    col,
                    w,
                    0.72,
                    false,
                    choreo.bus_alpha,
                    choreo.bus_draw,
                );
                if idx == 1
                    && let Some(pt) = tip
                {
                    push_bus_glint(&mut out, &mut id, pt, cyan_rgb, choreo.bus_glint);
                }
                if idx == 1 {
                    for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                        if route == (crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane: 1 })
                            && u <= 0.44
                        {
                            let mut comet_pts = wire_pts.to_vec();
                            if f_bot > y_hit + 2.0 {
                                comet_pts.push([f_cx, f_bot]);
                            }
                            let bu = (u / 0.44).clamp(0.0, 1.0);
                            push_reactive_comet(&mut out, &mut id, -3, &comet_pts, bu, cyan_rgb, 0.94);
                        }
                    }
                }
                // Crisp pinpoint optical weld via right ON the lower vertical Fantasia line
                if choreo.orb_alpha > 0.004 {
                    let base_a = if idx == 1 || idx == 2 { 0.42 } else { 0.28 };
                    push_via_dot(
                        &mut out,
                        &mut id,
                        -4,
                        [f_cx, y_hit],
                        if idx == 1 || idx == 2 { pal.card_accent_rgb } else { pal.card_rim_rgb },
                        (base_a + 0.46 * m_j).min(0.94) * choreo.orb_alpha,
                    );
                }
            }
            // Polished sitting position where the 4-wire MODEL highway merges onto Fantasia:
            // understated machined micro-via at rest, blooming dynamically ONLY on model change!
            if choreo.orb_alpha > 0.004 {
                push_glow(&mut out, id(), -4, [f_cx, merge_y_center], 4.4 + 6.5 * m_j, 4.4 + 6.5 * m_j, [cyan_rgb[0], cyan_rgb[1], cyan_rgb[2], (0.16 + 0.48 * m_j) * choreo.orb_alpha]);
                push_glow(&mut out, id(), -3, [f_cx, merge_y_center], 1.6 + 2.0 * m_j, 1.6 + 2.0 * m_j, [0.90, 0.99, 1.0, (0.42 + 0.50 * m_j) * choreo.orb_alpha]);
            }

            // Concept D signature mid-spine 45° side branch stub + circular via pad off leftmost MODEL rail
            if outer_vert_bot > outer_vert_top + 110.0 {
                let sy0 = outer_vert_top + (outer_vert_bot - outer_vert_top) * 0.42;
                let stub = [
                    [outer_vert_x, sy0],
                    [outer_vert_x - 12.0, sy0 + 12.0],
                    [outer_vert_x - 12.0, sy0 + 52.0],
                ];
                let stub_draw = if choreo.bus_draw >= 0.999 {
                    1.0
                } else {
                    menu_ease_out_quint(menu_span(choreo.bus_draw, (0.48, 0.92)))
                };
                let _ = push_polyline_progress(&mut out, &mut id, -4, &stub, pcb_sub, 0.80, 0.55, false, choreo.bus_alpha, stub_draw);
                let stub_via_a = choreo.bus_alpha * menu_ease_out_cubic(menu_span(stub_draw, (0.84, 1.0)));
                if stub_via_a > 0.004 {
                    push_via_dot(&mut out, &mut id, -4, stub[2], pal.card_accent_rgb, 0.44 * stub_via_a);
                }
            }

            // Compute harmonious parallel DOWN-RIGHT 45° steps for BOTH INTELLIGENCE & FORMATION
            // buses, landing directly ON the lower Fantasia line / lower elbow (never touching Core)!
            let comp_top_clear = rects
                .composer
                .map(|c| win.rect_px(c)[1] + win.cell_h * 0.5 - 10.0)
                .unwrap_or(pop_b - 24.0);
            // Clamp lower branch Y strictly above `core.y - 44px` so FORMATION branches off the
            // lower Fantasia line / upper S-conduit knee rather than exiting Core.
            let max_fantasia_y = core_center
                .map(|c| c[1] - 42.0)
                .unwrap_or(comp_top_clear)
                .min(comp_top_clear);
            let sp3 = 4.4;
            let raw_jog = (gap_to_spine * 0.16).clamp(14.0, 24.0);
            let avail_down = (max_fantasia_y - form_y).clamp(0.0, raw_jog);
            let shared_jog = if avail_down >= 8.0 { avail_down } else { 0.0 };
            let form_orb_y = (form_y + shared_jog).min(max_fantasia_y);
            let form_dy = form_orb_y - form_y;
            let intel_orb_y = (intel_y + shared_jog.max(raw_jog * 0.72)).min(form_orb_y - 34.0);
            let intel_dy = intel_orb_y - intel_y;
            let intel_target_x = fantasia_x_at_y(intel_orb_y);
            let form_target_x = fantasia_x_at_y(form_orb_y);
            let mid_x = port_x + (divider_x - port_x - raw_jog) * 0.40;

            // --- PORT 2: INTELLIGENCE 3-Wire Parallel Bus -> Refined Warm-Gold Micro-Via ON Lower Fantasia ---
            push_right_tab(
                &mut out,
                &mut id,
                intel_y,
                14.5,
                tab_w,
                [0.96, 0.78, 0.42, 0.84],
                Some((gold_rgb, intel_led_boost)),
                choreo.tabs_alpha,
                choreo.led_alpha,
            );
            let i_sign = if intel_dy >= 0.0 { 1.0f32 } else { -1.0f32 };
            let i_diag = intel_dy.abs();
            for idx in [-1i32, 0, 1] {
                let off = idx as f32 * sp3;
                let y0 = intel_y + off;
                let shift = off * i_sign * miter;
                let x1 = mid_x - shift;
                let x2 = x1 + i_diag;
                let y2 = y0 + intel_dy;
                let end_x = fantasia_x_at_y(y2).max(x2 + 6.0);
                let col = if idx == 0 {
                    [0.86, 0.76, 0.52, 0.62]
                } else {
                    pcb_sub
                };
                let tip = if i_diag > 2.5 {
                    push_polyline_progress(
                        &mut out,
                        &mut id,
                        -4,
                        &[[port_x, y0], [x1, y0], [x2, y2], [end_x, y2]],
                        col,
                        if idx == 0 { 0.96 } else { 0.80 },
                        0.62,
                        false,
                        choreo.bus_alpha,
                        choreo.bus_draw,
                    )
                } else {
                    push_polyline_progress(
                        &mut out,
                        &mut id,
                        -4,
                        &[[port_x, y0], [end_x, y0]],
                        col,
                        if idx == 0 { 0.96 } else { 0.80 },
                        0.62,
                        false,
                        choreo.bus_alpha,
                        choreo.bus_draw,
                    )
                };
                if idx == 0
                    && let Some(pt) = tip
                {
                    push_bus_glint(&mut out, &mut id, pt, gold_rgb, choreo.bus_glint);
                }
                if idx == 0 {
                    for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                        if route == (crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane: 2 })
                            && u <= 0.44
                        {
                            let mut comet_pts = if i_diag > 2.5 {
                                vec![[port_x, y0], [x1, y0], [x2, y2], [end_x, y2]]
                            } else {
                                vec![[port_x, y0], [end_x, y0]]
                            };
                            if f_bot > y2 + 2.0 {
                                comet_pts.push([f_cx, f_bot]);
                            }
                            let bu = (u / 0.44).clamp(0.0, 1.0);
                            push_reactive_comet(&mut out, &mut id, -3, &comet_pts, bu, gold_rgb, 0.96);
                        }
                    }
                }
            }
            if choreo.orb_alpha > 0.004 {
                let intel_orb = [intel_target_x, intel_orb_y];
                push_glow(&mut out, id(), -4, intel_orb, 4.8 + 7.2 * i_j, 4.8 + 7.2 * i_j, [gold_rgb[0], gold_rgb[1], gold_rgb[2], (0.20 + 0.50 * i_j) * choreo.orb_alpha]);
                push_glow(&mut out, id(), -3, intel_orb, 1.8 + 2.2 * i_j, 1.8 + 2.2 * i_j, [1.0, 0.96, 0.82, (0.48 + 0.48 * i_j) * choreo.orb_alpha]);
            }

            // --- PORT 3: FORMATION 3-Wire Parallel Bus -> Refined Glacial-Cyan Micro-Via ON Lower Fantasia ---
            push_right_tab(
                &mut out,
                &mut id,
                form_y,
                14.5,
                tab_w,
                [pal.card_accent_rgb[0], pal.card_accent_rgb[1], pal.card_accent_rgb[2], 0.86],
                Some((cyan_rgb, form_led_boost)),
                choreo.tabs_alpha,
                choreo.led_alpha,
            );
            let f_sign = if form_dy >= 0.0 { 1.0f32 } else { -1.0f32 };
            let f_diag = form_dy.abs();
            for idx in [-1i32, 0, 1] {
                let off = idx as f32 * sp3;
                let y0 = form_y + off;
                let shift = off * f_sign * miter;
                let x1 = mid_x - 10.0 - shift;
                let x2 = x1 + f_diag;
                let y2 = y0 + form_dy;
                let end_x = fantasia_x_at_y(y2).max(x2 + 6.0);
                let col = if idx == 0 {
                    [pal.card_accent_rgb[0], pal.card_accent_rgb[1], pal.card_accent_rgb[2], 0.62]
                } else {
                    pcb_sub
                };
                let tip = if f_diag > 2.5 {
                    push_polyline_progress(
                        &mut out,
                        &mut id,
                        -4,
                        &[[port_x, y0], [x1, y0], [x2, y2], [end_x, y2]],
                        col,
                        if idx == 0 { 0.96 } else { 0.80 },
                        0.62,
                        false,
                        choreo.bus_alpha,
                        choreo.bus_draw,
                    )
                } else {
                    push_polyline_progress(
                        &mut out,
                        &mut id,
                        -4,
                        &[[port_x, y0], [end_x, y0]],
                        col,
                        if idx == 0 { 0.96 } else { 0.80 },
                        0.62,
                        false,
                        choreo.bus_alpha,
                        choreo.bus_draw,
                    )
                };
                if idx == 0
                    && let Some(pt) = tip
                {
                    push_bus_glint(&mut out, &mut id, pt, cyan_rgb, choreo.bus_glint);
                }
                if idx == 0 {
                    for (route, u) in panel_pulses.into_iter().take(panel_pulse_count).flatten() {
                        if route == (crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane: 3 })
                            && u <= 0.44
                        {
                            let mut comet_pts = if f_diag > 2.5 {
                                vec![[port_x, y0], [x1, y0], [x2, y2], [end_x, y2]]
                            } else {
                                vec![[port_x, y0], [end_x, y0]]
                            };
                            if f_bot > y2 + 2.0 {
                                comet_pts.push([f_cx, f_bot]);
                            }
                            let bu = (u / 0.44).clamp(0.0, 1.0);
                            push_reactive_comet(&mut out, &mut id, -3, &comet_pts, bu, cyan_rgb, 0.96);
                        }
                    }
                }
            }
            if choreo.orb_alpha > 0.004 {
                let form_orb = [form_target_x, form_orb_y];
                push_glow(&mut out, id(), -4, form_orb, 4.8 + 7.2 * f_j, 4.8 + 7.2 * f_j, [cyan_rgb[0], cyan_rgb[1], cyan_rgb[2], (0.20 + 0.50 * f_j) * choreo.orb_alpha]);
                push_glow(&mut out, id(), -3, form_orb, 1.8 + 2.2 * f_j, 1.8 + 2.2 * f_j, [0.90, 0.99, 1.0, (0.48 + 0.48 * f_j) * choreo.orb_alpha]);
            }

            // Quietly connect the lower Fantasia stem span between our 3 branch junctions
            // (non-additive at rest; brightens softly ONLY when a reactive pulse passes through!)
            let stem_top = (merge_y_center - 10.0).min(intel_orb_y);
            let stem_bot = intel_orb_y.min(f_bot);
            let any_j = m_j.max(i_j).max(f_j);
            if stem_bot > stem_top + 4.0 && choreo.orb_alpha > 0.004 {
                push_stroke(
                    &mut out,
                    id(),
                    -4,
                    [f_cx, stem_top],
                    [f_cx, stem_bot],
                    [pal.card_rim_rgb[0], pal.card_rim_rgb[1], pal.card_rim_rgb[2], (0.28 + 0.44 * any_j) * choreo.orb_alpha],
                    0.95 + 0.35 * any_j,
                    0.65 + 0.90 * any_j,
                    any_j > 0.12,
                );
            }
        }

        // 3. Concept D GPU Rounded Frosted Optical-Glass Pills for INTELLIGENCE / FORMATION / Roster ▸
        if choreo.interior_alpha > 0.004 {
            for slot in menu_geom.pills.iter().take(usize::from(menu_geom.pill_count)) {
                if let Some((prect, tag)) = *slot {
                    let px = win.rect_px(prect);
                    let pill_box = [px[0] - 2.5, px[1] - 3.5, px[2] + 5.0, px[3] + 7.0];
                    if pill_box[1] + pill_box[3] > cur_pop_b + 2.0 {
                        continue;
                    }
                    let (fill, rim, pill_shadow) = match tag {
                        1 => (
                            // Active INTELLIGENCE warm smoked-amber optical glass pill
                            [0.145, 0.108, 0.046, 0.94],
                            [0.94, 0.74, 0.36, 0.86],
                            [0.82, 0.56, 0.18, (0.34 + theme_shadow[3] * 0.42).min(0.88)],
                        ),
                        2 => (
                            // Active FORMATION themed optical glass pill
                            pal.pill_lit_fill,
                            pal.pill_lit_border,
                            [theme_shadow[0], theme_shadow[1], theme_shadow[2], (0.38 + theme_shadow[3] * 0.52).min(0.95)],
                        ),
                        3 => (
                            // Roster ▸ subtle smoked action pill
                            pal.pill_idle_fill,
                            pal.pill_idle_border,
                            [theme_shadow[0], theme_shadow[1], theme_shadow[2], theme_shadow[3] * 0.45],
                        ),
                        _ => (
                            // Idle pill: dark smoked matte glass with crisp hairline rounded bezel
                            [
                                pal.popover_color[0] * 1.08,
                                pal.popover_color[1] * 1.08,
                                pal.popover_color[2] * 1.08,
                                0.86,
                            ],
                            [pal.card_rim_rgb[0] * 0.80, pal.card_rim_rgb[1] * 0.80, pal.card_rim_rgb[2] * 0.80, 0.44],
                            [theme_shadow[0], theme_shadow[1], theme_shadow[2], theme_shadow[3] * 0.32],
                        ),
                    };
                    let mut pill = Layer::new(
                        id(),
                        -4,
                        Placement::Pixels(pill_box),
                        LayerKind::NotchedFrame {
                            color: fill,
                            border: rim,
                            shadow: pill_shadow,
                            notch_px: 4.5,
                            style: 2,
                        },
                    );
                    pill.opacity = choreo.interior_alpha;
                    out.push(pill);
                }
            }
        }
    }

    out.truncate(BACKDROP_MAX_LAYERS);
    out
}

/// Legacy floating-panel layer builder retained for `tests/cockpit/app/orrery__tests.rs`.
#[cfg(feature = "glass")]
fn layers(t: f32, grid: Grid, snapshot: Option<&GraphSnapshot>) -> Vec<angel_glass::Layer> {
    use angel_glass::{Layer, LayerKind, Placement};

    fn leaned(id: u64, z: i32, rect: [f32; 4], kind: LayerKind, centre: [f32; 2]) -> Layer {
        let (rect, angle) = tilted_rect(rect, centre);
        let mut layer = Layer::new(id, z, Placement::Pixels(rect), kind);
        layer.angle = angle;
        layer
    }

    let Some(panel) = Panel::for_grid(grid) else {
        return Vec::new();
    };
    let centre = panel.centre();
    let mut out: Vec<Layer> = Vec::with_capacity(140);

    for (id, (dx, dy, w, h, a)) in [
        (0u64, (8.0f32, 24.0f32, panel.w, panel.h * 0.42, 0.16f32)),
        (1, (4.0, 12.0, panel.w, panel.h * 0.28, 0.22)),
    ] {
        out.push(Layer::new(
            id,
            0,
            Placement::Pixels([panel.x + dx, panel.y + dy, w, h]),
            LayerKind::Solid([0.0, 0.0, 0.0, a]),
        ));
    }
    let mut pool = Layer::new(
        62,
        0,
        Placement::Pixels([
            panel.x + 10.0,
            panel.y + panel.h + 2.0,
            panel.w - 20.0,
            panel.h * 0.38,
        ]),
        LayerKind::Glow([0.20, 0.55, 0.95, 0.15]),
    );
    pool.additive = true;
    out.push(pool);

    let mut plate = leaned(
        2,
        1,
        [panel.x, panel.y, panel.w, panel.h],
        LayerKind::Solid(PLATE),
        centre,
    );
    plate.breathe = 2.5;
    out.push(plate);
    let (bx, by) = (panel.x - 5.0, panel.y - 5.0);
    let (bw, bh) = (panel.w + 10.0, panel.h + 10.0);
    for (id, edge) in [
        (5u64, [bx, by, bw, 3.0]),
        (6, [bx, by + bh - 3.0, bw, 3.0]),
        (7, [bx, by, 3.0, bh]),
        (8, [bx + bw - 3.0, by, 3.0, bh]),
    ] {
        let mut rim = leaned(
            id,
            2,
            edge,
            LayerKind::Solid([CHROME[0], CHROME[1], CHROME[2], 0.65]),
            centre,
        );
        rim.additive = true;
        out.push(rim);
    }

    let mut rim = leaned(
        3,
        2,
        [panel.x + 12.0, panel.y + 40.0, panel.w - 24.0, 2.5],
        LayerKind::Solid([CHROME[0], CHROME[1], CHROME[2], 0.4]),
        centre,
    );
    rim.additive = true;
    out.push(rim);

    let running = snapshot.is_some_and(|s| s.phase == GraphRunPhase::Running);
    let status = snapshot.map_or([0.3, 0.55, 0.8, 1.0], |s| match s.phase {
        GraphRunPhase::Running => [1.0, 0.78, 0.34, 1.0],
        GraphRunPhase::Done => [0.20, 0.95, 0.72, 1.0],
        GraphRunPhase::Failed => [1.0, 0.24, 0.28, 1.0],
        GraphRunPhase::Cancelled => [0.55, 0.55, 0.6, 1.0],
    });
    let mut light = leaned(
        4,
        3,
        [panel.x + 12.0, panel.y + 10.0, 30.0, 24.0],
        LayerKind::Glow(status),
        centre,
    );
    if running {
        light.flicker = 0.45;
    }
    out.push(light);

    let content = panel.content();
    match snapshot
        .map(|s| &s.nodes[..])
        .filter(|nodes| !nodes.is_empty())
    {
        Some(nodes) => constellation(&mut out, nodes, content, centre, t),
        None => idle_ribbon(&mut out, content, centre, t),
    }

    let (x, y, w, h) = (panel.x, panel.y, panel.w, panel.h);
    let arm_w = (w * 0.20).min(66.0).max(24.0);
    let arm_h = (h * 0.20).min(44.0).max(14.0);
    let mut id = 600u64;
    for corner in [
        [x - 6.0, y - 6.0],
        [x + w + 6.0 - arm_w, y - 6.0],
        [x - 6.0, y + h + 4.0 - arm_h],
        [x + w + 6.0 - arm_w, y + h + 4.0 - arm_h],
    ] {
        for arm in [
            [corner[0], corner[1], arm_w, 3.0],
            [corner[0], corner[1], 3.0, arm_h],
        ] {
            let mut bracket = leaned(id, 7, arm, LayerKind::Solid(CHROME), centre);
            bracket.flicker = 0.08;
            out.push(bracket);
            id += 1;
        }
    }

    let sweep = (t * 0.14).fract();
    let mut sweep = Layer::new(
        60,
        9,
        Placement::Pixels([
            panel.x,
            panel.y + sweep * panel.h,
            panel.w,
            42.0_f32.min(panel.h * 0.16),
        ]),
        LayerKind::Solid([0.30, 0.70, 1.0, 0.14]),
    );
    sweep.additive = true;
    out.push(sweep);

    let mut motes = Layer::new(
        61,
        8,
        Placement::Pixels([
            panel.x + 8.0,
            panel.y + 8.0,
            panel.w - 16.0,
            panel.h - 16.0,
        ]),
        LayerKind::Particles(angel_glass::Particles {
            color: [0.45, 0.85, 1.0, 0.28],
            count: 14,
            size: 3.2,
            life: 5.0,
            rise: 22.0,
            sway: 4.0,
            seed: 0x0C5A_5EED,
            burst: None,
        }),
    );
    motes.additive = true;
    out.push(motes);

    out.truncate(MAX_LAYERS);
    out
}

#[cfg(feature = "glass")]
fn constellation(
    out: &mut Vec<angel_glass::Layer>,
    nodes: &[crate::agent::harness::GraphNodeSnap],
    content: Panel,
    centre: [f32; 2],
    t: f32,
) {
    use angel_glass::{Layer, LayerKind, Placement};
    let at = node_positions(nodes, content);
    let index: std::collections::HashMap<&str, usize> = nodes
        .iter()
        .take(at.len())
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();

    let mut edges = 0usize;
    let mut pulses = 0usize;
    'edges: for (i, node) in nodes.iter().take(at.len()).enumerate() {
        for dep in &node.deps {
            let Some(&j) = index.get(dep.as_str()) else {
                continue;
            };
            if edges >= MAX_EDGES {
                break 'edges;
            }
            edges += 1;
            let lit = node.phase == GraphNodePhase::Running
                && nodes[j].phase == GraphNodePhase::Done;
            let color = phase_color(node.phase);
            let (a, b) = (deep_point(at[j], centre), deep_point(at[i], centre));
            let (rect, angle) = segment_rect(a, b, 2.4);
            let mut beam = Layer::new(
                100 + edges as u64,
                5,
                Placement::Pixels(rect),
                LayerKind::Solid([color[0], color[1], color[2], if lit { 0.55 } else { 0.30 }]),
            );
            beam.angle = angle.rem_euclid(std::f32::consts::TAU);
            beam.additive = true;
            out.push(beam);
            if lit && pulses < 24 {
                pulses += 1;
                let k = (t * 0.45 + 0.6180339 * ((i as u16 % 97) as f32)).fract();
                let p = pulse_at(a, b, k);
                let (rect, angle) = deep_rect([p[0] - 9.0, p[1] - 8.0, 18.0, 16.0], centre);
                let mut dot = Layer::new(
                    200 + pulses as u64,
                    6,
                    Placement::Pixels(rect),
                    LayerKind::Glow([0.85, 0.97, 1.0, 0.95]),
                );
                dot.angle = angle;
                dot.additive = true;
                out.push(dot);
            }
        }
    }

    for (i, node) in nodes.iter().take(at.len()).enumerate() {
        let color = phase_color(node.phase);
        let running = node.phase == GraphNodePhase::Running;
        let phase = ((i * 37) % 97) as f32 / 97.0;
        let (halo_rect, halo_angle) =
            deep_rect([at[i][0] - 26.0, at[i][1] - 13.0, 52.0, 26.0], centre);
        let mut halo = Layer::new(
            300 + i as u64,
            5,
            Placement::Pixels(halo_rect),
            LayerKind::Glow([color[0], color[1], color[2], if running { 0.9 } else { 0.6 }]),
        );
        halo.angle = halo_angle;
        halo.additive = true;
        let (core_rect, core_angle) =
            deep_rect([at[i][0] - 11.0, at[i][1] - 7.0, 22.0, 14.0], centre);
        let mut core = Layer::new(
            400 + i as u64,
            6,
            Placement::Pixels(core_rect),
            LayerKind::Glow([
                color[0] * 0.4 + 0.6,
                color[1] * 0.4 + 0.6,
                color[2] * 0.4 + 0.6,
                1.0,
            ]),
        );
        core.angle = core_angle;
        core.additive = true;
        if running {
            halo.flicker = 0.35;
            core.flicker = 0.5;
            halo.breathe = 1.5;
            core.height = ((t * 2.2 + phase * 9.0).sin() * 0.5 + 0.5) * 6.0;
            core.breathe = 2.0;
        }
        out.push(halo);
        out.push(core);
    }
}

#[cfg(feature = "glass")]
fn idle_ribbon(out: &mut Vec<angel_glass::Layer>, content: Panel, centre: [f32; 2], t: f32) {
    use angel_glass::{Layer, LayerKind, Placement};
    let mid = [content.x + content.w / 2.0, content.y + content.h / 2.0];
    let points: Vec<[f32; 2]> = ribbon_points(content, t)
        .into_iter()
        .map(|p| deep_point(p, centre))
        .collect();
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            let q = points[i - 1];
            let (rect, angle) = segment_rect(q, *p, 2.6);
            let mut strand = Layer::new(
                500 + i as u64,
                5,
                Placement::Pixels(rect),
                LayerKind::Solid([0.35, 0.75, 1.0, 0.45]),
            );
            strand.angle = angle.rem_euclid(std::f32::consts::TAU);
            strand.additive = true;
            out.push(strand);
        }
        let (rect, lean) = deep_rect([p[0] - 11.0, p[1] - 8.0, 22.0, 16.0], centre);
        let mut dot = Layer::new(
            550 + i as u64,
            6,
            Placement::Pixels(rect),
            LayerKind::Glow([0.55, 0.88, 1.0, 0.95]),
        );
        dot.angle = lean;
        dot.additive = true;
        dot.flicker = 0.25;
        out.push(dot);
    }
    let (sun_rect, sun_lean) = deep_rect([mid[0] - 44.0, mid[1] - 30.0, 88.0, 60.0], centre);
    let mut sun = Layer::new(
        619,
        6,
        Placement::Pixels(sun_rect),
        LayerKind::Glow([1.0, 0.68, 0.26, 0.55]),
    );
    sun.angle = sun_lean;
    sun.additive = true;
    sun.breathe = 2.5;
    sun.flicker = 0.12;
    out.push(sun);
    let (core_rect, core_lean) = deep_rect([mid[0] - 14.0, mid[1] - 10.0, 28.0, 20.0], centre);
    let mut sun_core = Layer::new(
        618,
        7,
        Placement::Pixels(core_rect),
        LayerKind::Glow([1.0, 0.9, 0.7, 0.95]),
    );
    sun_core.angle = core_lean;
    sun_core.additive = true;
    sun_core.flicker = 0.25;
    out.push(sun_core);
    for (ring, (rx, ry, speed, count)) in [
        (0u64, (content.w * 0.42, content.h * 0.26, 0.10f32, 30u16)),
        (1, (content.w * 0.27, content.h * 0.17, -0.16f32, 20u16)),
    ] {
        const ARC: usize = 10;
        let point = |k: f32| deep_point([mid[0] + rx * k.cos(), mid[1] + ry * k.sin()], centre);
        for i in 0..ARC {
            let a0 = std::f32::consts::TAU * i as f32 / ARC as f32;
            let a1 = std::f32::consts::TAU * (i + 1) as f32 / ARC as f32;
            let (p, q) = (point(a0), point(a1));
            let (rect, angle) = segment_rect(p, q, 2.0);
            let mut strand = Layer::new(
                610 + ring * 30 + i as u64,
                5,
                Placement::Pixels(rect),
                LayerKind::Solid([0.30, 0.62, 0.95, 0.22]),
            );
            strand.angle = angle.rem_euclid(std::f32::consts::TAU);
            strand.additive = true;
            out.push(strand);
        }
        let turn = t * speed;
        for i in 0..count {
            let a = std::f32::consts::TAU * f32::from(i) / f32::from(count) + turn;
            let p = deep_point([mid[0] + rx * a.cos(), mid[1] + ry * a.sin()], centre);
            let fade = 0.4 + 0.5 * (a * 2.0).cos().abs();
            let planet = i % 7 == 3;
            let (w, h) = if planet { (34.0, 24.0) } else { (10.0, 8.0) };
            let (rect, lean) = deep_rect([p[0] - w / 2.0, p[1] - h / 2.0, w, h], centre);
            let mut mote = Layer::new(
                620 + ring * 40 + u64::from(i),
                6,
                Placement::Pixels(rect),
                LayerKind::Glow([0.45, 0.80, 1.0, if planet { 0.95 } else { fade }]),
            );
            mote.angle = lean;
            mote.additive = true;
            if planet {
                mote.flicker = 0.25;
                mote.breathe = 1.2;
            }
            out.push(mote);
        }
    }
}

#[cfg(all(test, feature = "glass"))]
mod menu_choreo_tests {
    use super::*;

    #[test]
    fn concept_d_popover_choreography_sequences_cleanly_and_settles_identically() {
        // Early open (t = 0.03s): 5-wire collar extending, housing not started yet.
        let s1 = MenuChoreo::opening(0.03 / MENU_OPEN_SECS);
        assert!(s1.collar_draw > 0.4 && s1.collar_draw < 0.95);
        assert_eq!(s1.housing_alpha, 0.0);
        assert_eq!(s1.bus_draw, 0.0);

        // Mid open (t = 0.14s): collar landed, housing unfolding, tabs ignited, buses racing rightward.
        let s2 = MenuChoreo::opening(0.14 / MENU_OPEN_SECS);
        assert_eq!(s2.collar_draw, 1.0);
        assert!(s2.housing_unfold > 0.50 && s2.housing_unfold < 1.0);
        assert!(s2.tabs_alpha > 0.6 && s2.led_alpha > 0.4);
        assert!(s2.bus_draw > 0.4 && s2.bus_draw < 0.95);
        assert!(s2.bus_glint > 0.2);
        assert_eq!(s2.orb_alpha, 0.0);

        // Late open (t = 0.22s): weld orbs blooming smoothly upon bus arrival.
        let s3 = MenuChoreo::opening(0.22 / MENU_OPEN_SECS);
        assert!(s3.bus_draw > 0.95);
        assert!(s3.orb_alpha > 0.4 && s3.orb_alpha < 1.0);

        // Settled open (`progress == 1.0`): bit-exact match to `settled()`.
        assert_eq!(MenuChoreo::opening(1.0), MenuChoreo::settled());

        // Close start (`progress == 0.0`): continuous with settled.
        let c0 = MenuChoreo::closing(0.0);
        assert_eq!(c0.housing_unfold, 1.0);
        assert_eq!(c0.housing_alpha, 1.0);
        assert_eq!(c0.bus_draw, 1.0);
        assert_eq!(c0.collar_draw, 1.0);

        // Close mid (`t = 0.07s`): orbs extinguished, buses retracting, housing folding up.
        let cmid = MenuChoreo::closing(0.07 / MENU_CLOSE_SECS);
        assert_eq!(cmid.orb_alpha, 0.0);
        assert!(cmid.bus_draw > 0.1 && cmid.bus_draw < 0.7);
        assert!(cmid.housing_unfold < 1.0 && cmid.housing_alpha < 1.0);
        assert_eq!(cmid.collar_draw, 1.0);

        // Close late (`t = 0.14s`): buses retracted, housing nearly folded, collar retracting into pill.
        let clate = MenuChoreo::closing(0.14 / MENU_CLOSE_SECS);
        assert_eq!(clate.bus_draw, 0.0);
        assert!(clate.collar_draw > 0.1 && clate.collar_draw < 0.8);

        // Close end (`progress == 1.0`): completely retracted.
        let cend = MenuChoreo::closing(1.0);
        assert_eq!(cend.bus_draw, 0.0);
        assert_eq!(cend.housing_alpha, 0.0);
        assert_eq!(cend.collar_draw, 0.0);
        assert_eq!(cend.collar_alpha, 0.0);
    }
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/orrery__tests.rs"]
mod tests;
