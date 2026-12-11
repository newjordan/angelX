use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders},
};

pub use angel_plug::palette::{
    HUD_BLUE, HUD_DANGER, HUD_DIM, HUD_GOLD, HUD_PHOSPHOR, HUD_PURPLE, HUD_TEXT, HUD_VERIFIED,
};
pub const HUD_MODAL_BG: ratatui::style::Color = ratatui::style::Color::Rgb(7, 13, 22);
pub const HUD_PICK_BG: ratatui::style::Color = ratatui::style::Color::Rgb(16, 44, 68);

/// Cockpit visual backdrop & optical-glass surface theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VisualTheme {
    /// Default frozen-lake midnight obsidian optical glass theme.
    #[default]
    Frost,
    /// Dark: pure pitch-black (#000000) OLED background with smoked jet-black glass chrome.
    DeepDark,
    /// Neon: direct `frost-glass.css` electric cyan specular highlights & royal-violet shadows.
    Neon,
    /// Matrix: modern obsidian-emerald photonic glass with phosphor-mint optical circuitry.
    Matrix,
}

/// Simulated glass reflection & colored shadow intensity (inspired by `frost-glass.css`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassLighting {
    /// Balanced per theme: Electric on Neon, refined optical on Frost/Matrix, sleek on Dark.
    #[default]
    Auto,
    /// Full `frost-glass.css` directional 135° reflection sweep & colored shadow glow on all themes.
    Electric,
    /// Ultra-quiet matte smoked glass with minimal surface glare.
    Subtle,
}

impl GlassLighting {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Electric, Self::Subtle];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Electric => "electric",
            Self::Subtle => "subtle",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Electric => "Electric",
            Self::Subtle => "Subtle",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Auto => "Theme-tuned light reflections & shadow depth",
            Self::Electric => "Full frost-glass.css specular reflections & glow",
            Self::Subtle => "Ultra-quiet matte smoked optical glass",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" | "balanced" => Some(Self::Auto),
            "electric" | "frost-glass" | "glow" | "high" | "on" => Some(Self::Electric),
            "subtle" | "matte" | "low" | "quiet" | "off" => Some(Self::Subtle),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Electric,
            Self::Electric => Self::Subtle,
            Self::Subtle => Self::Auto,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Auto => Self::Subtle,
            Self::Electric => Self::Auto,
            Self::Subtle => Self::Electric,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Auto => 1,
            Self::Electric => 2,
            Self::Subtle => 3,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Auto),
            2 => Some(Self::Electric),
            3 => Some(Self::Subtle),
            _ => None,
        }
    }
}

/// Ambient motion & breathing amplitude for living borderlines, Fantasia silk, and lattices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AmbientMotion {
    #[default]
    Full,
    Calm,
    Minimal,
}

impl AmbientMotion {
    pub const ALL: [Self; 3] = [Self::Full, Self::Calm, Self::Minimal];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Calm => "calm",
            Self::Minimal => "minimal",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Calm => "Calm",
            Self::Minimal => "Minimal",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Full => "Full fluid harmonics, border swells & crystal pulse",
            Self::Calm => "Softened ambient waves with gentle cadence",
            Self::Minimal => "Restrained hairline resonance only",
        }
    }

    pub const fn scale(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::Calm => 0.62,
            Self::Minimal => 0.28,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "default" | "high" | "normal" => Some(Self::Full),
            "calm" | "soft" | "medium" | "gentle" => Some(Self::Calm),
            "minimal" | "low" | "quiet" | "reduced" => Some(Self::Minimal),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Full => Self::Calm,
            Self::Calm => Self::Minimal,
            Self::Minimal => Self::Full,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Full => Self::Minimal,
            Self::Calm => Self::Full,
            Self::Minimal => Self::Calm,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Full => 1,
            Self::Calm => 2,
            Self::Minimal => 3,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Full),
            2 => Some(Self::Calm),
            3 => Some(Self::Minimal),
            _ => None,
        }
    }
}

/// Thin-borderline silk bloom mode along the composer rail and active loop strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderBloom {
    #[default]
    LivingSilk,
    Hairline,
}

impl BorderBloom {
    pub const ALL: [Self; 2] = [Self::LivingSilk, Self::Hairline];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LivingSilk => "silk",
            Self::Hairline => "hairline",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::LivingSilk => "Living Silk",
            Self::Hairline => "Hairline",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::LivingSilk => "Thin borderlines expand into silk waves, then compress back",
            Self::Hairline => "Crisp etched 1px optical hairline with subtle progress bead",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "silk" | "living" | "living-silk" | "bloom" | "on" | "default" => Some(Self::LivingSilk),
            "hairline" | "thin" | "minimal" | "off" => Some(Self::Hairline),
            _ => None,
        }
    }

    pub const fn toggled(self) -> Self {
        match self {
            Self::LivingSilk => Self::Hairline,
            Self::Hairline => Self::LivingSilk,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::LivingSilk => 1,
            Self::Hairline => 2,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::LivingSilk),
            2 => Some(Self::Hairline),
            _ => None,
        }
    }
}

/// Unified GPU & HUD optical palette for the active `VisualTheme`.
#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub slab_color: [f32; 4],
    pub slab_frost: f32,
    pub slab_depth: f32,
    pub right_slab: Option<([f32; 4], f32, f32)>,
    pub header_color: [f32; 4],
    pub card_panel_rgb: [u8; 3],
    pub card_panel_alpha: f32,
    pub card_rim_rgb: [f32; 3],
    pub card_shadow_rgb: [f32; 3],
    pub card_shadow_strength: f32,
    pub card_accent_rgb: [f32; 3],
    pub card_wire_rgb: [f32; 3],
    pub card_veil_alpha: f32,
    pub popover_color: [f32; 4],
    pub popover_ear_color: [f32; 4],
    pub popover_border: [f32; 4],
    pub pcb_dim: [f32; 4],
    pub pcb_sub: [f32; 4],
    pub pcb_hi: [f32; 4],
    pub orrery_core: [f32; 3],
    pub orrery_read: [f32; 3],
    pub orrery_build: [f32; 3],
    pub orrery_verify: [f32; 3],
    pub orrery_mem: [f32; 3],
    pub orrery_net: [f32; 3],
    pub etched_dim: [f32; 4],
    pub etched_quiet: [f32; 4],
    pub lattice_color: [f32; 4],
    pub lattice_accent: [f32; 4],
    pub bloom_primary: [f32; 3],
    pub bloom_accent: [f32; 3],
    pub fantasia_theme_slot: f32,
    pub stage_plate_fill: [f32; 4],
    pub stage_chip_fill: [f32; 4],
    pub stage_step_fill: [f32; 4],
    pub pill_idle_fill: [f32; 4],
    pub pill_lit_fill: [f32; 4],
    pub pill_idle_border: [f32; 4],
    pub pill_lit_border: [f32; 4],
    pub accent_hud: ratatui::style::Color,
    pub dim_hud: ratatui::style::Color,
}

impl VisualTheme {
    pub const ALL: [Self; 4] = [Self::Frost, Self::DeepDark, Self::Neon, Self::Matrix];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Frost => "frost",
            Self::DeepDark => "dark",
            Self::Neon => "neon",
            Self::Matrix => "matrix",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Frost => "Frost",
            Self::DeepDark => "Dark",
            Self::Neon => "Neon",
            Self::Matrix => "Matrix",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Frost => "frost (frozen-lake obsidian)",
            Self::DeepDark => "dark (pitch-black OLED glass)",
            Self::Neon => "neon (frost-glass.css electric glow)",
            Self::Matrix => "matrix (phosphor emerald glass)",
        }
    }

    pub const fn tagline(self) -> &'static str {
        match self {
            Self::Frost => "Frozen-lake obsidian with etched glacial optics",
            Self::DeepDark => "Pitch-black #000000 OLED void & smoked glass",
            Self::Neon => "frost-glass.css cyan catchlights & violet glow",
            Self::Matrix => "Obsidian-emerald circuitry & phosphor silk",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "frost" | "obsidian" | "default" | "ice" | "slate" | "glass" | "lake" => {
                Some(Self::Frost)
            }
            "deep-dark" | "deepdark" | "deep_dark" | "deep" | "dark" | "black" | "void"
            | "oled" | "pitch" | "pitch-black" | "pitch_black" => Some(Self::DeepDark),
            "neon" | "frost-glass" | "frostglass" | "frost_glass" | "glow" | "electric"
            | "violet" | "indigo" => Some(Self::Neon),
            "matrix" | "green" | "phosphor" | "emerald" | "zion" | "terminal" => {
                Some(Self::Matrix)
            }
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Frost => Self::DeepDark,
            Self::DeepDark => Self::Neon,
            Self::Neon => Self::Matrix,
            Self::Matrix => Self::Frost,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Frost => Self::Matrix,
            Self::DeepDark => Self::Frost,
            Self::Neon => Self::DeepDark,
            Self::Matrix => Self::Neon,
        }
    }

    pub const fn toggled(self) -> Self {
        self.next()
    }

    pub const fn is_deep_dark(self) -> bool {
        matches!(self, Self::DeepDark)
    }

    pub const fn is_neon(self) -> bool {
        matches!(self, Self::Neon)
    }

    pub const fn is_matrix(self) -> bool {
        matches!(self, Self::Matrix)
    }

    pub const fn card_panel_rgb(self) -> Option<[u8; 3]> {
        match self {
            Self::Frost => None,
            // Smoked sapphire-obsidian optical glass slab floating cleanly over #000000 OLED void
            Self::DeepDark => Some([10, 17, 23]),
            // Authentic `frost-glass.css` `--frost-dark-card-bg` smoked royal-indigo glass
            Self::Neon => Some([24, 20, 40]),
            // Deep obsidian-emerald optical glass slab
            Self::Matrix => Some([6, 18, 12]),
        }
    }

    pub fn palette(self) -> ThemePalette {
        let lighting = glass_lighting();
        let adjust_elec = |base: f32| -> f32 {
            match lighting {
                GlassLighting::Auto => base,
                GlassLighting::Electric => (base.max(0.76) + 0.14).clamp(0.0, 1.0),
                GlassLighting::Subtle => (base * 0.25).clamp(0.0, 0.22),
            }
        };
        match self {
            Self::Frost => ThemePalette {
                slab_color: [0.058, 0.078, 0.104, 1.0],
                slab_frost: 0.20,
                slab_depth: 0.48,
                right_slab: Some(([0.058, 0.086, 0.122, 0.28], 0.42, 0.32)),
                header_color: [0.092, 0.128, 0.168, 0.94],
                card_panel_rgb: [7, 13, 22],
                card_panel_alpha: 0.948,
                card_rim_rgb: [0.46, 0.80, 0.94],
                card_shadow_rgb: [0.12, 0.36, 0.62],
                card_shadow_strength: adjust_elec(0.32),
                card_accent_rgb: [0.34, 0.86, 0.98],
                card_wire_rgb: [0.46, 0.80, 0.94],
                card_veil_alpha: 0.56,
                popover_color: [0.048, 0.078, 0.112, 0.964],
                popover_ear_color: [0.052, 0.084, 0.118, 0.95],
                popover_border: [0.46, 0.80, 0.94, 0.94],
                pcb_dim: [0.44, 0.78, 0.94, 0.52],
                pcb_sub: [0.36, 0.66, 0.82, 0.36],
                pcb_hi: [0.54, 0.92, 1.0, 0.88],
                orrery_core: [0.56, 0.88, 1.00],
                orrery_read: [0.42, 0.78, 1.00],
                orrery_build: [0.98, 0.72, 0.28],
                orrery_verify: [0.22, 0.92, 0.64],
                orrery_mem: [0.44, 0.76, 0.98],
                orrery_net: [0.46, 0.80, 1.00],
                etched_dim: [0.48, 0.72, 0.86, 0.42],
                etched_quiet: [0.42, 0.64, 0.80, 0.32],
                lattice_color: [0.24, 0.68, 0.80, 0.76],
                lattice_accent: [0.36, 0.84, 0.94, 1.0],
                bloom_primary: [0.32, 0.84, 0.94],
                bloom_accent: [0.56, 0.94, 0.82],
                fantasia_theme_slot: 1.0,
                stage_plate_fill: [0.056, 0.092, 0.128, 0.34],
                stage_chip_fill: [0.058, 0.104, 0.144, 0.88],
                stage_step_fill: [0.050, 0.088, 0.124, 0.84],
                pill_idle_fill: [0.072, 0.106, 0.145, 0.88],
                pill_lit_fill: [0.095, 0.215, 0.300, 0.95],
                pill_idle_border: [0.38, 0.64, 0.80, 0.52],
                pill_lit_border: [0.44, 0.88, 1.0, 0.92],
                accent_hud: HUD_PHOSPHOR,
                dim_hud: HUD_DIM,
            },
            Self::DeepDark => ThemePalette {
                slab_color: [0.0, 0.0, 0.0, 1.0],
                slab_frost: 0.0,
                slab_depth: 0.0,
                right_slab: None,
                header_color: [0.010, 0.012, 0.016, 0.98],
                card_panel_rgb: [10, 17, 23],
                card_panel_alpha: 0.962,
                card_rim_rgb: [0.46, 0.80, 0.94],
                card_shadow_rgb: [0.08, 0.28, 0.44],
                card_shadow_strength: adjust_elec(0.26),
                card_accent_rgb: [0.34, 0.86, 0.98],
                card_wire_rgb: [0.46, 0.80, 0.94],
                card_veil_alpha: 0.62,
                popover_color: [0.032, 0.052, 0.072, 0.972],
                popover_ear_color: [0.034, 0.056, 0.076, 0.97],
                popover_border: [0.46, 0.80, 0.94, 0.94],
                pcb_dim: [0.44, 0.78, 0.94, 0.62],
                pcb_sub: [0.36, 0.66, 0.82, 0.44],
                pcb_hi: [0.54, 0.92, 1.0, 0.88],
                orrery_core: [0.56, 0.88, 1.00],
                orrery_read: [0.42, 0.78, 1.00],
                orrery_build: [0.98, 0.72, 0.28],
                orrery_verify: [0.22, 0.92, 0.64],
                orrery_mem: [0.44, 0.76, 0.98],
                orrery_net: [0.46, 0.80, 1.00],
                etched_dim: [0.48, 0.72, 0.86, 0.44],
                etched_quiet: [0.42, 0.64, 0.80, 0.34],
                lattice_color: [0.24, 0.68, 0.80, 0.72],
                lattice_accent: [0.36, 0.84, 0.94, 1.0],
                bloom_primary: [0.32, 0.84, 0.94],
                bloom_accent: [0.56, 0.94, 0.82],
                fantasia_theme_slot: 1.0,
                stage_plate_fill: [0.028, 0.050, 0.070, 0.40],
                stage_chip_fill: [0.028, 0.054, 0.078, 0.92],
                stage_step_fill: [0.022, 0.042, 0.062, 0.88],
                pill_idle_fill: [0.032, 0.046, 0.062, 0.92],
                pill_lit_fill: [0.042, 0.114, 0.156, 0.96],
                pill_idle_border: [0.38, 0.64, 0.80, 0.52],
                pill_lit_border: [0.44, 0.88, 1.0, 0.92],
                accent_hud: HUD_PHOSPHOR,
                dim_hud: HUD_DIM,
            },
            Self::Neon => ThemePalette {
                // Signature `frost-glass.css` `--frost-dark-bg` midnight-indigo slab
                // (b > r > g triggers Neon dual-pole cyan/violet atmospheric refraction in WGSL!)
                slab_color: [0.052, 0.044, 0.106, 1.0],
                slab_frost: 0.24,
                slab_depth: 0.52,
                right_slab: Some(([0.054, 0.046, 0.118, 0.26], 0.38, 0.30)),
                header_color: [0.072, 0.060, 0.132, 0.95],
                // `--frost-dark-card-bg`: smoked royal-indigo glass (#181428)
                card_panel_rgb: [24, 20, 40],
                card_panel_alpha: 0.945,
                // Electric sky-cyan top catchlight (`rgba(50, 167, 235)`)
                card_rim_rgb: [0.24, 0.72, 0.98],
                // Electric royal-violet shadow glow (`rgba(135, 80, 236)` / `rgba(59, 36, 187)`)
                card_shadow_rgb: [0.48, 0.24, 0.96],
                card_shadow_strength: adjust_elec(0.92),
                card_accent_rgb: [0.22, 0.84, 1.00],
                card_wire_rgb: [0.42, 0.62, 0.98],
                card_veil_alpha: 0.58,
                popover_color: [0.088, 0.072, 0.156, 0.952],
                popover_ear_color: [0.094, 0.078, 0.168, 0.95],
                popover_border: [0.26, 0.74, 0.98, 0.96],
                pcb_dim: [0.44, 0.58, 0.96, 0.62],
                pcb_sub: [0.48, 0.34, 0.88, 0.44],
                pcb_hi: [0.26, 0.86, 1.00, 0.94],
                orrery_core: [0.34, 0.88, 1.00],
                orrery_read: [0.54, 0.44, 1.00],
                orrery_build: [0.98, 0.68, 0.32],
                orrery_verify: [0.16, 0.94, 0.76],
                orrery_mem: [0.62, 0.42, 0.98],
                orrery_net: [0.24, 0.76, 1.00],
                etched_dim: [0.42, 0.58, 0.94, 0.48],
                etched_quiet: [0.46, 0.34, 0.84, 0.36],
                lattice_color: [0.32, 0.66, 0.96, 0.76],
                lattice_accent: [0.58, 0.36, 0.98, 1.0],
                bloom_primary: [0.22, 0.82, 1.00],
                bloom_accent: [0.58, 0.38, 0.98],
                fantasia_theme_slot: 0.5,
                stage_plate_fill: [0.082, 0.066, 0.148, 0.44],
                stage_chip_fill: [0.092, 0.078, 0.172, 0.92],
                stage_step_fill: [0.076, 0.064, 0.144, 0.88],
                pill_idle_fill: [0.092, 0.078, 0.162, 0.92],
                pill_lit_fill: [0.084, 0.184, 0.286, 0.96],
                pill_idle_border: [0.44, 0.48, 0.92, 0.68],
                pill_lit_border: [0.26, 0.86, 1.00, 0.96],
                accent_hud: ratatui::style::Color::Rgb(103, 232, 249),
                dim_hud: ratatui::style::Color::Rgb(138, 146, 184),
            },
            Self::Matrix => ThemePalette {
                // Sleek modern obsidian-emerald photonic glass (g > b * 1.15 triggers Matrix WGSL)
                slab_color: [0.010, 0.036, 0.020, 1.0],
                slab_frost: 0.22,
                slab_depth: 0.50,
                right_slab: Some(([0.012, 0.044, 0.024, 0.26], 0.36, 0.30)),
                header_color: [0.016, 0.056, 0.030, 0.96],
                card_panel_rgb: [6, 18, 12],
                card_panel_alpha: 0.955,
                card_rim_rgb: [0.18, 0.90, 0.50],
                card_shadow_rgb: [0.04, 0.56, 0.26],
                card_shadow_strength: adjust_elec(0.62),
                card_accent_rgb: [0.22, 0.96, 0.56],
                card_wire_rgb: [0.16, 0.82, 0.44],
                card_veil_alpha: 0.60,
                popover_color: [0.020, 0.062, 0.036, 0.968],
                popover_ear_color: [0.022, 0.068, 0.040, 0.96],
                popover_border: [0.18, 0.90, 0.50, 0.94],
                pcb_dim: [0.16, 0.78, 0.42, 0.58],
                pcb_sub: [0.12, 0.58, 0.32, 0.40],
                pcb_hi: [0.34, 1.00, 0.64, 0.92],
                orrery_core: [0.32, 1.00, 0.62],
                orrery_read: [0.18, 0.88, 0.48],
                orrery_build: [0.84, 0.96, 0.30],
                orrery_verify: [0.46, 1.00, 0.74],
                orrery_mem: [0.14, 0.80, 0.52],
                orrery_net: [0.20, 0.92, 0.54],
                etched_dim: [0.16, 0.74, 0.40, 0.46],
                etched_quiet: [0.12, 0.56, 0.30, 0.34],
                lattice_color: [0.14, 0.76, 0.42, 0.72],
                lattice_accent: [0.32, 0.96, 0.62, 1.0],
                bloom_primary: [0.16, 0.92, 0.50],
                bloom_accent: [0.68, 1.00, 0.46],
                fantasia_theme_slot: 0.15,
                stage_plate_fill: [0.018, 0.056, 0.032, 0.42],
                stage_chip_fill: [0.022, 0.072, 0.042, 0.92],
                stage_step_fill: [0.018, 0.058, 0.034, 0.88],
                pill_idle_fill: [0.020, 0.064, 0.036, 0.92],
                pill_lit_fill: [0.036, 0.162, 0.092, 0.96],
                pill_idle_border: [0.14, 0.68, 0.38, 0.60],
                pill_lit_border: [0.24, 0.98, 0.58, 0.95],
                accent_hud: ratatui::style::Color::Rgb(58, 242, 142),
                dim_hud: ratatui::style::Color::Rgb(86, 148, 112),
            },
        }
    }

    #[cfg(feature = "glass")]
    pub fn card_theme(self) -> angel_glass::card::CardTheme {
        let p = self.palette();
        angel_glass::card::CardTheme {
            panel_rgb: p.card_panel_rgb,
            panel_alpha: p.card_panel_alpha,
            rim_rgb: p.card_rim_rgb,
            shadow_rgb: p.card_shadow_rgb,
            shadow_strength: p.card_shadow_strength,
            accent_rgb: p.card_accent_rgb,
            wire_rgb: p.card_wire_rgb,
            veil_alpha: p.card_veil_alpha,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Frost => 1,
            Self::DeepDark => 2,
            Self::Neon => 3,
            Self::Matrix => 4,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Frost),
            2 => Some(Self::DeepDark),
            3 => Some(Self::Neon),
            4 => Some(Self::Matrix),
            _ => None,
        }
    }
}

static VISUAL_THEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static GLASS_LIGHTING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static AMBIENT_MOTION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static BORDER_BLOOM: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn visual_theme_file() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".angelX/visual-theme"))
}

fn visual_prefs_file() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".angelX/visual-prefs"))
}

fn load_initial_visual_theme() -> VisualTheme {
    for key in ["ANGEL_THEME", "ANGEL_VISUAL_THEME", "ANGEL_GLASS_THEME"] {
        if let Ok(raw) = std::env::var(key)
            && let Some(parsed) = VisualTheme::parse(&raw)
        {
            return parsed;
        }
    }
    #[cfg(not(test))]
    if let Some(path) = visual_theme_file()
        && let Ok(raw) = std::fs::read_to_string(path)
        && let Some(parsed) = VisualTheme::parse(&raw)
    {
        return parsed;
    }
    VisualTheme::Frost
}

fn load_initial_visual_prefs() -> (GlassLighting, AmbientMotion, BorderBloom) {
    let mut lighting = GlassLighting::Auto;
    let mut motion = AmbientMotion::Full;
    let mut bloom = BorderBloom::LivingSilk;
    #[cfg(not(test))]
    if let Some(path) = visual_prefs_file()
        && let Ok(raw) = std::fs::read_to_string(path)
    {
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "lighting" => {
                        if let Some(p) = GlassLighting::parse(v) {
                            lighting = p;
                        }
                    }
                    "motion" => {
                        if let Some(p) = AmbientMotion::parse(v) {
                            motion = p;
                        }
                    }
                    "bloom" => {
                        if let Some(p) = BorderBloom::parse(v) {
                            bloom = p;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if let Ok(v) = std::env::var("ANGEL_GLASS_LIGHTING")
        && let Some(p) = GlassLighting::parse(&v)
    {
        lighting = p;
    }
    if let Ok(v) = std::env::var("ANGEL_AMBIENT_MOTION")
        && let Some(p) = AmbientMotion::parse(&v)
    {
        motion = p;
    }
    if let Ok(v) = std::env::var("ANGEL_BORDER_BLOOM")
        && let Some(p) = BorderBloom::parse(&v)
    {
        bloom = p;
    }
    (lighting, motion, bloom)
}

fn ensure_prefs_loaded() {
    use std::sync::atomic::Ordering;
    if GLASS_LIGHTING.load(Ordering::Acquire) != 0 {
        return;
    }
    let (lighting, motion, bloom) = load_initial_visual_prefs();
    let _ = GLASS_LIGHTING.compare_exchange(0, lighting.code(), Ordering::AcqRel, Ordering::Acquire);
    let _ = AMBIENT_MOTION.compare_exchange(0, motion.code(), Ordering::AcqRel, Ordering::Acquire);
    let _ = BORDER_BLOOM.compare_exchange(0, bloom.code(), Ordering::AcqRel, Ordering::Acquire);
}

fn persist_visual_prefs() -> Result<bool, String> {
    if cfg!(test) {
        return Ok(false);
    }
    let Some(path) = visual_prefs_file() else {
        return Ok(false);
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = format!(
        "lighting={}\nmotion={}\nbloom={}\n",
        glass_lighting().as_str(),
        ambient_motion().as_str(),
        border_bloom().as_str(),
    );
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn glass_lighting() -> GlassLighting {
    use std::sync::atomic::Ordering;
    ensure_prefs_loaded();
    GlassLighting::from_code(GLASS_LIGHTING.load(Ordering::Acquire)).unwrap_or_default()
}

pub fn set_glass_lighting(lighting: GlassLighting, persist: bool) -> Result<bool, String> {
    use std::sync::atomic::Ordering;
    ensure_prefs_loaded();
    GLASS_LIGHTING.store(lighting.code(), Ordering::Release);
    crate::ui::behavior_state::notify_visual_change();
    if persist { persist_visual_prefs() } else { Ok(false) }
}

pub fn ambient_motion() -> AmbientMotion {
    use std::sync::atomic::Ordering;
    ensure_prefs_loaded();
    AmbientMotion::from_code(AMBIENT_MOTION.load(Ordering::Acquire)).unwrap_or_default()
}

pub fn set_ambient_motion(motion: AmbientMotion, persist: bool) -> Result<bool, String> {
    use std::sync::atomic::Ordering;
    ensure_prefs_loaded();
    AMBIENT_MOTION.store(motion.code(), Ordering::Release);
    crate::ui::behavior_state::notify_visual_change();
    if persist { persist_visual_prefs() } else { Ok(false) }
}

pub fn border_bloom() -> BorderBloom {
    use std::sync::atomic::Ordering;
    ensure_prefs_loaded();
    BorderBloom::from_code(BORDER_BLOOM.load(Ordering::Acquire)).unwrap_or_default()
}

pub fn set_border_bloom(bloom: BorderBloom, persist: bool) -> Result<bool, String> {
    use std::sync::atomic::Ordering;
    ensure_prefs_loaded();
    BORDER_BLOOM.store(bloom.code(), Ordering::Release);
    crate::ui::behavior_state::notify_visual_change();
    if persist { persist_visual_prefs() } else { Ok(false) }
}

pub fn visual_theme() -> VisualTheme {
    use std::sync::atomic::Ordering;
    let cached = VISUAL_THEME.load(Ordering::Acquire);
    if let Some(theme) = VisualTheme::from_code(cached) {
        return theme;
    }
    let init = load_initial_visual_theme();
    let _ = VISUAL_THEME.compare_exchange(0, init.code(), Ordering::AcqRel, Ordering::Acquire);
    VisualTheme::from_code(VISUAL_THEME.load(Ordering::Acquire)).unwrap_or(init)
}

/// Set the live visual theme immediately, optionally persisting to `~/.angelX/visual-theme`.
/// Returns `Ok(saved)` where `saved` indicates whether the choice was written to disk.
pub fn set_visual_theme(theme: VisualTheme, persist: bool) -> Result<bool, String> {
    use std::sync::atomic::Ordering;
    VISUAL_THEME.store(theme.code(), Ordering::Release);
    crate::ui::behavior_state::notify_visual_change();
    if !persist || cfg!(test) {
        return Ok(false);
    }
    let Some(path) = visual_theme_file() else {
        return Ok(false);
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, format!("{}\n", theme.as_str())).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn modal_bg() -> ratatui::style::Color {
    match visual_theme() {
        VisualTheme::Frost => HUD_MODAL_BG,
        VisualTheme::DeepDark => ratatui::style::Color::Rgb(2, 3, 5),
        VisualTheme::Neon => ratatui::style::Color::Rgb(22, 18, 38),
        VisualTheme::Matrix => ratatui::style::Color::Rgb(5, 16, 10),
    }
}

pub fn pick_bg() -> ratatui::style::Color {
    match visual_theme() {
        VisualTheme::Frost => HUD_PICK_BG,
        VisualTheme::DeepDark => ratatui::style::Color::Rgb(10, 28, 42),
        VisualTheme::Neon => ratatui::style::Color::Rgb(24, 46, 82),
        VisualTheme::Matrix => ratatui::style::Color::Rgb(10, 48, 28),
    }
}

pub fn pill_idle_bg() -> ratatui::style::Color {
    match visual_theme() {
        VisualTheme::Frost => ratatui::style::Color::Rgb(14, 22, 33),
        VisualTheme::DeepDark => ratatui::style::Color::Rgb(10, 13, 18),
        VisualTheme::Neon => ratatui::style::Color::Rgb(26, 22, 46),
        VisualTheme::Matrix => ratatui::style::Color::Rgb(8, 24, 15),
    }
}

pub fn popover_hairline_fg() -> ratatui::style::Color {
    match visual_theme() {
        VisualTheme::Frost => ratatui::style::Color::Rgb(38, 56, 74),
        VisualTheme::DeepDark => ratatui::style::Color::Rgb(28, 38, 48),
        VisualTheme::Neon => ratatui::style::Color::Rgb(72, 54, 132),
        VisualTheme::Matrix => ratatui::style::Color::Rgb(24, 72, 44),
    }
}

pub fn popover_border_fg() -> ratatui::style::Color {
    match visual_theme() {
        VisualTheme::Frost => ratatui::style::Color::Rgb(62, 108, 136),
        VisualTheme::DeepDark => ratatui::style::Color::Rgb(46, 82, 104),
        VisualTheme::Neon => ratatui::style::Color::Rgb(82, 146, 224),
        VisualTheme::Matrix => ratatui::style::Color::Rgb(34, 156, 88),
    }
}

pub fn theme_accent_fg() -> ratatui::style::Color {
    visual_theme().palette().accent_hud
}

pub fn theme_dim_fg() -> ratatui::style::Color {
    visual_theme().palette().dim_hud
}
const PANEL_STYLE: Style = Style::new().fg(HUD_TEXT);
const DIM_PANEL_STYLE: Style = Style::new().fg(HUD_DIM);
const CHROME_STYLE: Style = Style::new().fg(HUD_TEXT);
const BORDER_STYLE: Style = Style::new().fg(HUD_DIM);
const TITLE_STYLE: Style = Style::new().fg(HUD_BLUE).add_modifier(Modifier::BOLD);

pub fn panel_style() -> Style {
    PANEL_STYLE
}

pub fn dim_panel_style() -> Style {
    DIM_PANEL_STYLE
}

pub fn chrome_style() -> Style {
    CHROME_STYLE
}

pub fn title_cap() -> &'static str {
    if crate::ui::glyphs::ascii_chrome_enabled() {
        "+"
    } else {
        "◇"
    }
}
const TITLE_CAP_STYLE: Style = Style::new().fg(HUD_BLUE);

pub fn node_title<'a>(title: impl Into<Line<'a>>) -> Line<'a> {
    let line: Line<'a> = title.into();
    let blank = line.spans.iter().all(|span| span.content.trim().is_empty());
    if blank {
        return line;
    }
    let mut spans = Vec::with_capacity(line.spans.len() + 2);
    spans.push(Span::styled(title_cap(), TITLE_CAP_STYLE));
    let mut inner = line.spans;
    if let Some(first) = inner.first_mut()
        && !first.content.starts_with(' ')
    {
        first.content = std::borrow::Cow::Owned(format!(" {}", first.content));
    }
    if let Some(last) = inner.last_mut()
        && !last.content.ends_with(' ')
    {
        last.content = std::borrow::Cow::Owned(format!("{} ", last.content));
    }
    spans.extend(inner);
    spans.push(Span::styled(title_cap(), TITLE_CAP_STYLE));
    Line::from(spans).alignment(line.alignment.unwrap_or(ratatui::layout::Alignment::Left))
}

pub fn hud_block<'a, T>(title: T) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .style(PANEL_STYLE)
        .border_style(BORDER_STYLE)
        .title_style(TITLE_STYLE)
        .title(node_title(title))
}

pub fn hud_modal_block<'a, T>(title: T) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .style(Style::new().fg(HUD_TEXT).bg(modal_bg()))
        .border_style(Style::new().fg(HUD_BLUE))
        .title_style(TITLE_STYLE)
        .title(node_title(title))
}

pub fn transparent_hud_block<'a, T>(title: T) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .style(PANEL_STYLE)
        .border_style(BORDER_STYLE)
        .title_style(TITLE_STYLE)
        .title(node_title(title))
}

const ARM_U: u8 = 1;
const ARM_D: u8 = 2;
const ARM_L: u8 = 4;
const ARM_R: u8 = 8;

fn junction_glyph(mask: u8) -> Option<&'static str> {
    const UD: u8 = ARM_U | ARM_D;
    const LR: u8 = ARM_L | ARM_R;
    Some(if crate::ui::glyphs::ascii_chrome_enabled() {
        match mask {
            m if m == UD | LR => "+",
            m if m == UD | ARM_L => "+",
            m if m == UD | ARM_R => "+",
            m if m == LR | ARM_U => "+",
            m if m == LR | ARM_D => "+",
            m if m == UD => "|",
            m if m == LR => "-",
            m if m == ARM_D | ARM_R => "+",
            m if m == ARM_D | ARM_L => "+",
            m if m == ARM_U | ARM_R => "+",
            m if m == ARM_U | ARM_L => "+",
            _ => return None,
        }
    } else {
        match mask {
            m if m == UD | LR => "┼",
            m if m == UD | ARM_L => "┤",
            m if m == UD | ARM_R => "├",
            m if m == LR | ARM_U => "┴",
            m if m == LR | ARM_D => "┬",
            m if m == UD => "│",
            m if m == LR => "─",
            m if m == ARM_D | ARM_R => "┌",
            m if m == ARM_D | ARM_L => "┐",
            m if m == ARM_U | ARM_R => "└",
            m if m == ARM_U | ARM_L => "┘",
            _ => return None,
        }
    })
}

fn is_box_char(symbol: &str) -> bool {
    matches!(
        symbol,
        "─" | "│"
            | "┌"
            | "┐"
            | "└"
            | "┘"
            | "╭"
            | "╮"
            | "╰"
            | "╯"
            | "├"
            | "┤"
            | "┬"
            | "┴"
            | "┼"
    )
}

thread_local! {
    static ARMS_SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn merge_panel_borders(buf: &mut Buffer, rects: &[Rect]) {
    let (mut bx0, mut by0, mut bx1, mut by1) = (u16::MAX, u16::MAX, 0u16, 0u16);
    for r in rects {
        if r.width < 2 || r.height < 2 {
            continue;
        }
        bx0 = bx0.min(r.x);
        by0 = by0.min(r.y);
        bx1 = bx1.max(r.x + r.width - 1);
        by1 = by1.max(r.y + r.height - 1);
    }
    if bx0 > bx1 || by0 > by1 {
        return;
    }
    let gw = (bx1 - bx0 + 1) as usize;
    ARMS_SCRATCH.with(|scratch| {
        let mut arms = scratch.borrow_mut();
        arms.clear();
        arms.resize(gw * ((by1 - by0 + 1) as usize), 0);
        let idx = |x: u16, y: u16| (y - by0) as usize * gw + (x - bx0) as usize;
        for r in rects {
            if r.width < 2 || r.height < 2 {
                continue;
            }
            let (x0, y0) = (r.x, r.y);
            let (x1, y1) = (r.x + r.width - 1, r.y + r.height - 1);
            for x in x0..=x1 {
                let h = match x {
                    x if x == x0 => ARM_R,
                    x if x == x1 => ARM_L,
                    _ => ARM_L | ARM_R,
                };
                let corner_v = if x == x0 || x == x1 { ARM_D } else { 0 };
                arms[idx(x, y0)] |= h | corner_v;
                let corner_v = if x == x0 || x == x1 { ARM_U } else { 0 };
                arms[idx(x, y1)] |= h | corner_v;
            }
            for y in y0 + 1..y1 {
                arms[idx(x0, y)] |= ARM_U | ARM_D;
                arms[idx(x1, y)] |= ARM_U | ARM_D;
            }
        }
        for (i, &mask) in arms.iter().enumerate() {
            if mask == 0 {
                continue;
            }
            let Some(glyph) = junction_glyph(mask) else {
                continue;
            };
            let x = bx0 + (i % gw) as u16;
            let y = by0 + (i / gw) as u16;
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            if is_box_char(cell.symbol()) && cell.symbol() != glyph {
                cell.set_symbol(glyph);
            }
        }
    });
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/hud__tests.rs"]
mod tests;
