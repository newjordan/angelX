//! Once per launch: take up Excalibur by beginning a draft. All video sampling,
//! Dotmax dithering and fine-dot encoding happen on a single bounded worker, which
//! prepares the settled and late-clip canvases once and re-uses them for every
//! ambient tick. Only the dots are ever painted: the transported fine-dot frame
//! carries a transparent background and the Braille fallback skips empty cells,
//! so the shell and the mini-viz keep the pane behind the animation.

use crate::ui::dots::canvas::{DotGeometry, TRANSPARENT};
use crate::ui::dots::hires::{OpticalTint, dither_gray_to_rgba};
use crate::ui::dots::protocol::DotProtocol;
use crate::ui::term::art::{ColoredBrailleCell, ColoredBrailleImage, braille_dot_bit};
use crate::ui::viz::lifecycle_viz::MotionMode;
use image::{GrayImage, imageops};
use ratatui::{
    Frame,
    buffer::CellDiffOption,
    layout::{Rect, Size},
    style::Color,
};
use std::hash::{BuildHasher, RandomState};
use std::num::NonZeroU16;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

const ATLAS: &[u8] = include_bytes!("../../assets/excalibur/rise.png");
const FRAME_W: u32 = 680;
const FRAME_H: u32 = 384;
const CROP_X: u32 = 140;
const CROP_W: u32 = FRAME_W - CROP_X * 2;
const CROP_H: u32 = 370;
const INTRO_MAX_COLUMNS: u16 = 96;
const FRAMES: u8 = 60;
const FPS: u128 = 12;
const HOLD: u8 = 49;
const WIZARD_WALK_TICKS: u8 = 24;
const WIZARD_SETTLE: u8 = HOLD + WIZARD_WALK_TICKS;
const WIZARD_IDLE_FRAMES: u8 = 8;
const RIPPLE: &[u8] = &[50, 51, 52, 53, 54, 55, 56, 57, 58, 59];
const SEAM: u8 = 4;
const FADE: Duration = Duration::from_millis(600);
const NO_DOTS: char = '\u{2800}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flow {
    frame: u8,
    next: u8,
    melt: u8,
}

impl Flow {
    fn at(tick: u128) -> Self {
        let frames = RIPPLE.len() as u128;
        let step = tick % (frames + u128::from(SEAM));
        if step < frames {
            let frame = RIPPLE[step as usize];
            Self {
                frame,
                next: frame,
                melt: 0,
            }
        } else {
            Self {
                frame: RIPPLE[RIPPLE.len() - 1],
                next: RIPPLE[0],
                melt: ((step - frames + 1) * 255 / (u128::from(SEAM) + 1)) as u8,
            }
        }
    }
}

pub(crate) fn intro_band(area: Rect) -> Rect {
    if area.width == 0 || area.height == 0 {
        return area;
    }
    let rows = usize::from(area.height);
    let fill = (rows * 4 * CROP_W as usize / CROP_H as usize / 2).max(1);
    let width = area
        .width
        .min(INTRO_MAX_COLUMNS)
        .min(u16::try_from(fill).unwrap_or(u16::MAX))
        .max(1);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y,
        width,
        height: area.height,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    Sword,
    Mountain { tick: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    scene: Scene,
    frame: u8,
    flow: Option<Flow>,
    water: u8,
    opacity: u8,
    theme: crate::ui::hud::VisualTheme,
    size: Size,
    geometry: Option<DotGeometry>,
}

struct Prepared {
    dots: ColoredBrailleImage,
    protocol: Option<DotProtocol>,
}

struct Worker {
    tx: SyncSender<(usize, Key, u32)>,
    rx: Receiver<(usize, Key, Result<Prepared, String>)>,
}

#[derive(Default)]
struct Surface {
    pending: bool,
    current: Option<(Key, Prepared)>,
    next_id: u32,
}

#[derive(Default)]
pub(crate) struct StartupIntro {
    started: Option<Instant>,
    fading: Option<Instant>,
    finished: bool,
    visible: bool,
    worker: Option<Worker>,
    surfaces: [Surface; 2],
}

impl StartupIntro {
    pub(crate) fn begin_frame(&mut self, occupied: bool, draft: bool, motion: MotionMode) {
        self.visible = false;
        if occupied {
            self.cancel();
        } else if draft {
            self.dismiss(Instant::now(), motion);
        }
    }

    pub(crate) fn dismissed(&self) -> bool {
        self.finished || self.fading.is_some()
    }

    pub(crate) fn dismiss(&mut self, now: Instant, motion: MotionMode) {
        if self.finished || self.fading.is_some() {
            return;
        }
        if self.started.is_none() || motion == MotionMode::Off {
            self.cancel();
        } else {
            self.fading = Some(now);
        }
    }

    fn cancel(&mut self) {
        self.finished = true;
        self.visible = false;
        self.worker = None;
        self.surfaces = Default::default();
    }

    fn elapsed_tick(&self, now: Instant) -> Option<u128> {
        let started = self.started?;
        Some(
            self.fading
                .unwrap_or(now)
                .saturating_duration_since(started)
                .as_millis()
                * FPS
                / 1000,
        )
    }

    fn landscape_tick(&self, now: Instant, motion: MotionMode) -> Option<u8> {
        Some(match motion {
            MotionMode::Full => {
                let tick = self.elapsed_tick(now)?;
                if tick < u128::from(WIZARD_SETTLE) {
                    tick as u8
                } else {
                    WIZARD_SETTLE
                        + (((tick - u128::from(WIZARD_SETTLE)) / 3)
                            % u128::from(WIZARD_IDLE_FRAMES)) as u8
                }
            }
            MotionMode::Reduced | MotionMode::Off => WIZARD_SETTLE,
        })
    }

    fn sample(&self, now: Instant, motion: MotionMode) -> Option<(u8, Option<Flow>, u8, u8)> {
        if self.finished {
            return None;
        }
        let tick = self.elapsed_tick(now)?;
        const WATER_FADE_TICKS: u128 = 16;
        let (frame, flow) = if motion == MotionMode::Full {
            if tick < u128::from(HOLD) {
                (tick as u8, None)
            } else {
                (HOLD, Some(Flow::at(tick - u128::from(HOLD))))
            }
        } else {
            (FRAMES - 1, None)
        };
        let water = if tick < u128::from(HOLD) {
            0
        } else if motion == MotionMode::Off {
            255
        } else {
            let t = (tick - u128::from(HOLD)).min(WATER_FADE_TICKS) * 255 / WATER_FADE_TICKS;
            ((t as f32 / 255.0).powi(2) * (3.0 - 2.0 * (t as f32 / 255.0)) * 255.0).round() as u8
        };
        let opacity = if let Some(fading) = self.fading {
            let duration = match motion {
                MotionMode::Full => FADE,
                MotionMode::Reduced => Duration::from_millis(200),
                MotionMode::Off => return None,
            };
            let t = now.saturating_duration_since(fading).as_secs_f32() / duration.as_secs_f32();
            if t >= 1.0 {
                return None;
            }
            ((1.0 - t * t * (3.0 - 2.0 * t)) * 255.0).round() as u8
        } else {
            255
        };
        Some((frame, flow, water, opacity))
    }

    pub(crate) fn animating(&self, _now: Instant, motion: MotionMode) -> bool {
        self.visible
            && !self.finished
            && (self.surfaces.iter().any(|surface| surface.pending)
                || self.fading.is_some()
                || (motion == MotionMode::Full && self.started.is_some()))
    }

    pub(crate) fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        geometry: Option<DotGeometry>,
        motion: MotionMode,
    ) {
        self.render_surface(0, frame, area, geometry, motion);
    }

    pub(crate) fn render_miniviz(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        geometry: Option<DotGeometry>,
        motion: MotionMode,
    ) -> bool {
        self.render_surface(1, frame, area, geometry, motion);
        !self.finished
    }

    fn render_surface(
        &mut self,
        surface: usize,
        frame: &mut Frame,
        area: Rect,
        geometry: Option<DotGeometry>,
        motion: MotionMode,
    ) {
        if self.finished || area.width == 0 || area.height == 0 {
            return;
        }
        let now = Instant::now();
        self.started.get_or_insert(now);
        let Some((index, flow, water, opacity)) = self.sample(now, motion) else {
            self.cancel();
            return;
        };
        if self.fading.is_some()
            && self
                .surfaces
                .iter()
                .all(|surface| surface.current.is_none())
        {
            self.cancel();
            return;
        }
        self.visible = true;
        let key = Key {
            scene: if surface == 0 {
                Scene::Sword
            } else {
                Scene::Mountain {
                    tick: self.landscape_tick(now, motion).unwrap_or(WIZARD_SETTLE),
                }
            },
            frame: if surface == 0 { index } else { 0 },
            flow: (surface == 0).then_some(flow).flatten(),
            water: if surface == 0 { water } else { 0 },
            opacity,
            theme: crate::ui::hud::visual_theme(),
            size: area.as_size(),
            geometry,
        };
        if self.worker.is_none() {
            let base =
                ((RandomState::new().hash_one(std::process::id()) as u32) & 0x00ff_fff8).max(8);
            self.surfaces[0].next_id = base;
            self.surfaces[1].next_id = base + 4;
            self.worker = spawn_worker();
            if self.worker.is_none() {
                self.cancel();
                return;
            }
        }
        loop {
            let (slot, ready_key, result) = match self.worker.as_ref().unwrap().rx.try_recv() {
                Ok(ready) => ready,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.cancel();
                    return;
                }
            };
            self.surfaces[slot].pending = false;
            match result {
                Ok(ready) => self.surfaces[slot].current = Some((ready_key, ready)),
                Err(_) => {
                    self.cancel();
                    return;
                }
            }
        }
        let surface = &mut self.surfaces[surface];
        if surface
            .current
            .as_ref()
            .is_some_and(|(k, _)| k.size != key.size || k.geometry != key.geometry)
        {
            surface.current = None;
        }
        if !surface.pending && surface.current.as_ref().is_none_or(|(k, _)| *k != key) {
            let worker = self.worker.as_ref().unwrap();
            let slot = usize::from(surface.next_id & 4 != 0);
            if worker.tx.try_send((slot, key, surface.next_id)).is_err() {
                self.cancel();
                return;
            }
            surface.next_id ^= 1;
            surface.pending = true;
        }
        if let Some((_, ready)) = &surface.current {
            if let Some(protocol) = &ready.protocol {
                protocol.render(area, frame.buffer_mut());
            } else {
                for (i, dot) in ready.dots.cells.iter().enumerate() {
                    if dot.glyph == NO_DOTS {
                        continue;
                    }
                    let x = i % ready.dots.width;
                    let y = i / ready.dots.width;
                    if let Some(cell) = frame
                        .buffer_mut()
                        .cell_mut((area.x + x as u16, area.y + y as u16))
                    {
                        cell.set_char(dot.glyph)
                            .set_fg(Color::Rgb(dot.fg[0], dot.fg[1], dot.fg[2]));
                    }
                }
            }
        }
    }

    pub(crate) fn flush_upload(&mut self, frame: &mut Frame) {
        for surface in &mut self.surfaces {
            let upload = surface
                .current
                .as_mut()
                .and_then(|(_, prepared)| prepared.protocol.as_mut())
                .and_then(DotProtocol::take_upload);
            let Some(upload) = upload else { continue };
            let area = frame.area();
            if let Some(cell) = frame.buffer_mut().cell_mut((area.x, area.y)) {
                cell.set_symbol(&format!("{upload}{}", cell.symbol()))
                    .set_diff_option(CellDiffOption::ForcedWidth(NonZeroU16::new(1).unwrap()));
            }
        }
    }
}

fn decode_atlas(bytes: &[u8]) -> Result<GrayImage, String> {
    let decoded = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    if !decoded.color().has_alpha() {
        return Ok(decoded.to_luma8());
    }
    let mask = match decoded {
        image::DynamicImage::ImageLumaA8(mask) => mask,
        other => other.to_luma_alpha8(),
    };
    let (width, height) = mask.dimensions();
    GrayImage::from_raw(
        width,
        height,
        mask.into_raw()
            .chunks_exact(2)
            .map(|pixel| pixel[1])
            .collect(),
    )
    .ok_or_else(|| "invalid Excalibur atlas dimensions".into())
}

fn spawn_worker() -> Option<Worker> {
    let (tx, jobs) = mpsc::sync_channel::<(usize, Key, u32)>(2);
    let (results, rx) = mpsc::sync_channel(2);
    std::thread::Builder::new()
        .name("excalibur-dots".into())
        .spawn(move || {
            let atlas = decode_atlas(ATLAS);
            let mut cache = Cache::default();
            while let Ok((slot, key, id)) = jobs.recv() {
                let prepared = atlas.as_ref().map_err(Clone::clone).and_then(|atlas| {
                    if crate::ui::glass::active()
                        && let Some(g) = key.geometry
                    {
                        if let Ok(rgba) = compose_glass_rgba(atlas, &mut cache, &key, g)
                            && let Ok(protocol) = DotProtocol::encode_rgba(rgba, key.size, id)
                        {
                            return Ok(Prepared {
                                dots: ColoredBrailleImage {
                                    width: 0,
                                    height: 0,
                                    cells: Vec::new(),
                                },
                                protocol: Some(protocol),
                            });
                        }
                    }
                    let (w, h) = key.geometry.map_or(
                        (usize::from(key.size.width), usize::from(key.size.height)),
                        |g| (g.grid_width, g.grid_height),
                    );
                    let dots = compose(atlas, &mut cache, &key, w, h)?;
                    let protocol = key.geometry.and_then(|g| {
                        DotProtocol::encode_on(g, &dots, key.size, id, Some(TRANSPARENT)).ok()
                    });
                    let dots = if key.geometry.is_some() && protocol.is_none() {
                        compose(
                            atlas,
                            &mut cache,
                            &key,
                            key.size.width.into(),
                            key.size.height.into(),
                        )?
                    } else {
                        dots
                    };
                    Ok(Prepared { dots, protocol })
                });
                if results.send((slot, key, prepared)).is_err() {
                    break;
                }
            }
        })
        .ok()?;
    Some(Worker { tx, rx })
}

#[derive(Default)]
struct Cache {
    slots: Vec<Slot>,
    glass_slots: Vec<GlassSlot>,
}

struct GlassSlot {
    width: u32,
    height: u32,
    settled: GrayImage,
    ripple: Vec<GrayImage>,
    scratch: GrayImage,
}

impl GlassSlot {
    fn new(atlas: &GrayImage, width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            settled: prepare_px(atlas, HOLD, width, height),
            ripple: RIPPLE
                .iter()
                .map(|&index| prepare_px(atlas, index, width, height))
                .collect(),
            scratch: GrayImage::new(width, height),
        }
    }
}

struct Slot {
    columns: usize,
    rows: usize,
    settled: GrayImage,
    ripple: Vec<GrayImage>,
    scratch: GrayImage,
}

impl Slot {
    fn new(atlas: &GrayImage, columns: usize, rows: usize) -> Self {
        Self {
            columns,
            rows,
            settled: prepare(atlas, HOLD, columns, rows),
            ripple: RIPPLE
                .iter()
                .map(|&index| prepare(atlas, index, columns, rows))
                .collect(),
            scratch: GrayImage::new(columns as u32 * 2, rows as u32 * 4),
        }
    }
}

impl Cache {
    fn slot(&mut self, atlas: &GrayImage, columns: usize, rows: usize) -> &mut Slot {
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.columns == columns && slot.rows == rows)
        {
            return &mut self.slots[index];
        }
        if self.slots.len() >= 2 {
            self.slots.remove(0);
        }
        self.slots.push(Slot::new(atlas, columns, rows));
        self.slots.last_mut().expect("just pushed")
    }

    fn glass_slot(&mut self, atlas: &GrayImage, width: u32, height: u32) -> &mut GlassSlot {
        if let Some(index) = self
            .glass_slots
            .iter()
            .position(|slot| slot.width == width && slot.height == height)
        {
            return &mut self.glass_slots[index];
        }
        if self.glass_slots.len() >= 2 {
            self.glass_slots.remove(0);
        }
        self.glass_slots.push(GlassSlot::new(atlas, width, height));
        self.glass_slots.last_mut().expect("just pushed")
    }
}

fn prepare(atlas: &GrayImage, index: u8, columns: usize, rows: usize) -> GrayImage {
    prepare_px(atlas, index, columns as u32 * 2, rows as u32 * 4)
}

fn prepare_px(atlas: &GrayImage, index: u8, width: u32, height: u32) -> GrayImage {
    let source = imageops::crop_imm(
        atlas,
        u32::from(index % 10) * FRAME_W + CROP_X,
        u32::from(index / 10) * FRAME_H,
        CROP_W,
        CROP_H,
    )
    .to_image();
    let scale = (width as f32 / CROP_W as f32).min(height as f32 / CROP_H as f32);
    let fitted = imageops::resize(
        &source,
        (CROP_W as f32 * scale).round().max(1.0) as u32,
        (CROP_H as f32 * scale).round().max(1.0) as u32,
        imageops::FilterType::Lanczos3,
    );
    let mut canvas = GrayImage::new(width, height);
    imageops::overlay(
        &mut canvas,
        &fitted,
        i64::from((width - fitted.width()) / 2),
        i64::from(height.saturating_sub(fitted.height())),
    );
    let curve: [u8; 256] = std::array::from_fn(|value| {
        let linear = ((value as f32 - 10.0) / 220.0).clamp(0.0, 1.0);
        (linear.powf(0.68) * 255.0).round() as u8
    });
    for value in canvas.as_mut() {
        *value = curve[usize::from(*value)];
    }
    canvas
}

/// High-resolution native-pixel `angel-glass` renderer for Excalibur & Mountain intro:
/// renders at full display pixel density (`g.width × g.height`) and quantizes across
/// 5 calibrated optical-glass tonal stops via canonical 8×8 Bayer ordered dithering.
fn compose_glass_rgba(
    atlas: &GrayImage,
    cache: &mut Cache,
    key: &Key,
    geometry: DotGeometry,
) -> Result<image::RgbaImage, String> {
    let (w, h) = (geometry.width, geometry.height);
    if w == 0 || h == 0 {
        return Err("invalid glass dot geometry".into());
    }
    if let Scene::Mountain { tick } = key.scene {
        if tick >= WIZARD_SETTLE + WIZARD_IDLE_FRAMES {
            return Err("invalid mountain intro tick".into());
        }
        return Ok(compose_mountain_glass_rgba(tick, w, h, key.opacity, key.theme));
    }
    if key.frame >= FRAMES
        || key
            .flow
            .is_some_and(|flow| !RIPPLE.contains(&flow.frame) || !RIPPLE.contains(&flow.next))
        || atlas.dimensions() != (FRAME_W * 10, FRAME_H * 6)
    {
        return Err("invalid Excalibur atlas or dot geometry".into());
    }
    let GlassSlot {
        settled,
        ripple,
        scratch,
        ..
    } = cache.glass_slot(atlas, w, h);
    match key.flow.filter(|_| key.frame == HOLD) {
        Some(flow) => {
            scratch.as_mut().copy_from_slice(settled.as_raw());
            flow_water(scratch, ripple, flow, key.water);
        }
        None => {
            *scratch = prepare_px(atlas, key.frame, w, h);
            if key.water > 0 {
                damp_water(scratch, key.water);
            }
        }
    }
    Ok(dither_gray_to_rgba(
        scratch,
        key.opacity,
        OpticalTint::for_theme(key.theme),
    ))
}

fn compose_mountain_glass_rgba(
    tick: u8,
    width: u32,
    height: u32,
    opacity: u8,
    theme: crate::ui::hud::VisualTheme,
) -> image::RgbaImage {
    let mut gray = GrayImage::new(width, height);
    if opacity == 0 || width < 4 || height < 4 {
        return image::RgbaImage::new(width, height);
    }
    let wf = (width - 1) as f32;
    let hf = (height - 1) as f32;

    // 1. Smooth anti-aliased ascending mountain contour ridge with subtle dithered depth veil.
    let lengths: Vec<f32> = ASCENT
        .windows(2)
        .map(|pair| ((pair[1].0 - pair[0].0) * wf).hypot((pair[1].1 - pair[0].1) * hf))
        .collect();
    let reveal = smoothstep(f32::from(tick.min(HOLD)) / f32::from(HOLD));
    let mut remaining = lengths.iter().sum::<f32>() * reveal;
    let mut segments: Vec<((f32, f32), (f32, f32))> = Vec::with_capacity(ASCENT.len());
    for (pair, length) in ASCENT.windows(2).zip(lengths) {
        if remaining <= 0.0 {
            break;
        }
        let portion = (remaining / length).min(1.0);
        let p0 = (pair[0].0 * wf, pair[0].1 * hf);
        let p1 = (
            (pair[0].0 + (pair[1].0 - pair[0].0) * portion) * wf,
            (pair[0].1 + (pair[1].1 - pair[0].1) * portion) * hf,
        );
        segments.push((p0, p1));
        remaining -= length;
    }

    let put_max = |img: &mut GrayImage, x: i32, y: i32, v: u8| {
        if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
            let p = img.get_pixel_mut(x as u32, y as u32);
            if v > p[0] {
                p[0] = v;
            }
        }
    };

    let draw_aa_seg = |img: &mut GrayImage, a: (f32, f32), b: (f32, f32), width_px: f32, peak: f32| {
        let pad = (width_px * 2.5).ceil() as i32;
        let x0 = (a.0.min(b.0).floor() as i32 - pad).max(0);
        let x1 = (a.0.max(b.0).ceil() as i32 + pad).min(width as i32 - 1);
        let y0 = (a.1.min(b.1).floor() as i32 - pad).max(0);
        let y1 = (a.1.max(b.1).ceil() as i32 + pad).min(height as i32 - 1);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len2 = (dx * dx + dy * dy).max(1e-5);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let t = (((x as f32 - a.0) * dx + (y as f32 - a.1) * dy) / len2).clamp(0.0, 1.0);
                let cx = a.0 + dx * t;
                let cy = a.1 + dy * t;
                let d = (x as f32 - cx).hypot(y as f32 - cy);
                let cov = (-(d * d) / (width_px * width_px)).exp() * peak;
                if cov > 0.02 {
                    put_max(img, x, y, (cov * 255.0).round().clamp(0.0, 255.0) as u8);
                }
            }
        }
    };

    let ridge_thick = (height as f32 * 0.006).clamp(1.15, 2.2);
    let ridge_x0 = ASCENT[0].0 * wf;
    let ridge_x1 = ASCENT[ASCENT.len() - 1].0 * wf;
    let ridge_span = (ridge_x1 - ridge_x0).max(1.0);
    for &(a, b) in &segments {
        draw_aa_seg(&mut gray, a, b, ridge_thick, 0.96);
        // Subtle descending misty cliff shadow veil directly beneath the ridge crest,
        // softly feathered at the left/right edges so there are zero hard vertical cuts.
        let vx0 = (a.0.min(b.0).floor() as i32).max(0);
        let vx1 = (a.0.max(b.0).ceil() as i32).min(width as i32 - 1);
        let span_x = (b.0 - a.0).abs().max(1.0);
        let veil_h = (height as f32 * 0.14).max(10.0);
        for x in vx0..=vx1 {
            let t = ((x as f32 - a.0) / (b.0 - a.0).clamp(1.0, span_x)).clamp(0.0, 1.0);
            let rx_u = ((x as f32 - ridge_x0) / ridge_span).clamp(0.0, 1.0);
            let edge_env = smoothstep(rx_u / 0.08) * smoothstep((1.0 - rx_u) / 0.08);
            let ry = a.1 + (b.1 - a.1) * t;
            let y_start = ry.ceil() as i32;
            let y_end = ((ry + veil_h).floor() as i32).min(height as i32 - 1);
            for y in y_start..=y_end {
                let f = ((y as f32 - ry) / veil_h).clamp(0.0, 1.0);
                let luma = (1.0 - f).powf(2.1) * 0.34 * edge_env;
                if luma > 0.02 {
                    put_max(&mut gray, x, y, (luma * 255.0).round() as u8);
                }
            }
        }
    }

    // 2. Native-resolution shaded silhouette of the summit wizard (8×8 Bayer via dither_gray_to_rgba).
    if let Some(wx) = wizard_x_at(tick) {
        let centre_x = wx * wf;
        let ground_y = ASCENT[8].1 * hf - 1.0;
        let wiz_h = (height as f32 * 0.23).min(width as f32 * 0.28).max(24.0) * 0.5;
        let scale = wiz_h / 100.0;
        let walk_pose = if tick >= WIZARD_SETTLE {
            tick - WIZARD_SETTLE
        } else {
            (tick - HOLD) / 3
        };
        let settled = tick >= WIZARD_SETTLE;
        let wind = [0.0, 0.7, 1.0, 0.7, 0.0, -0.7, -1.0, -0.7][walk_pose as usize % 8];
        const OUTLINE: &[(f32, f32)] = &[
            (-19.0, -96.0), (-7.0, -100.0), (1.0, -96.0), (7.0, -84.0),
            (10.0, -77.0), (21.0, -72.0), (8.0, -70.0), (9.0, -63.0),
            (15.0, -56.0), (17.0, -42.0), (22.0, -24.0), (29.0, -8.0),
            (36.0, -3.0), (21.0, -5.0), (13.0, -2.0), (3.0, -4.0),
            (-9.0, -2.0), (-16.0, -5.0), (-11.0, -22.0), (-7.0, -39.0),
            (-15.0, -44.0), (-22.0, -42.0), (-28.0, -47.0), (-28.0, -52.0),
            (-22.0, -50.0), (-14.0, -55.0), (-10.0, -60.0), (-15.0, -54.0),
            (-18.0, -48.0), (-18.0, -62.0), (-21.0, -64.0), (-16.0, -68.0),
            (-16.0, -71.0), (-29.0, -72.0), (-24.0, -76.0), (-12.0, -79.0),
            (-9.0, -88.0), (-9.0, -94.0),
        ];
        const BEARD_GAP: &[(f32, f32)] = &[(-9.0, -66.0), (-5.0, -62.0), (-7.0, -53.0), (-15.0, -44.0)];
        const BRIM_SHADOW: &[(f32, f32)] = &[(-14.0, -71.0), (6.0, -71.0), (1.0, -67.0), (-10.0, -68.0)];
        const CLOAK_SHADOW: &[(f32, f32)] = &[
            (11.0, -53.0), (13.0, -33.0), (24.0, -10.0), (15.0, -15.0), (8.0, -32.0),
        ];
        const CLOAK_FOLD: &[(f32, f32)] = &[(4.0, -44.0), (3.0, -24.0), (10.0, -7.0), (6.0, -25.0)];
        let inside = |x: f32, y: f32, polygon: &[(f32, f32)]| {
            let mut hit = false;
            let mut prev = polygon[polygon.len() - 1];
            for &next in polygon {
                if (next.1 > y) != (prev.1 > y)
                    && x < (prev.0 - next.0) * (y - next.1) / (prev.1 - next.1) + next.0
                {
                    hit = !hit;
                }
                prev = next;
            }
            hit
        };
        let left = (centre_x - 32.0 * scale).floor().max(0.0) as i32;
        let right = (centre_x + 39.0 * scale).ceil().min(wf) as i32;
        let top = (ground_y - 102.0 * scale).floor().max(0.0) as i32;
        let bottom = ground_y.ceil().min(hf) as i32;
        for y in top..=bottom {
            for x in left..=right {
                let local_y = (y as f32 - ground_y) / scale;
                let cloth = ((local_y + 48.0) / 48.0).clamp(0.0, 1.0);
                let hat = ((-local_y - 80.0) / 20.0).clamp(0.0, 1.0);
                let local_x = (x as f32 - centre_x) / scale - wind * (cloth * 5.0 + hat * 4.0);
                if inside(local_x, local_y, OUTLINE)
                    && !inside(local_x, local_y, BEARD_GAP)
                    && !inside(local_x, local_y, CLOAK_FOLD)
                    && !inside(local_x, local_y, BRIM_SHADOW)
                    && !inside(local_x, local_y, CLOAK_SHADOW)
                {
                    let lit_edge = !inside(local_x - 1.5 / scale.max(0.25), local_y, OUTLINE);
                    let shade = if lit_edge || local_y < -92.0 {
                        0.96
                    } else if !(-79.0..=-58.0).contains(&local_y) {
                        (0.84 - ((local_x + 18.0) / 56.0).clamp(0.0, 1.0) * 0.36).clamp(0.42, 0.88)
                    } else {
                        0.92
                    };
                    put_max(&mut gray, x, y, (shade * 255.0).round() as u8);
                }
            }
        }
        let wpt = |lx: f32, ly: f32| (centre_x + lx * scale, ground_y + ly * scale);
        let staff = [
            (-30.0, 0.0), (-29.0, -36.0), (-31.0, -65.0), (-35.0, -74.0),
            (-33.0, -80.0), (-27.0, -82.0), (-23.0, -78.0), (-25.0, -74.0),
        ];
        for seg in staff.windows(2) {
            draw_aa_seg(&mut gray, wpt(seg[0].0, seg[0].1), wpt(seg[1].0, seg[1].1), (scale * 1.4).max(1.1), 0.94);
        }
        let stride = if settled {
            0.0
        } else {
            [-3.0, 0.0, 3.0, 0.0][walk_pose as usize % 4]
        };
        for (ankle, toe) in [(-7.0, -13.0 - stride), (10.0, 15.0 + stride)] {
            draw_aa_seg(&mut gray, wpt(ankle, -5.0), wpt(toe, 0.0), (scale * 1.5).max(1.1), 0.88);
        }
    }

    dither_gray_to_rgba(&gray, opacity, OpticalTint::for_theme(theme))
}

fn intro_ink_for_theme(theme: crate::ui::hud::VisualTheme) -> [u8; 3] {
    match theme {
        crate::ui::hud::VisualTheme::Frost => INTRO_INK,
        crate::ui::hud::VisualTheme::DeepDark => [232, 246, 255],
        crate::ui::hud::VisualTheme::Neon => [138, 214, 255],
        crate::ui::hud::VisualTheme::Matrix => [110, 245, 168],
    }
}

fn compose(
    atlas: &GrayImage,
    cache: &mut Cache,
    key: &Key,
    columns: usize,
    rows: usize,
) -> Result<ColoredBrailleImage, String> {
    if columns == 0 || rows == 0 || columns > 1024 || rows > 512 {
        return Err("invalid Excalibur atlas or dot geometry".into());
    }
    let ink = intro_ink_for_theme(key.theme);
    if let Scene::Mountain { tick } = key.scene {
        if tick >= WIZARD_SETTLE + WIZARD_IDLE_FRAMES {
            return Err("invalid mountain intro tick".into());
        }
        return compose_mountain_tinted(tick, columns, rows, key.opacity, ink);
    }
    if key.frame >= FRAMES
        || key
            .flow
            .is_some_and(|flow| !RIPPLE.contains(&flow.frame) || !RIPPLE.contains(&flow.next))
        || atlas.dimensions() != (FRAME_W * 10, FRAME_H * 6)
    {
        return Err("invalid Excalibur atlas or dot geometry".into());
    }
    let Slot {
        settled,
        ripple,
        scratch,
        ..
    } = cache.slot(atlas, columns, rows);
    match key.flow.filter(|_| key.frame == HOLD) {
        Some(flow) => {
            scratch.as_mut().copy_from_slice(settled.as_raw());
            flow_water(scratch, ripple, flow, key.water);
        }
        None => {
            *scratch = prepare(atlas, key.frame, columns, rows);
            if key.water > 0 {
                damp_water(scratch, key.water);
            }
        }
    }
    render_cells(scratch, columns, rows, key.opacity, ink)
}

fn water_band(height: u32) -> (u32, u32) {
    (height * 2 / 3, (height / 12).max(1))
}

fn band_weight(y: u32, band_top: u32, feather: u32) -> u32 {
    let t = ((y - band_top) as f32 / feather as f32).min(1.0);
    (t * t * (3.0 - 2.0 * t) * 255.0).round() as u32
}

fn openness(level: u32) -> u32 {
    const WATER: u32 = 64;
    const STEEL: u32 = 128;
    if level >= STEEL {
        0
    } else if level <= WATER {
        255
    } else {
        (STEEL - level) * 255 / (STEEL - WATER)
    }
}

fn flow_water(canvas: &mut GrayImage, ripple: &[GrayImage], flow: Flow, water: u8) {
    let (band_top, feather) = water_band(canvas.height());
    let first = &ripple[(flow.frame - RIPPLE[0]) as usize];
    let second = &ripple[(flow.next - RIPPLE[0]) as usize];
    let melt = u32::from(flow.melt);
    let w_f = canvas.width().max(1) as f32;
    let h_f = canvas.height().max(1) as f32;
    let cx = w_f * 0.5;
    let cy = band_top as f32 + (h_f - band_top as f32) * 0.14;
    let period = RIPPLE.len() as f32 + f32::from(SEAM);
    let step_f = if flow.melt == 0 {
        f32::from(flow.frame - RIPPLE[0])
    } else {
        (RIPPLE.len() - 1) as f32 + (f32::from(flow.melt) / 255.0) * f32::from(SEAM + 1)
    };
    let theta = (step_f / period) * std::f32::consts::TAU;
    let water_scale = f32::from(water) / 255.0;

    for y in band_top..canvas.height() {
        let weight = band_weight(y, band_top, feather);
        let dy = (y as f32 - cy) * 3.15;
        let depth_t = ((y - band_top) as f32 / (canvas.height() - band_top).max(1) as f32).clamp(0.0, 1.0);
        for x in 0..canvas.width() {
            let pixel = canvas.get_pixel_mut(x, y);
            let base = u32::from(pixel[0]);
            let open = openness(base);
            if open == 0 {
                continue;
            }
            let blend = u32::from(water) * weight * open / (255 * 255);
            if blend == 0 {
                continue;
            }
            let a = u32::from(first.get_pixel(x, y)[0]);
            let b = u32::from(second.get_pixel(x, y)[0]);
            let mut shimmer = (a * (255 - melt) + b * melt) / 255;

            // Continuous multi-ring concentric elliptical pond ripples radiating gently from Excalibur's hilt
            // (100% periodic across `0..TAU` for serene, zero-jump long-form ambiance).
            let dx = x as f32 - cx;
            let rad = (dx * dx + dy * dy).sqrt();
            let norm_r = rad / (w_f * 0.42).max(1.0);
            if norm_r < 1.35 {
                let env = (1.0 - (norm_r / 1.35)).powi(2) * (0.35 + 0.65 * depth_t);
                let ring1 = (norm_r * 16.5 - theta).sin();
                let ring2 = (norm_r * 29.0 - theta * 2.0 + 1.1).sin() * 0.42;
                let caustic = ((dx * 0.085 + theta).cos() * (dy * 0.065 - theta).sin()) * 0.28;
                let ripple_mod = (ring1 + ring2 + caustic) * env * 22.0 * water_scale;
                shimmer = (shimmer as f32 + ripple_mod).clamp(0.0, 255.0) as u32;
            }

            pixel[0] = ((base * (255 - blend) + shimmer * blend) / 255).min(255) as u8;
        }
    }
}

fn damp_water(canvas: &mut GrayImage, water: u8) {
    let (band_top, feather) = water_band(canvas.height());
    for y in band_top..canvas.height() {
        let weight = band_weight(y, band_top, feather);
        for x in 0..canvas.width() {
            let pixel = canvas.get_pixel_mut(x, y);
            let base = u32::from(pixel[0]);
            let damp =
                u32::from(water) * weight * openness(base) * (255 - base) / (255 * 255 * 255);
            pixel[0] = (base - base * damp / 255).min(255) as u8;
        }
    }
}

fn render_cells(
    canvas: &GrayImage,
    columns: usize,
    rows: usize,
    opacity: u8,
    ink: [u8; 3],
) -> Result<ColoredBrailleImage, String> {
    let binary = dotmax::image::dither::bayer(canvas).map_err(|e| e.to_string())?;
    let mut cells = vec![
        ColoredBrailleCell {
            glyph: NO_DOTS,
            fg: [0; 3]
        };
        columns * rows
    ];
    let floor = u32::from(255u8.saturating_sub(opacity));
    for y in 0..canvas.height() as usize {
        for x in 0..canvas.width() as usize {
            let level = canvas.get_pixel(x as u32, y as u32)[0];
            if u32::from(level) > floor && binary.get_pixel(x as u32, y as u32) == Some(true) {
                let cell = &mut cells[(y / 4) * columns + x / 2];
                cell.glyph =
                    char::from_u32(cell.glyph as u32 | u32::from(braille_dot_bit(x % 2, y % 4)))
                        .unwrap();
                cell.fg = ink;
            }
        }
    }
    Ok(ColoredBrailleImage {
        width: columns,
        height: rows,
        cells,
    })
}

pub(crate) const INTRO_INK: [u8; 3] = [255; 3];
const WIZARD_INK: [u8; 3] = INTRO_INK;
const ASCENT: [(f32, f32); 9] = [
    (0.06, 0.89),
    (0.19, 0.86),
    (0.30, 0.76),
    (0.40, 0.74),
    (0.51, 0.63),
    (0.60, 0.60),
    (0.70, 0.48),
    (0.79, 0.43),
    (0.95, 0.43),
];

pub(crate) fn smoothstep(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn plot_point(point: (f32, f32), dot_w: usize, dot_h: usize) -> (i32, i32) {
    (
        (point.0 * dot_w.saturating_sub(1) as f32).round() as i32,
        (point.1 * dot_h.saturating_sub(1) as f32).round() as i32,
    )
}

pub(crate) fn paint_dot(
    image: &mut ColoredBrailleImage,
    x: i32,
    y: i32,
    color: [u8; 3],
    opacity: u8,
) {
    let dot_w = image.width.saturating_mul(2) as i32;
    let dot_h = image.height.saturating_mul(4) as i32;
    if opacity == 0 || x < 0 || y < 0 || x >= dot_w || y >= dot_h {
        return;
    }
    if opacity < 255 {
        let gate = (x as u32)
            .wrapping_mul(37)
            .wrapping_add((y as u32).wrapping_mul(73))
            .wrapping_add((x as u32 ^ y as u32).wrapping_mul(17)) as u8;
        if gate >= opacity {
            return;
        }
    }
    let cell_x = x as usize / 2;
    let cell_y = y as usize / 4;
    let cell = &mut image.cells[cell_y * image.width + cell_x];
    cell.glyph = char::from_u32(
        cell.glyph as u32 | u32::from(braille_dot_bit(x as usize % 2, y as usize % 4)),
    )
    .unwrap();
    let old_energy = cell.fg.iter().map(|&v| u16::from(v)).sum::<u16>();
    let new_energy = color.iter().map(|&v| u16::from(v)).sum::<u16>();
    if new_energy >= old_energy {
        cell.fg = color;
    }
}

fn clip_dot_line(
    image: &ColoredBrailleImage,
    from: (i32, i32),
    to: (i32, i32),
) -> Option<((i32, i32), (i32, i32))> {
    let max_x = image.width.checked_mul(2)?.checked_sub(1)? as f32;
    let max_y = image.height.checked_mul(4)?.checked_sub(1)? as f32;
    let x0 = from.0 as f32;
    let y0 = from.1 as f32;
    let dx = (to.0 - from.0) as f32;
    let dy = (to.1 - from.1) as f32;
    let mut enter = 0.0f32;
    let mut leave = 1.0f32;

    for (p, q) in [(-dx, x0), (dx, max_x - x0), (-dy, y0), (dy, max_y - y0)] {
        if p.abs() < f32::EPSILON {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let crossing = q / p;
        if p < 0.0 {
            enter = enter.max(crossing);
        } else {
            leave = leave.min(crossing);
        }
        if enter > leave {
            return None;
        }
    }

    let point = |t: f32| {
        (
            (x0 + t * dx).round().clamp(0.0, max_x) as i32,
            (y0 + t * dy).round().clamp(0.0, max_y) as i32,
        )
    };
    Some((point(enter), point(leave)))
}

pub(crate) fn draw_dot_line(
    image: &mut ColoredBrailleImage,
    from: (i32, i32),
    to: (i32, i32),
    color: [u8; 3],
    opacity: u8,
) {
    let Some((from, to)) = clip_dot_line(image, from, to) else {
        return;
    };
    let (mut x, mut y) = from;
    let (to_x, to_y) = to;
    let dx = (to_x - x).abs();
    let sx = if x < to_x { 1 } else { -1 };
    let dy = -(to_y - y).abs();
    let sy = if y < to_y { 1 } else { -1 };
    let mut error = dx + dy;
    loop {
        paint_dot(image, x, y, color, opacity);
        if x == to_x && y == to_y {
            break;
        }
        let twice = error * 2;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
    }
}

pub(crate) fn draw_wizard(
    image: &mut ColoredBrailleImage,
    centre_x: i32,
    ground_y: i32,
    walk_pose: u8,
    settled: bool,
    opacity: u8,
) {
    let height = (image.height as f32 * 4.0 * 0.23)
        .min(image.width as f32 * 2.0 * 0.28)
        .max(12.0)
        * 0.5;
    draw_wizard_sized(
        image, centre_x, ground_y, height, walk_pose, settled, opacity,
    );
}

pub(crate) fn draw_wizard_sized(
    image: &mut ColoredBrailleImage,
    centre_x: i32,
    ground_y: i32,
    height: f32,
    walk_pose: u8,
    settled: bool,
    opacity: u8,
) {
    let scale = height / 100.0;
    let point = |x: f32, y: f32| {
        (
            centre_x + (x * scale).round() as i32,
            ground_y + (y * scale).round() as i32,
        )
    };
    const OUTLINE: &[(f32, f32)] = &[
        (-19.0, -96.0),
        (-7.0, -100.0),
        (1.0, -96.0),
        (7.0, -84.0),
        (10.0, -77.0),
        (21.0, -72.0),
        (8.0, -70.0),
        (9.0, -63.0),
        (15.0, -56.0),
        (17.0, -42.0),
        (22.0, -24.0),
        (29.0, -8.0),
        (36.0, -3.0),
        (21.0, -5.0),
        (13.0, -2.0),
        (3.0, -4.0),
        (-9.0, -2.0),
        (-16.0, -5.0),
        (-11.0, -22.0),
        (-7.0, -39.0),
        (-15.0, -44.0),
        (-22.0, -42.0),
        (-28.0, -47.0),
        (-28.0, -52.0),
        (-22.0, -50.0),
        (-14.0, -55.0),
        (-10.0, -60.0),
        (-15.0, -54.0),
        (-18.0, -48.0),
        (-18.0, -62.0),
        (-21.0, -64.0),
        (-16.0, -68.0),
        (-16.0, -71.0),
        (-29.0, -72.0),
        (-24.0, -76.0),
        (-12.0, -79.0),
        (-9.0, -88.0),
        (-9.0, -94.0),
    ];
    let wind = [0.0, 0.7, 1.0, 0.7, 0.0, -0.7, -1.0, -0.7][walk_pose as usize % 8];
    const BEARD_GAP: &[(f32, f32)] = &[(-9.0, -66.0), (-5.0, -62.0), (-7.0, -53.0), (-15.0, -44.0)];
    const BRIM_SHADOW: &[(f32, f32)] =
        &[(-14.0, -71.0), (6.0, -71.0), (1.0, -67.0), (-10.0, -68.0)];
    const CLOAK_SHADOW: &[(f32, f32)] = &[
        (11.0, -53.0),
        (13.0, -33.0),
        (24.0, -10.0),
        (15.0, -15.0),
        (8.0, -32.0),
    ];
    const CLOAK_FOLD: &[(f32, f32)] = &[(4.0, -44.0), (3.0, -24.0), (10.0, -7.0), (6.0, -25.0)];
    let inside = |x: f32, y: f32, polygon: &[(f32, f32)]| {
        let mut hit = false;
        let mut previous = polygon[polygon.len() - 1];
        for &next in polygon {
            if (next.1 > y) != (previous.1 > y)
                && x < (previous.0 - next.0) * (y - next.1) / (previous.1 - next.1) + next.0
            {
                hit = !hit;
            }
            previous = next;
        }
        hit
    };
    let (left, top) = point(-30.0, -101.0);
    let (right, bottom) = point(37.0, 0.0);
    for y in top.max(0)..=bottom.min(image.height as i32 * 4 - 1) {
        for x in left.max(0)..=right.min(image.width as i32 * 2 - 1) {
            let local_y = (y - ground_y) as f32 / scale;
            let cloth = ((local_y + 48.0) / 48.0).clamp(0.0, 1.0);
            let hat = ((-local_y - 80.0) / 20.0).clamp(0.0, 1.0);
            let local_x = (x - centre_x) as f32 / scale - wind * (cloth * 5.0 + hat * 4.0);
            if inside(local_x, local_y, OUTLINE)
                && !inside(local_x, local_y, BEARD_GAP)
                && !inside(local_x, local_y, CLOAK_FOLD)
                && !inside(local_x, local_y, BRIM_SHADOW)
                && !inside(local_x, local_y, CLOAK_SHADOW)
            {
                const BAYER: [[u8; 2]; 2] = [[0, 2], [3, 1]];
                let cloth_or_hat = !(-79.0..=-58.0).contains(&local_y);
                let shade = if local_x > 5.0 { 2 } else { 3 };
                let stipple = BAYER[(y - ground_y).rem_euclid(2) as usize]
                    [(x - centre_x).rem_euclid(2) as usize];
                let lit_edge = !inside(local_x - 1.0 / scale, local_y, OUTLINE);
                if !cloth_or_hat || lit_edge || local_y < -92.0 || stipple < shade {
                    paint_dot(image, x, y, WIZARD_INK, opacity);
                }
            }
        }
    }
    let staff = [
        (-30.0, 0.0),
        (-29.0, -36.0),
        (-31.0, -65.0),
        (-35.0, -74.0),
        (-33.0, -80.0),
        (-27.0, -82.0),
        (-23.0, -78.0),
        (-25.0, -74.0),
    ];
    for segment in staff.windows(2) {
        draw_dot_line(
            image,
            point(segment[0].0, segment[0].1),
            point(segment[1].0, segment[1].1),
            WIZARD_INK,
            opacity,
        );
    }
    let stride = if settled {
        0.0
    } else {
        [-3.0, 0.0, 3.0, 0.0][walk_pose as usize % 4]
    };
    for (ankle, toe) in [(-7.0, -13.0 - stride), (10.0, 15.0 + stride)] {
        draw_dot_line(
            image,
            point(ankle, -5.0),
            point(toe, 0.0),
            WIZARD_INK,
            opacity,
        );
    }
}

fn wizard_x_at(tick: u8) -> Option<f32> {
    if tick < HOLD {
        return None;
    }
    let walk = smoothstep(f32::from(tick - HOLD) / f32::from(WIZARD_WALK_TICKS));
    Some(1.24 + (0.84 - 1.24) * walk)
}

#[cfg(test)]
fn compose_mountain(
    tick: u8,
    columns: usize,
    rows: usize,
    opacity: u8,
) -> Result<ColoredBrailleImage, String> {
    compose_mountain_tinted(tick, columns, rows, opacity, INTRO_INK)
}

fn compose_mountain_tinted(
    tick: u8,
    columns: usize,
    rows: usize,
    opacity: u8,
    ink: [u8; 3],
) -> Result<ColoredBrailleImage, String> {
    if columns == 0
        || rows == 0
        || columns > 1024
        || rows > 512
        || tick >= WIZARD_SETTLE + WIZARD_IDLE_FRAMES
    {
        return Err("invalid mountain canvas".into());
    }
    let mut image = ColoredBrailleImage {
        width: columns,
        height: rows,
        cells: vec![ColoredBrailleCell::default(); columns * rows],
    };
    let dot_w = columns * 2;
    let dot_h = rows * 4;
    let lengths: Vec<f32> = ASCENT
        .windows(2)
        .map(|pair| {
            let dx = (pair[1].0 - pair[0].0) * dot_w as f32;
            let dy = (pair[1].1 - pair[0].1) * dot_h as f32;
            dx.hypot(dy)
        })
        .collect();
    let reveal = smoothstep(f32::from(tick.min(HOLD)) / f32::from(HOLD));
    let mut remaining = lengths.iter().sum::<f32>() * reveal;
    for (pair, length) in ASCENT.windows(2).zip(lengths) {
        if remaining <= 0.0 {
            break;
        }
        let portion = (remaining / length).min(1.0);
        let end = (
            pair[0].0 + (pair[1].0 - pair[0].0) * portion,
            pair[0].1 + (pair[1].1 - pair[0].1) * portion,
        );
        draw_dot_line(
            &mut image,
            plot_point(pair[0], dot_w, dot_h),
            plot_point(end, dot_w, dot_h),
            ink,
            opacity,
        );
        remaining -= length;
    }

    if let Some(x) = wizard_x_at(tick) {
        let (wizard_x, ground_y) = plot_point((x, ASCENT[8].1), dot_w, dot_h);
        draw_wizard(
            &mut image,
            wizard_x,
            ground_y - 1,
            if tick >= WIZARD_SETTLE {
                tick - WIZARD_SETTLE
            } else {
                (tick - HOLD) / 3
            },
            tick >= WIZARD_SETTLE,
            opacity,
        );
        if ink != WIZARD_INK {
            for cell in &mut image.cells {
                if cell.fg == WIZARD_INK {
                    cell.fg = ink;
                }
            }
        }
    }
    Ok(image)
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/startup_intro__tests.rs"]
mod tests;
