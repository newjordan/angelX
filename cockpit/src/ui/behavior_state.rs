//! Shared behavioral telemetry & pane-geometry bridge for the frozen-lake
//! optical backdrop, borderless subsurface Orrery, and vertical Fantasia line.
//!
//! The cockpit render thread writes lightweight snapshots once per frame (and on
//! prompt submit / tool events) with zero render-loop lock contention; the
//! `angel-glass` backdrop thread blocks on a `Condvar` when settled at rest
//! (`0%` idle CPU wakeups) and animates at 30 fps only while work, pulses, or
//! transitions are live.

use ratatui::layout::Rect;
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Pulse decay window after submitting a prompt from composer → Core.
pub(crate) const SUBMIT_PULSE_SECS: f32 = 1.45;
/// Transition pulse window when moving between Orrery nodes.
pub(crate) const TRANSITION_PULSE_SECS: f32 = 1.60;
/// Breakthrough / verified resonance bloom duration before tapering back to calm stillness.
pub(crate) const BREAKTHROUGH_BLOOM_SECS: f32 = 2.60;
/// Fault tremor decay window after a turn ends in fault before returning to calm stillness.
pub(crate) const FAULT_TREMOR_SECS: f32 = 4.00;
/// Travel duration for a peripheral return-bus pulse from an Orrery node -> outer border -> chat bar.
pub(crate) const RETURN_PULSE_SECS: f32 = 1.65;
/// Concept D `/model` optical popover open/close durations.
pub(crate) const MENU_OPEN_SECS: f32 = 0.26;
/// Concept D `/model` optical popover reverse retract duration (`buses -> glass fold -> collar retract`).
pub(crate) const MENU_CLOSE_SECS: f32 = 0.18;
/// Stage C+D thin-borderline expand duration (`razor horizon seam -> specimen bay -> READ dock`).
pub(crate) const STAGE_OPEN_SECS: f32 = 0.28;
/// Stage C+D thin-borderline compress-back duration (`specimen bay -> converging horizon seam`).
pub(crate) const STAGE_CLOSE_SECS: f32 = 0.20;
/// Integrated top-left tool action drawer upward expand duration (`tab seam -> full drawer`).
pub(crate) const TOOL_LEDGER_OPEN_SECS: f32 = 0.22;
/// Integrated top-left tool action drawer downward compress duration (`drawer -> docked tab`).
pub(crate) const TOOL_LEDGER_CLOSE_SECS: f32 = 0.16;
/// Reactive photonic pulse duration from a popped-up panel/settings change -> dock wire -> Core.
pub(crate) const PANEL_PULSE_SECS: f32 = 0.88;

/// Which physical optical circuit line carries a reactive panel-change pulse into `Core`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelPulseRoute {
    /// Popup docked above the chat composer (`/settings`, `/loop`): glides across the 3x composer->Core bus.
    ComposerBus,
    /// Popup or `/model` popover wired to the lower Fantasia stem (`lane`: 0=card, 1=MODEL, 2=INTEL gold, 3=FORMATION).
    FantasiaStem { lane: u8 },
    /// Stage C+D artifact switch (`◂`/`▸`, `/open`): pulses down Stage's READ fork into Core.
    StageRead,
}

/// Concurrent pool capacities so overlapping pulses NEVER cancel or overwrite one another.
pub(crate) const MAX_SUBMIT_PULSES: usize = 4;
pub(crate) const MAX_TRANSITION_PULSES: usize = 4;
pub(crate) const MAX_RETURN_PULSES: usize = 6;
pub(crate) const MAX_PANEL_PULSES: usize = 6;

/// One independent node-to-node transition comet traveling along its own Orrery edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TransitionPulse {
    pub(crate) from: OrreryNode,
    pub(crate) to: OrreryNode,
    pub(crate) started_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelPulse {
    pub(crate) route: PanelPulseRoute,
    pub(crate) started_at: Instant,
}
/// Minimum spacing between streaming model-response pulses so token deltas stay silky & low-overhead.
const RESPONSE_PULSE_COOLDOWN_SECS: f32 = 0.90;

/// Single photonic return pulse gliding from a completed/verified Orrery node out to the
/// thin perimeter border rail and back into the bottom border of the main chat bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReturnPulse {
    pub(crate) source: OrreryNode,
    pub(crate) started_at: Instant,
    pub(crate) verified: bool,
}

/// Six-state optical soundtrack grammar for the vertical Fantasia line (Concept E).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum FantasiaState {
    /// 01 · Rest / Idle — whisper-thin dormant vertical hairline, zero wakeups.
    #[default]
    Rest,
    /// 02 · Thinking — bowed cyan silk harmonic sine waves + faint overtones.
    Thinking,
    /// 03 · Reading / Inspecting — plucked harp standing-wave envelopes + star glints.
    Reading,
    /// 04 · Building / Forging — rhythmic warm amber-gold percussive peaks + sparks.
    Building,
    /// 05 · Verified / Breakthrough — gold + alchemical-mint resonant chord bloom.
    Verified,
    /// 06 · Tension / Stall — tight coral-amber high-frequency interference tremor.
    Tension,
}

impl FantasiaState {
    pub(crate) const fn is_idle(self) -> bool {
        matches!(self, Self::Rest)
    }
}

/// Six primary subsurface star nodes of the borderless frozen-lake Orrery (Concept J + G).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum OrreryNode {
    #[default]
    Core,
    Read,
    Build,
    Verify,
    Net,
    Mem,
}

impl OrreryNode {
    pub(crate) const ALL: [Self; 6] = [
        Self::Core,
        Self::Read,
        Self::Build,
        Self::Verify,
        Self::Net,
        Self::Mem,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Core => "Core",
            Self::Read => "READ",
            Self::Build => "BUILD",
            Self::Verify => "VERIFY",
            Self::Net => "NET",
            Self::Mem => "MEM",
        }
    }

    /// Normalized `(x, y)` anchor in `[0.0, 1.0]` inside the bottom-anchored Orrery canvas,
    /// grounded cleanly in the lower-right plane just like Concept J so the 3× composer
    /// bus climbs at a true 45.0° parallel diagonal into `Core`, `MEM` runs on a clean
    /// horizontal bus, `NET` breaks down-right clearing the `Core` label, and the vertical
    /// Fantasia silk ribbon rises generously above the 45° bend.
    pub(crate) const fn anchor(self) -> (f32, f32) {
        match self {
            Self::Core => (0.35, 0.72),
            Self::Read => (0.47, 0.32),
            Self::Build => (0.62, 0.54),
            Self::Verify => (0.87, 0.34),
            Self::Net => (0.66, 0.87),
            Self::Mem => (0.87, 0.72),
        }
    }

    /// Canonical terminal-cell `(col, row)` coordinate for this star node inside `area`,
    /// bottom-anchored to a compact 15-row constellation plane so `Core` stays stably
    /// positioned just above the chat composer regardless of CoT height, guaranteeing
    /// generous room for a true 45° 3-rail composer→Core bus and a tall vertical Fantasia line.
    /// Shared by both `angel-glass` GPU subsurface stars and `dotmax` Braille fallback
    /// so labels and star flares stay pixel-locked across every font size and window aspect.
    pub(crate) fn cell_anchor(self, area: Rect) -> (i32, i32) {
        let (nx, ny) = self.anchor();
        let eff_h = area.height.min(15);
        let eff_y = area.y.saturating_add(area.height.saturating_sub(eff_h));
        let pad_x = (f32::from(area.width) * 0.04).clamp(1.0, 3.0);
        let pad_top = (f32::from(eff_h) * 0.06).clamp(1.0, 2.0);
        let pad_bot = (f32::from(eff_h) * 0.06).clamp(1.0, 2.0);
        let usable_w = (f32::from(area.width) - pad_x * 2.0).max(2.0);
        let usable_h = (f32::from(eff_h) - pad_top - pad_bot).max(2.0);
        let x = f32::from(area.x) + pad_x + nx * usable_w;
        let y = f32::from(eff_y) + pad_top + ny * usable_h;
        (x.round() as i32, y.round() as i32)
    }

    /// Map a classified computer subsystem + verb/target straight to its Orrery star node.
    pub(crate) fn from_subsystem(
        sub: crate::ui::views::agent_view::ComputerSubsystem,
        verb: &str,
        target: &str,
    ) -> Self {
        use crate::ui::views::agent_view::ComputerSubsystem;
        match sub {
            ComputerSubsystem::Read | ComputerSubsystem::Vision => Self::Read,
            ComputerSubsystem::Build => {
                if Self::is_verify_activity(verb, target) {
                    Self::Verify
                } else {
                    Self::Build
                }
            }
            ComputerSubsystem::Online => Self::Net,
            ComputerSubsystem::Council => Self::Core,
            ComputerSubsystem::Memory => Self::Mem,
        }
    }

    /// Classify a tool verb/target into `Verify` vs `Build` when operating at the Smithy.
    pub(crate) fn is_verify_activity(verb: &str, target: &str) -> bool {
        let v = verb.to_ascii_lowercase();
        if v.contains("verif") || v.contains("test") || v.contains("check") || v.contains("lint") {
            return true;
        }
        let t = target.to_ascii_lowercase();
        t.contains("cargo test")
            || t.contains("cargo check")
            || t.contains("cargo clippy")
            || t.contains("pytest")
            || t.contains("unittest")
            || t.contains("npm test")
            || t.contains("vitest")
            || t.contains("jest")
            || t.contains("go test")
            || t.contains("verify")
    }
}

/// Exact screen-cell geometry of interactive sub-elements inside the expanded `/model` popover
/// (Concept D) so GPU connector tabs, glowing edge LEDs, and rounded frosted pills stay pixel-locked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MenuGeometry {
    pub(crate) selected_row: Option<u16>,
    pub(crate) intel_row: Option<u16>,
    pub(crate) form_row: Option<u16>,
    /// Fixed-size zero-alloc pill slots: `(cell_rect, tag)` where
    /// `0 = idle`, `1 = active gold (INTELLIGENCE)`, `2 = active cyan (FORMATION)`, `3 = roster`.
    pub(crate) pills: [Option<(Rect, u8)>; 12],
    pub(crate) pill_count: u8,
}

impl MenuGeometry {
    pub(crate) fn push_pill(&mut self, rect: Rect, tag: u8) {
        let idx = usize::from(self.pill_count);
        if idx < self.pills.len() {
            self.pills[idx] = Some((rect, tag));
            self.pill_count += 1;
        }
    }
}

/// Exact screen-cell geometry of the active Wave 3 Stage C+D optical plane
/// in the upper/mid right column so `orrery.rs` renders smoked subsurface glass,
/// whisper Flower-of-Life Sacred Lattice, 45°-notched optical corner mounts,
/// and the single photonic filename chip + R/L stepper capsules pixel-locked
/// above the live Orrery without interfering with the main Orrery circuit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StagePanelGeom {
    /// Outer Stage C+D bay rect (in terminal cells).
    pub(crate) panel: Rect,
    /// Inner primary content / media viewport rect framed by 4 optical corner mounts.
    pub(crate) viewport: Option<Rect>,
    /// Single centered photonic filename chip rect on the Stage's lower PCB rail.
    pub(crate) chip: Option<Rect>,
    /// Left `◂` optical stepper capsule rect flanking the chip.
    pub(crate) chip_prev: Option<Rect>,
    /// Right `▸` optical stepper capsule rect flanking the chip.
    pub(crate) chip_next: Option<Rect>,
    /// Active Stage surface tag:
    /// `0=generic`, `1=scryglass-media`, `2=vault`, `3=research`,
    /// `4=observatory`, `5=rl`, `6=graph`, `7=assets`.
    pub(crate) kind: u8,
    /// Total stacked artifacts in Stage media shelf.
    pub(crate) item_count: u16,
    /// 1-based active/selected artifact index (or 0 if none).
    pub(crate) item_index: u16,
    /// True when the single photonic chip is illuminated/selected.
    pub(crate) chip_active: bool,
}

/// Terminal-cell layout rectangles captured on every cockpit frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PaneRects {
    pub(crate) root: Rect,
    pub(crate) header: Option<Rect>,
    pub(crate) loop_ticker: Option<Rect>,
    pub(crate) model_button: Option<Rect>,
    pub(crate) model_menu: Option<Rect>,
    pub(crate) menu_geom: MenuGeometry,
    pub(crate) transcript: Option<Rect>,
    pub(crate) composer: Option<Rect>,
    pub(crate) agent_bay: Option<Rect>,
    pub(crate) fantasia_gutter: Option<Rect>,
    pub(crate) orrery_canvas: Option<Rect>,
    pub(crate) orrery_borderless: bool,
    pub(crate) stage_panel: Option<StagePanelGeom>,
    pub(crate) menu_open: bool,
    pub(crate) tool_pill: Option<Rect>,
    pub(crate) tool_pill_ledger: Option<Rect>,
    pub(crate) tool_pill_tone: u8,
    pub(crate) tool_pill_open: bool,
    pub(crate) dotmax_rail: Option<Rect>,
    pub(crate) dotmax_rail_mode: u8,
    pub(crate) dotmax_rail_intensity: u8,
    pub(crate) dotmax_rail_progress: u8,
}

/// One live or recently completed execution step mirrored from `MiniStage`
/// so the upper-right Execution Spine stays color-synced 1:1 with Orrery nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RecentStep {
    pub(crate) node: OrreryNode,
    pub(crate) verb: String,
    pub(crate) target: String,
    pub(crate) active: bool,
    pub(crate) ok: bool,
}

/// Telemetry mirror published by `MiniStage` on state transitions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StageTelemetry {
    pub(crate) active_node: OrreryNode,
    pub(crate) prev_node: OrreryNode,
    pub(crate) node_visits: [u32; 6],
    pub(crate) turn_running: bool,
    pub(crate) active_tool: bool,
    pub(crate) stuck: bool,
    pub(crate) done_ok: bool,
    pub(crate) done_fault: bool,
    pub(crate) files_touched: u32,
    pub(crate) cache_hit_pct: Option<u8>,
    pub(crate) momentum_mult_tenths: u16,
    pub(crate) momentum_tier: u8,
    pub(crate) breakthrough_seq: u32,
    pub(crate) status_line: String,
    pub(crate) active_verb: String,
    pub(crate) active_target: String,
    pub(crate) recent_steps: Vec<RecentStep>,
}

/// Complete live snapshot consumed by both `angel-glass` GPU layers and `dotmax` fallback.
#[derive(Clone, Debug)]
pub(crate) struct BehaviorSnapshot {
    pub(crate) rects: PaneRects,
    pub(crate) fantasia: FantasiaState,
    pub(crate) active_node: OrreryNode,
    pub(crate) prev_node: OrreryNode,
    pub(crate) node_visits: [u32; 6],
    pub(crate) turn_running: bool,
    pub(crate) active_tool: bool,
    pub(crate) pending_approval: bool,
    pub(crate) stuck: bool,
    pub(crate) files_touched: u32,
    pub(crate) cache_hit_pct: Option<u8>,
    pub(crate) momentum_mult_tenths: u16,
    pub(crate) momentum_tier: u8,
    pub(crate) status_line: String,
    pub(crate) recent_steps: Vec<RecentStep>,
    pub(crate) breakthrough_seq: u32,
    pub(crate) breakthrough_at: Option<Instant>,
    pub(crate) fault_at: Option<Instant>,
    pub(crate) submit_pulse_at: Option<Instant>,
    /// Up to 4 independent composer -> Core submit surges flying concurrently (never cancelling each other).
    pub(crate) submit_pulses: [Option<Instant>; MAX_SUBMIT_PULSES],
    pub(crate) transition_at: Option<Instant>,
    /// Up to 4 independent node -> node transition comets flying concurrently along their own edges.
    pub(crate) transition_pulses: [Option<TransitionPulse>; MAX_TRANSITION_PULSES],
    /// Up to 6 overlapping peripheral return pulses (node -> border -> chat bar).
    pub(crate) return_pulses: [Option<ReturnPulse>; MAX_RETURN_PULSES],
    pub(crate) last_response_pulse_at: Option<Instant>,
    /// Concept D `/model` popover open/close animation timestamps & transient close geometry
    /// (retained strictly while the ~0.18s pop-out is active so idle CPU stays at 0%).
    pub(crate) menu_opened_at: Option<Instant>,
    pub(crate) menu_closed_at: Option<Instant>,
    pub(crate) last_menu_rect: Option<Rect>,
    pub(crate) last_menu_geom: MenuGeometry,
    /// Stage C+D thin-borderline expand/compress animation timestamps & transient close geometry
    /// (retained strictly while the ~0.20s compress-back is active so idle CPU stays at 0%).
    pub(crate) stage_opened_at: Option<Instant>,
    pub(crate) stage_closed_at: Option<Instant>,
    pub(crate) last_stage_panel: Option<StagePanelGeom>,
    /// Integrated top-left tool action drawer upward expand/compress timestamps & transient
    /// close geometry (retained strictly during the ~0.16s retract so idle CPU stays at 0%).
    pub(crate) tool_ledger_opened_at: Option<Instant>,
    pub(crate) tool_ledger_closed_at: Option<Instant>,
    pub(crate) last_tool_ledger: Option<Rect>,
    /// Up to 6 independent reactive panel-change pulses traveling concurrently into `Core`.
    pub(crate) panel_pulses: [Option<PanelPulse>; MAX_PANEL_PULSES],
    pub(crate) generation: u64,
}

impl Default for BehaviorSnapshot {
    fn default() -> Self {
        Self {
            rects: PaneRects::default(),
            fantasia: FantasiaState::Rest,
            active_node: OrreryNode::Core,
            prev_node: OrreryNode::Core,
            node_visits: [0; 6],
            turn_running: false,
            active_tool: false,
            pending_approval: false,
            stuck: false,
            files_touched: 0,
            cache_hit_pct: None,
            momentum_mult_tenths: 10,
            momentum_tier: 0,
            status_line: String::new(),
            recent_steps: Vec::new(),
            breakthrough_seq: 0,
            breakthrough_at: None,
            fault_at: None,
            submit_pulse_at: None,
            submit_pulses: [None; MAX_SUBMIT_PULSES],
            transition_at: None,
            transition_pulses: [None; MAX_TRANSITION_PULSES],
            return_pulses: [None; MAX_RETURN_PULSES],
            last_response_pulse_at: None,
            menu_opened_at: None,
            menu_closed_at: None,
            last_menu_rect: None,
            last_menu_geom: MenuGeometry::default(),
            stage_opened_at: None,
            stage_closed_at: None,
            last_stage_panel: None,
            tool_ledger_opened_at: None,
            tool_ledger_closed_at: None,
            last_tool_ledger: None,
            panel_pulses: [None; MAX_PANEL_PULSES],
            generation: 0,
        }
    }
}

impl BehaviorSnapshot {
    /// Progress `0.0..=1.0` of the most recent composer → Core submit pulse, or `None` once settled.
    pub(crate) fn submit_pulse_progress(&self, now: Instant) -> Option<f32> {
        let (pulses, count) = self.active_submit_pulses(now);
        pulses.into_iter().take(count).flatten().reduce(f32::min)
    }

    /// All concurrently in-flight composer → Core submit pulses `(progress 0..=1)` without
    /// cancelling or overwriting one another.
    pub(crate) fn active_submit_pulses(&self, now: Instant) -> ([Option<f32>; MAX_SUBMIT_PULSES], usize) {
        let mut out = [None; MAX_SUBMIT_PULSES];
        let mut count = 0usize;
        let mut saw_legacy = false;
        for at in self.submit_pulses.into_iter().flatten() {
            if self.submit_pulse_at == Some(at) {
                saw_legacy = true;
            }
            let secs = now.saturating_duration_since(at).as_secs_f32();
            if secs < SUBMIT_PULSE_SECS && count < MAX_SUBMIT_PULSES {
                out[count] = Some((secs / SUBMIT_PULSE_SECS).clamp(0.0, 1.0));
                count += 1;
            }
        }
        if !saw_legacy
            && let Some(at) = self.submit_pulse_at
            && count < MAX_SUBMIT_PULSES
        {
            let secs = now.saturating_duration_since(at).as_secs_f32();
            if secs < SUBMIT_PULSE_SECS {
                out[count] = Some((secs / SUBMIT_PULSE_SECS).clamp(0.0, 1.0));
                count += 1;
            }
        }
        (out, count)
    }

    /// Progress `0.0..=1.0` of the most recent node-to-node transition pulse, or `None` once settled.
    pub(crate) fn transition_progress(&self, now: Instant) -> Option<f32> {
        let (pulses, count) = self.active_transition_pulses(now);
        pulses
            .into_iter()
            .take(count)
            .flatten()
            .map(|(_, _, p)| p)
            .reduce(f32::min)
    }

    /// All concurrently in-flight node -> node transition comets `(from, to, progress 0..=1)`.
    pub(crate) fn active_transition_pulses(
        &self,
        now: Instant,
    ) -> ([Option<(OrreryNode, OrreryNode, f32)>; MAX_TRANSITION_PULSES], usize) {
        let mut out = [None; MAX_TRANSITION_PULSES];
        let mut count = 0usize;
        let mut saw_legacy = false;
        for slot in self.transition_pulses.into_iter().flatten() {
            if self.transition_at == Some(slot.started_at) {
                saw_legacy = true;
            }
            let secs = now.saturating_duration_since(slot.started_at).as_secs_f32();
            if secs < TRANSITION_PULSE_SECS && count < MAX_TRANSITION_PULSES {
                out[count] = Some((
                    slot.from,
                    slot.to,
                    (secs / TRANSITION_PULSE_SECS).clamp(0.0, 1.0),
                ));
                count += 1;
            }
        }
        if !saw_legacy
            && let Some(at) = self.transition_at
            && count < MAX_TRANSITION_PULSES
        {
            let secs = now.saturating_duration_since(at).as_secs_f32();
            if secs < TRANSITION_PULSE_SECS {
                out[count] = Some((
                    self.prev_node,
                    self.active_node,
                    (secs / TRANSITION_PULSE_SECS).clamp(0.0, 1.0),
                ));
                count += 1;
            }
        }
        (out, count)
    }

    /// Progress `0.0..=1.0` of a verified/breakthrough bloom, or `None` once settled back to stillness.
    pub(crate) fn breakthrough_progress(&self, now: Instant) -> Option<f32> {
        let at = self.breakthrough_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < BREAKTHROUGH_BLOOM_SECS)
            .then_some((secs / BREAKTHROUGH_BLOOM_SECS).clamp(0.0, 1.0))
    }

    /// Progress `0.0..=1.0` of a completed-turn fault tremor before tapering smoothly back to rest.
    pub(crate) fn fault_progress(&self, now: Instant) -> Option<f32> {
        let at = self.fault_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < FAULT_TREMOR_SECS).then_some((secs / FAULT_TREMOR_SECS).clamp(0.0, 1.0))
    }

    /// Active peripheral return pulses `(source_node, progress 0..=1, verified)` still in flight.
    pub(crate) fn active_return_pulses(
        &self,
        now: Instant,
    ) -> ([Option<(OrreryNode, f32, bool)>; MAX_RETURN_PULSES], usize) {
        let mut out = [None; MAX_RETURN_PULSES];
        let mut count = 0usize;
        for slot in self.return_pulses.into_iter().flatten() {
            let secs = now.saturating_duration_since(slot.started_at).as_secs_f32();
            if secs < RETURN_PULSE_SECS && count < MAX_RETURN_PULSES {
                out[count] = Some((
                    slot.source,
                    (secs / RETURN_PULSE_SECS).clamp(0.0, 1.0),
                    slot.verified,
                ));
                count += 1;
            }
        }
        (out, count)
    }

    /// True if any node -> border -> chat bar return pulse is currently traveling.
    pub(crate) fn has_active_return_pulses(&self, now: Instant) -> bool {
        self.return_pulses.into_iter().flatten().any(|slot| {
            now.saturating_duration_since(slot.started_at).as_secs_f32() < RETURN_PULSE_SECS
        })
    }

    /// Progress `0.0..=1.0` of the Concept D `/model` popover pop-in (`1.0` once settled or untimed).
    pub(crate) fn menu_open_progress(&self, now: Instant) -> f32 {
        if !self.rects.menu_open {
            return 0.0;
        }
        match self.menu_opened_at {
            Some(at) => (now.saturating_duration_since(at).as_secs_f32() / MENU_OPEN_SECS).clamp(0.0, 1.0),
            None => 1.0,
        }
    }

    /// Active pop-in progress `0.0..1.0` while the `/model` popover is opening, or `None` once settled.
    pub(crate) fn menu_open_animating(&self, now: Instant) -> Option<f32> {
        if !self.rects.menu_open {
            return None;
        }
        let at = self.menu_opened_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < MENU_OPEN_SECS).then_some((secs / MENU_OPEN_SECS).clamp(0.0, 1.0))
    }

    /// Progress `0.0..=1.0` of the Concept D `/model` popover pop-out (`1.0` once settled or no close active).
    pub(crate) fn menu_close_progress(&self, now: Instant) -> f32 {
        if self.rects.menu_open || self.last_menu_rect.is_none() {
            return 1.0;
        }
        match self.menu_closed_at {
            Some(at) => (now.saturating_duration_since(at).as_secs_f32() / MENU_CLOSE_SECS).clamp(0.0, 1.0),
            None => 1.0,
        }
    }

    /// Active pop-out progress `0.0..1.0` while the `/model` popover is retracting, or `None` once finished.
    pub(crate) fn menu_close_animating(&self, now: Instant) -> Option<f32> {
        if self.rects.menu_open || self.last_menu_rect.is_none() {
            return None;
        }
        let at = self.menu_closed_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < MENU_CLOSE_SECS).then_some((secs / MENU_CLOSE_SECS).clamp(0.0, 1.0))
    }

    /// Active thin-borderline expand progress `0.0..1.0` while Stage C+D is opening, or `None` once settled.
    pub(crate) fn stage_open_animating(&self, now: Instant) -> Option<f32> {
        if self.rects.stage_panel.is_none() {
            return None;
        }
        let at = self.stage_opened_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < STAGE_OPEN_SECS).then_some((secs / STAGE_OPEN_SECS).clamp(0.0, 1.0))
    }

    /// Active thin-borderline compress-back progress `0.0..1.0` while Stage C+D is closing, or `None` once finished.
    pub(crate) fn stage_close_animating(&self, now: Instant) -> Option<f32> {
        if self.rects.stage_panel.is_some() || self.last_stage_panel.is_none() {
            return None;
        }
        let at = self.stage_closed_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < STAGE_CLOSE_SECS).then_some((secs / STAGE_CLOSE_SECS).clamp(0.0, 1.0))
    }

    /// Active upward expand progress `0.0..1.0` while the top-left tool action drawer opens, or `None` once settled.
    pub(crate) fn tool_ledger_open_animating(&self, now: Instant) -> Option<f32> {
        if self.rects.tool_pill_ledger.is_none() {
            return None;
        }
        let at = self.tool_ledger_opened_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < TOOL_LEDGER_OPEN_SECS).then_some((secs / TOOL_LEDGER_OPEN_SECS).clamp(0.0, 1.0))
    }

    /// Active downward compress-back progress `0.0..1.0` while the top-left tool action drawer closes, or `None` once finished.
    pub(crate) fn tool_ledger_close_animating(&self, now: Instant) -> Option<f32> {
        if self.rects.tool_pill_ledger.is_some() || self.last_tool_ledger.is_none() {
            return None;
        }
        let at = self.tool_ledger_closed_at?;
        let secs = now.saturating_duration_since(at).as_secs_f32();
        (secs < TOOL_LEDGER_CLOSE_SECS).then_some((secs / TOOL_LEDGER_CLOSE_SECS).clamp(0.0, 1.0))
    }

    /// All concurrently in-flight reactive panel-to-Core pulses `(route, progress 0..=1)`.
    /// Every setting/option change launches its own independent comet that finishes its flight
    /// into Core without ever cancelling or interrupting an earlier pulse.
    pub(crate) fn active_panel_pulses(
        &self,
        now: Instant,
    ) -> ([Option<(PanelPulseRoute, f32)>; MAX_PANEL_PULSES], usize) {
        let mut out = [None; MAX_PANEL_PULSES];
        let mut count = 0usize;
        for slot in self.panel_pulses.into_iter().flatten() {
            let secs = now.saturating_duration_since(slot.started_at).as_secs_f32();
            if secs < PANEL_PULSE_SECS && count < MAX_PANEL_PULSES {
                out[count] = Some((slot.route, (secs / PANEL_PULSE_SECS).clamp(0.0, 1.0)));
                count += 1;
            }
        }
        (out, count)
    }

    /// True if any reactive panel-to-Core pulse is currently traveling.
    pub(crate) fn has_active_panel_pulses(&self, now: Instant) -> bool {
        self.panel_pulses.into_iter().flatten().any(|slot| {
            now.saturating_duration_since(slot.started_at).as_secs_f32() < PANEL_PULSE_SECS
        })
    }

    /// Effective Fantasia state at `now`: tapers finished `Verified` blooms and
    /// finished-turn fault tremors back to `Rest` once their decay windows complete
    /// so the line returns to calm stillness (and 0% idle CPU).
    pub(crate) fn effective_fantasia(&self, now: Instant) -> FantasiaState {
        if self.fantasia == FantasiaState::Verified
            && !self.turn_running
            && !self.active_tool
            && self.breakthrough_progress(now).is_none()
        {
            return FantasiaState::Rest;
        }
        if self.fantasia == FantasiaState::Tension
            && !self.turn_running
            && !self.active_tool
            && !self.pending_approval
            && !self.stuck
            && self.fault_at.is_some()
            && self.fault_progress(now).is_none()
        {
            return FantasiaState::Rest;
        }
        self.fantasia
    }

    /// True ONLY when smooth animation frames are needed; false when settled at idle
    /// so the GPU backdrop thread blocks with 0% CPU wakeups.
    pub(crate) fn is_animating(&self, now: Instant) -> bool {
        self.turn_running
            || self.active_tool
            || !self.effective_fantasia(now).is_idle()
            || self.submit_pulse_progress(now).is_some()
            || self.transition_progress(now).is_some()
            || self.breakthrough_progress(now).is_some()
            || self.fault_progress(now).is_some()
            || self.has_active_return_pulses(now)
            || (self.rects.menu_open && self.menu_open_progress(now) < 1.0)
            || self.menu_close_progress(now) < 1.0
            || self.stage_open_animating(now).is_some()
            || self.stage_close_animating(now).is_some()
            || self.tool_ledger_open_animating(now).is_some()
            || self.tool_ledger_close_animating(now).is_some()
            || self.has_active_panel_pulses(now)
    }
}

/// Derive the 6-state Fantasia grammar from live cockpit + stage signals.
pub(crate) fn derive_fantasia_state(
    turn_running: bool,
    active_tool: bool,
    active_node: OrreryNode,
    stuck: bool,
    pending_approval: bool,
    done_fault: bool,
    breakthrough_live: bool,
) -> FantasiaState {
    if pending_approval || stuck || (done_fault && !turn_running) {
        return FantasiaState::Tension;
    }
    if breakthrough_live {
        return FantasiaState::Verified;
    }
    if active_tool {
        return match active_node {
            OrreryNode::Read | OrreryNode::Net | OrreryNode::Mem => FantasiaState::Reading,
            OrreryNode::Build => FantasiaState::Building,
            OrreryNode::Verify => FantasiaState::Verified,
            OrreryNode::Core => FantasiaState::Thinking,
        };
    }
    if turn_running {
        return FantasiaState::Thinking;
    }
    FantasiaState::Rest
}

struct Shared {
    state: Mutex<(BehaviorSnapshot, StageTelemetry)>,
    wake: Condvar,
}

static SHARED: LazyLock<Shared> = LazyLock::new(|| Shared {
    state: Mutex::new((BehaviorSnapshot::default(), StageTelemetry::default())),
    wake: Condvar::new(),
});

/// Publish the latest telemetry from `MiniStage`.
pub(crate) fn note_stage_telemetry(telemetry: StageTelemetry) {
    let Ok(mut guard) = SHARED.state.lock() else {
        return;
    };
    let (snap, stored) = &mut *guard;
    if *stored == telemetry {
        return;
    }
    let now = Instant::now();
    if telemetry.active_node != snap.active_node {
        snap.transition_at = Some(now);
        push_transition_pulse_slot(
            &mut snap.transition_pulses,
            snap.active_node,
            telemetry.active_node,
            now,
        );
    }
    if telemetry.breakthrough_seq > snap.breakthrough_seq
        || (telemetry.done_ok && !stored.done_ok)
    {
        snap.breakthrough_at = Some(now);
        push_return_pulse_slot(&mut snap.return_pulses, OrreryNode::Verify, now, true);
    }
    if telemetry.done_fault && !stored.done_fault {
        snap.fault_at = Some(now);
    } else if telemetry.turn_running {
        snap.fault_at = None;
    }
    snap.active_node = telemetry.active_node;
    snap.prev_node = telemetry.prev_node;
    snap.node_visits = telemetry.node_visits;
    snap.turn_running = telemetry.turn_running;
    snap.active_tool = telemetry.active_tool;
    snap.stuck = telemetry.stuck;
    snap.files_touched = telemetry.files_touched;
    snap.cache_hit_pct = telemetry.cache_hit_pct;
    snap.momentum_mult_tenths = telemetry.momentum_mult_tenths.max(10);
    snap.momentum_tier = telemetry.momentum_tier;
    snap.status_line = telemetry.status_line.clone();
    snap.recent_steps = telemetry.recent_steps.clone();
    snap.breakthrough_seq = telemetry.breakthrough_seq;
    let breakthrough_live = snap.breakthrough_progress(now).is_some();
    let fault_live =
        telemetry.done_fault && !telemetry.turn_running && snap.fault_progress(now).is_some();
    snap.fantasia = derive_fantasia_state(
        telemetry.turn_running,
        telemetry.active_tool,
        telemetry.active_node,
        telemetry.stuck,
        snap.pending_approval,
        fault_live,
        breakthrough_live,
    );
    *stored = telemetry;
    snap.generation = snap.generation.wrapping_add(1);
    SHARED.wake.notify_all();
}

fn push_return_pulse_slot(
    slots: &mut [Option<ReturnPulse>; MAX_RETURN_PULSES],
    source: OrreryNode,
    now: Instant,
    verified: bool,
) {
    // Prefer an expired/empty slot; otherwise evict the oldest pulse so back-to-back
    // completions glide around the perimeter without interrupting each other.
    let mut target = 0usize;
    let mut oldest = now;
    for (i, slot) in slots.iter().enumerate() {
        match slot {
            None => {
                target = i;
                break;
            }
            Some(p)
                if now.saturating_duration_since(p.started_at).as_secs_f32()
                    >= RETURN_PULSE_SECS =>
            {
                target = i;
                break;
            }
            Some(p) if p.started_at < oldest => {
                oldest = p.started_at;
                target = i;
            }
            _ => {}
        }
    }
    slots[target] = Some(ReturnPulse {
        source,
        started_at: now,
        verified,
    });
}

fn push_submit_pulse_slot(slots: &mut [Option<Instant>; MAX_SUBMIT_PULSES], now: Instant) {
    let mut target = 0usize;
    let mut oldest = now;
    for (i, slot) in slots.iter().enumerate() {
        match slot {
            None => {
                target = i;
                break;
            }
            Some(at) if now.saturating_duration_since(*at).as_secs_f32() >= SUBMIT_PULSE_SECS => {
                target = i;
                break;
            }
            Some(at) if *at < oldest => {
                oldest = *at;
                target = i;
            }
            _ => {}
        }
    }
    slots[target] = Some(now);
}

fn push_transition_pulse_slot(
    slots: &mut [Option<TransitionPulse>; MAX_TRANSITION_PULSES],
    from: OrreryNode,
    to: OrreryNode,
    now: Instant,
) {
    let mut target = 0usize;
    let mut oldest = now;
    for (i, slot) in slots.iter().enumerate() {
        match slot {
            None => {
                target = i;
                break;
            }
            Some(p)
                if now.saturating_duration_since(p.started_at).as_secs_f32()
                    >= TRANSITION_PULSE_SECS =>
            {
                target = i;
                break;
            }
            Some(p) if p.started_at < oldest => {
                oldest = p.started_at;
                target = i;
            }
            _ => {}
        }
    }
    slots[target] = Some(TransitionPulse {
        from,
        to,
        started_at: now,
    });
}

fn push_panel_pulse_slot(
    slots: &mut [Option<PanelPulse>; MAX_PANEL_PULSES],
    route: PanelPulseRoute,
    now: Instant,
) {
    let mut target = 0usize;
    let mut oldest = now;
    for (i, slot) in slots.iter().enumerate() {
        match slot {
            None => {
                target = i;
                break;
            }
            Some(p)
                if now.saturating_duration_since(p.started_at).as_secs_f32()
                    >= PANEL_PULSE_SECS =>
            {
                target = i;
                break;
            }
            Some(p) if p.started_at < oldest => {
                oldest = p.started_at;
                target = i;
            }
            _ => {}
        }
    }
    slots[target] = Some(PanelPulse {
        route,
        started_at: now,
    });
}

/// Fire a crisp light pulse from the composer's right edge across the divider into `Core`.
pub(crate) fn note_prompt_submitted() {
    let Ok(mut guard) = SHARED.state.lock() else {
        return;
    };
    let (snap, _) = &mut *guard;
    let now = Instant::now();
    snap.submit_pulse_at = Some(now);
    push_submit_pulse_slot(&mut snap.submit_pulses, now);
    snap.last_response_pulse_at = None;
    snap.generation = snap.generation.wrapping_add(1);
    SHARED.wake.notify_all();
}

/// Fire a thin-thread return signal from a completed/verified Orrery node out to the window
/// border and back into the bottom border of the main chat bar.
pub(crate) fn note_return_signal(source: OrreryNode, verified: bool) {
    let Ok(mut guard) = SHARED.state.lock() else {
        return;
    };
    let (snap, _) = &mut *guard;
    let now = Instant::now();
    push_return_pulse_slot(&mut snap.return_pulses, source, now, verified);
    snap.generation = snap.generation.wrapping_add(1);
    SHARED.wake.notify_all();
}

/// Route a smooth debounced return signal back to the main chat bar as the model streams
/// response tokens (sourced from the last active Orrery node or `Core` in pure chat).
pub(crate) fn note_model_responding() {
    let Ok(mut guard) = SHARED.state.lock() else {
        return;
    };
    let (snap, _) = &mut *guard;
    let now = Instant::now();
    if let Some(last) = snap.last_response_pulse_at
        && now.saturating_duration_since(last).as_secs_f32() < RESPONSE_PULSE_COOLDOWN_SECS
    {
        return;
    }
    let source = if snap.active_node != OrreryNode::Core {
        snap.active_node
    } else if snap.prev_node != OrreryNode::Core {
        snap.prev_node
    } else {
        OrreryNode::Core
    };
    let verified = source == OrreryNode::Verify || snap.breakthrough_progress(now).is_some();
    snap.last_response_pulse_at = Some(now);
    push_return_pulse_slot(&mut snap.return_pulses, source, now, verified);
    snap.generation = snap.generation.wrapping_add(1);
    SHARED.wake.notify_all();
}

/// Fire a final completion return pulse back into the main chat bar when a turn finishes cleanly.
pub(crate) fn note_model_response_finished() {
    let Ok(mut guard) = SHARED.state.lock() else {
        return;
    };
    let (snap, _) = &mut *guard;
    let now = Instant::now();
    let verified = snap.node_visits[OrreryNode::Verify.index()] > 0
        || snap.breakthrough_progress(now).is_some();
    let source = if verified {
        OrreryNode::Verify
    } else if snap.active_node != OrreryNode::Core {
        snap.active_node
    } else {
        OrreryNode::Core
    };
    snap.last_response_pulse_at = Some(now);
    push_return_pulse_slot(&mut snap.return_pulses, source, now, verified);
    snap.generation = snap.generation.wrapping_add(1);
    SHARED.wake.notify_all();
}

/// Publish frame layout rects and cockpit-level turn/reasoning/approval signals once per frame.
pub(crate) fn publish_frame(
    rects: PaneRects,
    turn_running: bool,
    active_tool: bool,
    active_node_hint: Option<OrreryNode>,
    pending_approval: bool,
    just_verified: bool,
) {
    let Ok(mut guard) = SHARED.state.lock() else {
        return;
    };
    let (snap, stored) = &mut *guard;
    let now = Instant::now();
    let effective_turn = turn_running || stored.turn_running;
    let effective_tool = active_tool || stored.active_tool;
    let effective_node = active_node_hint.unwrap_or(stored.active_node);
    if just_verified && snap.breakthrough_progress(now).is_none() {
        snap.breakthrough_at = Some(now);
    }
    if effective_turn {
        snap.fault_at = None;
    }
    let breakthrough_live = snap.breakthrough_progress(now).is_some();
    let fault_live = stored.done_fault && !effective_turn && snap.fault_progress(now).is_some();
    let next_fantasia = derive_fantasia_state(
        effective_turn,
        effective_tool,
        effective_node,
        stored.stuck,
        pending_approval,
        fault_live,
        breakthrough_live,
    );

    let changed = snap.rects != rects
        || snap.fantasia != next_fantasia
        || snap.turn_running != effective_turn
        || snap.active_tool != effective_tool
        || snap.pending_approval != pending_approval
        || snap.active_node != effective_node;
    if !changed {
        // Release transient close geometry once the ~0.18s..0.20s pop-outs have settled.
        if !rects.menu_open
            && snap.last_menu_rect.is_some()
            && snap.menu_close_animating(now).is_none()
        {
            snap.last_menu_rect = None;
            snap.last_menu_geom = MenuGeometry::default();
            snap.menu_closed_at = None;
        }
        if rects.stage_panel.is_none()
            && snap.last_stage_panel.is_some()
            && snap.stage_close_animating(now).is_none()
        {
            snap.last_stage_panel = None;
            snap.stage_closed_at = None;
        }
        if rects.tool_pill_ledger.is_none()
            && snap.last_tool_ledger.is_some()
            && snap.tool_ledger_close_animating(now).is_none()
        {
            snap.last_tool_ledger = None;
            snap.tool_ledger_closed_at = None;
        }
        return;
    }
    let was_ledger_open = snap.rects.tool_pill_ledger.is_some();
    let is_ledger_open = rects.tool_pill_ledger.is_some();
    if !was_ledger_open && is_ledger_open {
        snap.tool_ledger_opened_at = Some(now);
        snap.tool_ledger_closed_at = None;
        snap.last_tool_ledger = rects.tool_pill_ledger;
    } else if is_ledger_open {
        snap.last_tool_ledger = rects.tool_pill_ledger;
    } else if was_ledger_open {
        snap.tool_ledger_closed_at = Some(now);
        snap.tool_ledger_opened_at = None;
        if snap.last_tool_ledger.is_none() {
            snap.last_tool_ledger = snap.rects.tool_pill_ledger;
        }
    } else if snap.last_tool_ledger.is_some() && snap.tool_ledger_close_animating(now).is_none() {
        snap.last_tool_ledger = None;
        snap.tool_ledger_closed_at = None;
    }
    let was_stage_open = snap.rects.stage_panel.is_some();
    let is_stage_open = rects.stage_panel.is_some();
    if !was_stage_open && is_stage_open {
        snap.stage_opened_at = Some(now);
        snap.stage_closed_at = None;
        snap.last_stage_panel = rects.stage_panel;
    } else if is_stage_open {
        snap.last_stage_panel = rects.stage_panel;
    } else if was_stage_open {
        snap.stage_closed_at = Some(now);
        snap.stage_opened_at = None;
        if snap.last_stage_panel.is_none() {
            snap.last_stage_panel = snap.rects.stage_panel;
        }
    } else if snap.last_stage_panel.is_some() && snap.stage_close_animating(now).is_none() {
        snap.last_stage_panel = None;
        snap.stage_closed_at = None;
    }
    let was_menu_open = snap.rects.menu_open;
    if !was_menu_open && rects.menu_open {
        snap.menu_opened_at = Some(now);
        snap.menu_closed_at = None;
        snap.last_menu_rect = rects.model_menu;
        snap.last_menu_geom = rects.menu_geom;
    } else if rects.menu_open {
        if rects.model_menu.is_some() {
            snap.last_menu_rect = rects.model_menu;
            snap.last_menu_geom = rects.menu_geom;
        }
    } else if was_menu_open {
        snap.menu_closed_at = Some(now);
        snap.menu_opened_at = None;
        if snap.last_menu_rect.is_none() {
            snap.last_menu_rect = snap.rects.model_menu;
            snap.last_menu_geom = snap.rects.menu_geom;
        }
    } else if snap.last_menu_rect.is_some() && snap.menu_close_animating(now).is_none() {
        snap.last_menu_rect = None;
        snap.last_menu_geom = MenuGeometry::default();
        snap.menu_closed_at = None;
    }
    if effective_node != snap.active_node {
        let prev = snap.active_node;
        snap.prev_node = prev;
        snap.active_node = effective_node;
        snap.transition_at = Some(now);
        push_transition_pulse_slot(&mut snap.transition_pulses, prev, effective_node, now);
    }
    snap.rects = rects;
    snap.fantasia = next_fantasia;
    snap.turn_running = effective_turn;
    snap.active_tool = effective_tool;
    snap.pending_approval = pending_approval;
    snap.generation = snap.generation.wrapping_add(1);
    SHARED.wake.notify_all();
}

/// Wake the optical backdrop thread immediately after a live visual setting
/// change (such as switching between Frost and Deep Dark themes) while idle.
pub(crate) fn notify_visual_change() {
    if let Ok(mut guard) = SHARED.state.lock() {
        guard.0.generation = guard.0.generation.wrapping_add(1);
        SHARED.wake.notify_all();
    }
}

static PANEL_PULSE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Monotonic sequence number for reactive popup card pulses (read by `glass::set_card`).
pub(crate) fn panel_pulse_seq() -> u64 {
    PANEL_PULSE_SEQ.load(std::sync::atomic::Ordering::Relaxed)
}

/// Fire an independent reactive photonic pulse from a popped-up panel/settings change along
/// its connecting optical circuit wire straight into `Core` without cancelling any in-flight pulse.
pub(crate) fn note_panel_pulse(route: PanelPulseRoute) {
    PANEL_PULSE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut guard) = SHARED.state.lock() {
        let now = Instant::now();
        push_panel_pulse_slot(&mut guard.0.panel_pulses, route, now);
        guard.0.generation = guard.0.generation.wrapping_add(1);
        SHARED.wake.notify_all();
    }
}

/// Read the latest snapshot without blocking.
pub(crate) fn snapshot() -> BehaviorSnapshot {
    SHARED
        .state
        .lock()
        .map(|g| g.0.clone())
        .unwrap_or_default()
}

/// Block until either `generation != last_gen` or `timeout` elapses.
/// Passing `timeout = None` parks the thread completely at rest (`0%` CPU).
#[cfg(feature = "glass")]
pub(crate) fn wait_for_change(last_gen: u64, timeout: Option<Duration>) -> BehaviorSnapshot {
    let Ok(guard) = SHARED.state.lock() else {
        return BehaviorSnapshot::default();
    };
    if guard.0.generation != last_gen {
        return guard.0.clone();
    }
    let guard = match timeout {
        Some(dur) => SHARED
            .wake
            .wait_timeout_while(guard, dur, |g| g.0.generation == last_gen)
            .map(|(g, _)| g)
            .unwrap_or_else(|e| e.into_inner().0),
        None => SHARED
            .wake
            .wait_while(guard, |g| g.0.generation == last_gen)
            .unwrap_or_else(|e| e.into_inner()),
    };
    guard.0.clone()
}

/// Width in terminal cells of the frameless vertical Fantasia gutter beside CoT/telemetry.
pub(crate) const fn fantasia_gutter_width(bay_inner_width: u16) -> u16 {
    if bay_inner_width >= 38 {
        5
    } else if bay_inner_width >= 24 {
        4
    } else if bay_inner_width >= 18 {
        3
    } else {
        0
    }
}

/// Render the 6-state vertical *Fantasia* living line in plain terminals using
/// `dotmax` 2×4 Braille inside the frameless left gutter of the Agent Bay.
pub(crate) fn render_fantasia_braille(
    frame: &mut ratatui::Frame,
    area: Rect,
    state: FantasiaState,
    t: f32,
    bloom_decay: f32,
) {
    use dotmax::BrailleGrid;
    use dotmax::primitives::draw_line_colored;
    use ratatui::style::Color;

    if area.width < 2 || area.height < 3 {
        return;
    }
    let Ok(mut grid) = BrailleGrid::new(usize::from(area.width), usize::from(area.height)) else {
        return;
    };
    let dot_w = (usize::from(area.width) * 2) as f32;
    let dot_h = (usize::from(area.height) * 4) as f32;
    let cx = dot_w * 0.5;
    let half_w = (dot_w * 0.44).max(1.5);

    if state == FantasiaState::Rest {
        let _ = draw_line_colored(
            &mut grid,
            cx.round() as i32,
            0,
            cx.round() as i32,
            (dot_h as i32).saturating_sub(1),
            dotmax::Color::rgb(78, 108, 130),
            None,
        );
    } else {
        let (primary, secondary, strands) = match state {
            FantasiaState::Rest => (
                dotmax::Color::rgb(78, 108, 130),
                dotmax::Color::rgb(78, 108, 130),
                1,
            ),
            FantasiaState::Thinking => (
                dotmax::Color::rgb(88, 224, 255),
                dotmax::Color::rgb(245, 190, 96),
                2,
            ),
            FantasiaState::Reading => (
                dotmax::Color::rgb(112, 220, 255),
                dotmax::Color::rgb(176, 240, 255),
                3,
            ),
            FantasiaState::Building => (
                dotmax::Color::rgb(255, 184, 72),
                dotmax::Color::rgb(255, 220, 128),
                2,
            ),
            FantasiaState::Verified => (
                dotmax::Color::rgb(255, 210, 96),
                dotmax::Color::rgb(64, 242, 174),
                2,
            ),
            FantasiaState::Tension => (
                dotmax::Color::rgb(255, 92, 86),
                dotmax::Color::rgb(255, 160, 68),
                2,
            ),
        };
        let steps = (area.height as usize * 3).clamp(12, 64);
        for strand in (0..strands).rev() {
            let color = if strand == 0 { primary } else { secondary };
            let mut prev: Option<(i32, i32)> = None;
            for i in 0..=steps {
                let u = i as f32 / steps as f32;
                let y = (u * (dot_h - 1.0)).round() as i32;
                let dx =
                    crate::ui::orrery::fantasia_displacement(state, u, t, strand, bloom_decay)
                        * half_w;
                let x = (cx + dx).round().clamp(0.0, dot_w - 1.0) as i32;
                if let Some((px, py)) = prev {
                    let _ = draw_line_colored(&mut grid, px, py, x, y, color, None);
                }
                prev = Some((x, y));
            }
        }
    }

    let buf = frame.buffer_mut();
    for cy in 0..usize::from(area.height) {
        for cx_cell in 0..usize::from(area.width) {
            let ch = grid.get_char(cx_cell, cy);
            if ch == '⠀' {
                continue;
            }
            let fg = grid
                .get_color(cx_cell, cy)
                .map(|c| Color::Rgb(c.r, c.g, c.b))
                .unwrap_or(Color::Rgb(58, 78, 96));
            if let Some(cell) = buf.cell_mut((area.x + cx_cell as u16, area.y + cy as u16)) {
                cell.set_char(ch).set_fg(fg).set_bg(Color::Reset);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_all_six_fantasia_states_in_priority_order() {
        assert_eq!(
            derive_fantasia_state(false, false, OrreryNode::Core, false, false, false, false),
            FantasiaState::Rest
        );
        assert_eq!(
            derive_fantasia_state(true, false, OrreryNode::Core, false, false, false, false),
            FantasiaState::Thinking
        );
        assert_eq!(
            derive_fantasia_state(true, true, OrreryNode::Read, false, false, false, false),
            FantasiaState::Reading
        );
        assert_eq!(
            derive_fantasia_state(true, true, OrreryNode::Build, false, false, false, false),
            FantasiaState::Building
        );
        assert_eq!(
            derive_fantasia_state(false, false, OrreryNode::Verify, false, false, false, true),
            FantasiaState::Verified
        );
        assert_eq!(
            derive_fantasia_state(true, true, OrreryNode::Build, true, false, false, true),
            FantasiaState::Tension
        );
        assert_eq!(
            derive_fantasia_state(false, false, OrreryNode::Core, false, true, false, false),
            FantasiaState::Tension
        );
    }

    #[test]
    fn classifies_verify_vs_build_activities() {
        assert!(OrreryNode::is_verify_activity("running", "cargo test -p angel-gpu"));
        assert!(OrreryNode::is_verify_activity("verifying", "pytest tests/"));
        assert!(!OrreryNode::is_verify_activity("editing", "src/render.rs"));
    }

    #[test]
    fn settled_idle_snapshot_stops_animating() {
        let now = Instant::now();
        let snap = BehaviorSnapshot::default();
        assert!(!snap.is_animating(now));

        let mut pulsed = snap.clone();
        pulsed.submit_pulse_at = Some(now);
        assert!(pulsed.is_animating(now));
        let later = now + Duration::from_secs_f32(SUBMIT_PULSE_SECS + 0.1);
        assert!(!pulsed.is_animating(later));

        let mut verified = snap.clone();
        verified.fantasia = FantasiaState::Verified;
        verified.breakthrough_at = Some(now);
        assert_eq!(verified.effective_fantasia(now), FantasiaState::Verified);
        assert!(verified.is_animating(now));
        let after_bloom = now + Duration::from_secs_f32(BREAKTHROUGH_BLOOM_SECS + 0.2);
        assert_eq!(verified.effective_fantasia(after_bloom), FantasiaState::Rest);
        assert!(!verified.is_animating(after_bloom));

        let mut faulted = snap.clone();
        faulted.fantasia = FantasiaState::Tension;
        faulted.fault_at = Some(now);
        assert_eq!(faulted.effective_fantasia(now), FantasiaState::Tension);
        assert!(faulted.is_animating(now));
        let after_fault = now + Duration::from_secs_f32(FAULT_TREMOR_SECS + 0.2);
        assert_eq!(faulted.effective_fantasia(after_fault), FantasiaState::Rest);
        assert!(!faulted.is_animating(after_fault));

        let mut approval = faulted;
        approval.pending_approval = true;
        assert_eq!(approval.effective_fantasia(after_fault), FantasiaState::Tension);
        assert!(approval.is_animating(after_fault));

        // Concept D `/model` popover open & close animation windows settle cleanly to 0% idle CPU.
        let mut menu = BehaviorSnapshot::default();
        menu.rects.menu_open = true;
        menu.rects.model_menu = Some(Rect::new(16, 2, 48, 18));
        menu.menu_opened_at = Some(now);
        assert!(menu.is_animating(now));
        assert!(menu.menu_open_progress(now + Duration::from_millis(130)) > 0.45);
        let after_open = now + Duration::from_secs_f32(MENU_OPEN_SECS + 0.05);
        assert_eq!(menu.menu_open_progress(after_open), 1.0);
        assert!(!menu.is_animating(after_open), "settled open menu parks at 0% idle CPU");

        menu.rects.menu_open = false;
        menu.last_menu_rect = menu.rects.model_menu;
        menu.menu_opened_at = None;
        menu.menu_closed_at = Some(after_open);
        assert!(menu.is_animating(after_open));
        assert!(menu.menu_close_progress(after_open + Duration::from_millis(90)) > 0.45);
        let after_close = after_open + Duration::from_secs_f32(MENU_CLOSE_SECS + 0.05);
        assert_eq!(menu.menu_close_progress(after_close), 1.0);
        assert!(!menu.is_animating(after_close), "settled closed menu parks at 0% idle CPU");

        // Concurrent overlapping panel, submit, and transition pulses stay independent and settle to 0% CPU.
        let mut multi = BehaviorSnapshot::default();
        push_panel_pulse_slot(&mut multi.panel_pulses, PanelPulseRoute::ComposerBus, now);
        push_panel_pulse_slot(
            &mut multi.panel_pulses,
            PanelPulseRoute::FantasiaStem { lane: 2 },
            now + Duration::from_millis(120),
        );
        push_panel_pulse_slot(
            &mut multi.panel_pulses,
            PanelPulseRoute::FantasiaStem { lane: 3 },
            now + Duration::from_millis(240),
        );
        let (_, pcount) = multi.active_panel_pulses(now + Duration::from_millis(300));
        assert_eq!(pcount, 3, "overlapping panel pulses must coexist without cancelling one another");
        assert!(multi.is_animating(now + Duration::from_millis(300)));
        let after_all = now + Duration::from_secs_f32(PANEL_PULSE_SECS + 0.35);
        assert_eq!(multi.active_panel_pulses(after_all).1, 0);
        assert!(!multi.is_animating(after_all));
    }
}
