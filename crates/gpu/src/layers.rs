//! The layer compiler: layers in z order become instances, each lifted layer
//! with its shadow, each lit layer with its light, and on a tilted stage
//! each stamped with how it stands on the floor.

use angel_stage::{Layer, LayerKind, Placement, Stand, StrokeShape, Tilt, motes, stroke_pad};
use bytemuck::Zeroable;

use crate::Core;
use crate::frame::{
    CHRONO_ARC, DOTMAX_RAIL, Draw, FANTASIA_LINE, FROST_SLAB, GLASS_BAR, GLASS_TRACE, Instance,
    LINE, LOOP_BLOOM, MASK, NOTCHED_FRAME, PRIMITIVE, RING, SACRED_LATTICE, extend_part, push_part,
};

const CAMERA_PX: f32 = 600.0;
const RISE: f32 = 0.5;
const SHADOW_FADE_PX: f32 = 900.0;
const SHADOW_LAYER_ALPHA: f32 = 0.55;

const BREATH_SECONDS: f32 = 3.2;

impl Core {
    pub fn layer_parts<'a>(
        &mut self,
        layers: impl Iterator<Item = &'a Layer>,
        origin: (f32, f32),
        cw: f32,
        ch: f32,
        tilt: Option<Tilt>,
        now: f64,
    ) -> Vec<(Draw, Vec<Instance>)> {
        const MAX_INSTANCES: usize = 1_000_000;
        let mut emitted = 0usize;
        let mut parts = Vec::new();
        for layer in layers {
            if emitted >= MAX_INSTANCES {
                break;
            }
            let Some(layer) = layer.sanitized_cow() else {
                continue;
            };
            let layer = &layer;
            let [x, y, w, h] = match layer.placement {
                Placement::Pixels(rect) => rect,
                Placement::Cells([x, y, w, h]) => {
                    [origin.0 + x * cw, origin.1 + y * ch, w * cw, h * ch]
                }
            };
            let foot = match layer.stand {
                Stand::Upright(foot) => foot,
                _ => [x + w / 2.0, y + h],
            };
            let since = tilt.map(|_| part_mark(&parts));
            let lift = (layer.height + self.breath(layer.breathe, now)).max(0.0);
            if lift > 0.0
                && let Some(shadow) = self.shadow()
            {
                let fade = (1.0 - lift / SHADOW_FADE_PX).clamp(0.0, 1.0);
                let size = 1.0 - 0.4 * (1.0 - fade);
                let (sw, sh) = (w * size, (h * 0.35).max(4.0) * size);
                let a = SHADOW_LAYER_ALPHA * fade * layer.opacity;
                push_part(
                    &mut parts,
                    Draw::Atlas,
                    Instance {
                        rect: [x + (w - sw) / 2.0, y + h - sh * 0.6, sw, sh],
                        uv: shadow.uv,
                        color: [0.0, 0.0, 0.0, a],
                        kind: MASK,
                        pivot: [0.0; 2],
                        angle: 0.0,
                        ..Zeroable::zeroed()
                    },
                );
                emitted += 1;
            }
            if let (Some(tilt), Some(since)) = (tilt, since) {
                let floor = if matches!(layer.stand, Stand::Screen) { Stand::Screen } else { Stand::Floor };
                stamp_since(&mut parts, since, |i| stamp_tilt(&tilt, i, floor, foot));
            }
            let since = tilt.map(|_| part_mark(&parts));
            let scale = 1.0 + lift / CAMERA_PX;
            let (lw, lh) = (w * scale, h * scale);
            let (cx, cy) = (x + w / 2.0, y + h / 2.0 - lift * RISE);
            let rect = [cx - lw / 2.0, cy - lh / 2.0, lw, lh];
            let coverage = if layer.additive { 0.0 } else { 1.0 };
            let strength = layer.opacity * flicker(layer.flicker, layer.id, now);
            match layer.kind {
                LayerKind::Primitive { shape, color, phase, speed } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [phase + now as f32 * speed, 0.0, lw / lh.max(0.01), 0.0],
                            color: [color[0], color[1], color[2], a],
                            kind: PRIMITIVE + shape,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::Stroke(ref stroke) => {
                    let pad = stroke_pad(stroke) * scale;
                    let a = stroke.color[3] * strength;
                    let c = stroke.color;
                    let size = [lw + 2.0 * pad, lh + 2.0 * pad];
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect: [rect[0] - pad, rect[1] - pad, size[0], size[1]],
                            uv: [stroke.width * 0.5 * scale, stroke.glow * scale, size[0], size[1]],
                            color: [c[0] * a, c[1] * a, c[2] * a, a * coverage],
                            kind: match stroke.shape {
                                StrokeShape::Ring => RING,
                                StrokeShape::Line => LINE,
                            },
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::FrostSlab { color, frost, depth, focus } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [frost, depth, focus[0], focus[1]],
                            color: [color[0], color[1], color[2], a],
                            kind: FROST_SLAB,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::GlassBar { color, specular, sheen_x, bevel_px } => {
                    let a = color[3] * strength;
                    let bevel_x = (bevel_px / lw.max(1.0)).min(0.45);
                    let bevel_y = (bevel_px / lh.max(1.0)).min(0.45);
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [specular, sheen_x, bevel_x, bevel_y],
                            color: [color[0], color[1], color[2], a],
                            kind: GLASS_BAR,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::FantasiaLine { state, color, phase, energy } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [lw.max(1.0), lh.max(1.0), phase, energy],
                            color: [color[0], color[1], color[2], a],
                            kind: FANTASIA_LINE + u32::from(state.min(5)),
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::GlassTrace { color, width, ramp, glow, pulse } => {
                    let max_hw = width[0].max(width[1]) * 0.5 * scale;
                    let glow_s = glow * scale;
                    let pulse_pad = if pulse >= -0.25 || pulse <= -1.9 { glow_s * 1.5 + 8.0 } else { 0.0 };
                    let pad = (max_hw + glow_s * 3.0 + 1.5).max(pulse_pad);
                    let a = color[3] * strength;
                    let size = [lw + 2.0 * pad, lh + 2.0 * pad];
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect: [rect[0] - pad, rect[1] - pad, size[0], size[1]],
                            uv: [width[0] * 0.5 * scale, width[1] * 0.5 * scale, glow_s, lw.max(1.0)],
                            color: [color[0], color[1], color[2], a],
                            kind: GLASS_TRACE,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            tilt: [ramp[0], ramp[1], pulse, coverage],
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::DotmaxRail { mode, color, accent, phase, intensity, progress } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [lw.max(1.0), lh.max(1.0), phase, intensity],
                            color: [color[0], color[1], color[2], a],
                            kind: DOTMAX_RAIL + u32::from(mode.min(7)),
                            pivot: [cx, cy],
                            angle: layer.angle,
                            tilt: [accent[0], accent[1], accent[2], progress],
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::LoopBloom { color, accent, phase, progress, energy } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [lw.max(1.0), lh.max(1.0), phase, energy],
                            color: [color[0], color[1], color[2], a],
                            kind: LOOP_BLOOM,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            tilt: [accent[0], accent[1], accent[2], progress],
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::SacredLattice { color, accent, phase, intensity, scale, center, notch_clip } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [lw.max(1.0), lh.max(1.0), phase, intensity],
                            color: [color[0], color[1], color[2], a],
                            kind: SACRED_LATTICE,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            tilt: [accent[0], accent[1], accent[2], scale],
                            stand: [0.0, center[0], center[1], f32::from(notch_clip)],
                        },
                    );
                    emitted += 1;
                }
                LayerKind::ChronoArc { color, accent, value, focused, phase } => {
                    let a = color[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [lw.max(1.0), lh.max(1.0), value, focused],
                            color: [color[0], color[1], color[2], a],
                            kind: CHRONO_ARC,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            tilt: [accent[0], accent[1], accent[2], phase],
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::NotchedFrame { color, border, shadow, notch_px, style } => {
                    let a = color[3] * strength;
                    let s_str = (shadow[3] * strength).clamp(0.0, 1.0);
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: [lw.max(1.0), lh.max(1.0), notch_px, f32::from(style)],
                            color: [color[0], color[1], color[2], a],
                            kind: NOTCHED_FRAME,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            tilt: [border[0], border[1], border[2], border[3] * strength],
                            // Negative stand.x bypasses perspective stand warp while passing
                            // full 4-channel electric shadow & sheen parameters via `in.extra`.
                            stand: [-s_str, shadow[0], shadow[1], shadow[2]],
                        },
                    );
                    emitted += 1;
                }
                LayerKind::Glow(rgba) => {
                    let glow = if layer.additive { self.light() } else { self.shadow() };
                    let Some(glow) = glow else {
                        continue;
                    };
                    let a = rgba[3] * strength;
                    push_part(
                        &mut parts,
                        Draw::Atlas,
                        Instance {
                            rect,
                            uv: glow.uv,
                            color: [rgba[0] * a, rgba[1] * a, rgba[2] * a, a * coverage],
                            kind: MASK,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
                LayerKind::Particles(ref p) => {
                    let size = p.size * scale;
                    let a = p.color[3] * strength;
                    let mut instances: Vec<Instance> = motes(p, rect, now as f32)
                        .into_iter()
                        .filter(|m| m[2] > 0.0)
                        .map(|[mx, my, fade]| {
                            let k = a * fade;
                            Instance::solid(
                                mx - size / 2.0,
                                my - size / 2.0,
                                size,
                                size,
                                [p.color[0] * k, p.color[1] * k, p.color[2] * k, k * coverage],
                            )
                        })
                        .collect();
                    instances.truncate(MAX_INSTANCES - emitted);
                    emitted += instances.len();
                    extend_part(&mut parts, Draw::Atlas, instances);
                }
                LayerKind::Solid(rgba) => {
                    let a = rgba[3] * strength;
                    let mut solid = Instance::solid(
                        rect[0],
                        rect[1],
                        rect[2],
                        rect[3],
                        [rgba[0] * a, rgba[1] * a, rgba[2] * a, a * coverage],
                    );
                    solid.pivot = [cx, cy];
                    solid.angle = layer.angle;
                    push_part(&mut parts, Draw::Atlas, solid);
                    emitted += 1;
                }
                LayerKind::Picture(_) | LayerKind::PicturePart(..) => {
                    let (id, source) = match layer.kind {
                        LayerKind::PicturePart(id, source) => (id, Some(source)),
                        LayerKind::Picture(id) => (id, None),
                        _ => continue,
                    };
                    let frame = self.frame_number;
                    let Some(picture) = self.pictures.get_mut(&id) else {
                        continue;
                    };
                    picture.last_used = frame;
                    let uv = source.unwrap_or([
                        0.0,
                        0.0,
                        picture.width as f32,
                        picture.height as f32,
                    ]);
                    let linear = lw + 0.01 < uv[2] || lh + 0.01 < uv[3];
                    let kind = picture.kind();
                    push_part(
                        &mut parts,
                        Draw::Picture { id, linear },
                        Instance {
                            rect,
                            uv,
                            color: [1.0, 1.0, 1.0, layer.opacity],
                            kind,
                            pivot: [cx, cy],
                            angle: layer.angle,
                            ..Zeroable::zeroed()
                        },
                    );
                    emitted += 1;
                }
            }
            if let (Some(tilt), Some(since)) = (tilt, since) {
                stamp_since(&mut parts, since, |i| stamp_tilt(&tilt, i, layer.stand, foot));
            }
        }
        parts
    }

    fn breath(&mut self, amount: f32, now: f64) -> f32 {
        if amount <= 0.0 {
            return 0.0;
        }
        let origin = *self.breath_origin.get_or_insert(now);
        let t = (now - origin) as f32;
        amount * 0.5 * (1.0 - (t / BREATH_SECONDS * std::f32::consts::TAU).cos())
    }
}

fn flicker(amount: f32, seed: u64, now: f64) -> f32 {
    angel_stage::flicker(amount, seed, now as f32)
}

fn stamp_tilt(tilt: &Tilt, instance: &mut Instance, stand: Stand, foot: [f32; 2]) {
    let mode = match stand {
        Stand::Screen => return,
        Stand::Floor => 1.0,
        Stand::Upright(_) => 2.0,
    };
    instance.tilt = [tilt.centre[0], tilt.centre[1], tilt.near, tilt.zoom];
    instance.stand = [mode, foot[0], foot[1], tilt.squash];
}

fn part_mark(parts: &[(Draw, Vec<Instance>)]) -> (usize, usize) {
    parts.last().map_or((0, 0), |(_, list)| (parts.len() - 1, list.len()))
}

fn stamp_since(parts: &mut [(Draw, Vec<Instance>)], (part, start): (usize, usize), f: impl Fn(&mut Instance)) {
    for (n, (_, list)) in parts.iter_mut().enumerate().skip(part) {
        let from = if n == part { start } else { 0 };
        for instance in list.iter_mut().skip(from) {
            f(instance);
        }
    }
}