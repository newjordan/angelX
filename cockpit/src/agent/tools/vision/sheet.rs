//! Pack a single completed native-vision batch, never the cached prefix.
#![allow(dead_code)]
use super::{ChatMsg, ChatRole, Media};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{Rgb, RgbImage, imageops};

// Digits 1..8. Keep labels in a gutter, not over evidence in the source.
fn label(canvas: &mut RgbImage, x: u32, y: u32, index: usize) {
    const DIGITS: [[u8; 5]; 8] = [
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 2, 2],
        [7, 5, 7, 5, 7],
    ];
    for dy in 0..20 {
        for dx in 0..12 {
            if DIGITS[index][dy as usize / 4] & (4 >> (dx / 4)) != 0 {
                canvas.put_pixel(x + dx, y + dy, Rgb([255, 255, 255]));
            }
        }
    }
}

fn render(items: &[&Media]) -> Option<Media> {
    let images: Vec<_> = items
        .iter()
        .map(|item| {
            let Media::Image { b64, .. } = item else {
                return None;
            };
            let img = image::load_from_memory(&STANDARD.decode(b64).ok()?).ok()?;
            (img.width().max(img.height()) <= 1280).then(|| img.into_rgb8())
        })
        .collect::<Option<_>>()?;
    let n = images.len() as u32;
    let width = images.iter().map(RgbImage::width).max()?.max(24);
    let height = images.iter().map(RgbImage::height).max()?.max(1);
    // Choose the grid that retains the largest common scale; never upscale.
    let (cols, rows) = (1..=n).map(|c| (c, n.div_ceil(c))).max_by_key(|&(c, r)| {
        let scale = ((1280 / c - 4) * 10000 / width).min((1280 / r - 28) * 10000 / height);
        (scale, u32::MAX - c * r)
    })?;
    let w = width.min(1280 / cols - 4) + 4;
    let h = height.min(1280 / rows - 28) + 28;
    // Monochrome previews: use a neutral gutter so no RGB channel carries
    // extra information. Never discard color in a single source pixel.
    let gray = crate::agent::harness::env_flag("ANGEL_TASK_CHAIN", false)
        && images
            .iter()
            .all(|im| im.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
    let gutter = if gray { [32; 3] } else { [28, 32, 39] };
    let mut canvas = RgbImage::from_pixel(cols * w, rows * h, Rgb(gutter));
    for (i, img) in images.iter().enumerate() {
        let (x, y) = ((i as u32 % cols) * w, (i as u32 / cols) * h);
        label(&mut canvas, x + 6, y + 3, i);
        let (tw, th) = (img.width().min(w - 4), img.height().min(h - 28));
        let (tw, th) = (
            (img.width() * th / img.height()).clamp(1, tw),
            (img.height() * tw / img.width()).clamp(1, th),
        );
        let tile = super::codec::resize_rgb(img, tw, th);
        imageops::replace(
            &mut canvas,
            &tile,
            (x + (w - tw) / 2).into(),
            (y + 26 + (h - 28 - th) / 2).into(),
        );
    }
    // Highly compressible diagrams and screenshots can be much larger as JPEG.
    // Do not spend more wire bytes than the original normalized attachments.
    let budget: usize = items
        .iter()
        .map(|m| match m {
            Media::Image { b64, .. } => b64.len(),
            _ => 0,
        })
        .sum();
    let within_budget = |bytes: &[u8]| bytes.len().div_ceil(3) * 4 <= budget;
    if items
        .iter()
        .all(|m| matches!(m, Media::Image { mime, .. } if mime == "image/png"))
    {
        if let Ok(bytes) = super::codec::encode_png(&canvas, gray)
            && within_budget(&bytes)
        {
            return Media::image_from_bytes(&bytes, "vision sheet").ok();
        }
    }
    let sub = if gray {
        mozjpeg_rs::Subsampling::Gray
    } else {
        mozjpeg_rs::Subsampling::S444
    };
    let bytes = super::codec::encode_mozjpeg(&canvas, 84, sub, true)
        .or_else(|_| {
            let mut fallback = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut fallback, 85)
                .encode_image(&canvas)
                .map(|()| fallback)
                .map_err(|e| e.to_string())
        })
        .ok()?;
    if !within_budget(&bytes) {
        return None;
    }
    Media::image_from_bytes(&bytes, "vision sheet").ok()
}

/// Preserve each tool ID and question. A failed/mixed batch, explicit detail
/// request or codec error leaves every image and receipt intact.
pub(crate) fn pack(batch: &mut [ChatMsg]) {
    let Some((request, replies)) = batch.split_first_mut() else {
        return;
    };
    pack_looks(&request.tool_calls, replies);
}

/// Only a trailing group of guarded looks may join across a mixed batch.
/// Retain every preceding reply unchanged, and never touch previous batches.
pub(crate) fn pack_guarded_tail(batch: &mut [ChatMsg]) {
    let Some((request, replies)) = batch.split_first_mut() else {
        return;
    };
    let calls = &request.tool_calls;
    if calls.len() != replies.len() {
        return;
    }
    let start = calls
        .iter()
        .rposition(|c| c.name != "vision_look")
        .map_or(0, |i| i + 1);
    if start > 0 && calls[start..].iter().any(|c| c.args["after_ok"] != true) {
        return;
    }
    pack_looks(&calls[start..], &mut replies[start..]);
}

fn is_packed_smartcell_reply(content: &str) -> bool {
    content.contains("[SmartCell ·")
        || content.contains("[SmartCell unet_")
        || content.contains("[SmartCell doc")
        || content.contains("[SmartCell ruler")
        || content.contains("[SmartCell diff")
        || content.contains("[SmartCell video")
        || content.contains("[SmartCell track_zoom")
        || content.contains("[SmartCell grid_probe")
        || content.contains("[SmartCell rolling_delta")
        || content.contains("[SmartCell tiles")
        || content.contains("grid_probe")
        || content.contains("motion_scan")
        || content.contains("track_zoom")
        || content.contains("rolling_delta")
}

fn pack_looks(calls: &[crate::agent::club::ToolCall], replies: &mut [ChatMsg]) {
    if calls.len() != replies.len() {
        return;
    }
    // Never double-pack replies that are already SmartCell sheets (`motion_scan`, `diff`,
    // `grid_probe`, `smartcell`, `rolling_delta`, `tiles`) — shrinking a 3-panel diff or 8-cell
    // filmstrip inside another grid destroys legibility!
    if replies
        .iter()
        .any(|r| is_packed_smartcell_reply(&r.content))
    {
        // Pack ONLY any contiguous subset of >=2 un-packed linked single-image calls when SmartCell is on.
        if super::vision_smartcell_enabled() {
            pack_unpacked_parallel_smartcells(calls, replies);
        }
        return;
    }
    if calls.iter().zip(replies.iter()).any(|(call, reply)| {
        call.name != "vision_look"
            || call.args["raw_frames"].as_bool() == Some(true)
            || reply.role != ChatRole::Tool
            || reply.tool_call_id.as_ref() != Some(&call.id)
            || reply.attachments.is_empty()
    }) {
        return;
    }
    let total: usize = replies.iter().map(|r| r.attachments.len()).sum();
    if total < 2 {
        return;
    }
    // When SmartCell is enabled and every call is a clean single-image look, upgrade parallel
    // single-image looks straight into Highlight/Prune SmartCells!
    if super::vision_smartcell_enabled()
        && calls.len() >= 2
        && pack_unpacked_parallel_smartcells(calls, replies)
    {
        return;
    }
    // Split batches >8 into balanced chunks of at most 8 images each so burst
    // multi-frame looks still pack into compact sheets without losing detail.
    let chunks_target = total.div_ceil(8);
    let target_per_chunk = total.div_ceil(chunks_target).clamp(2, 8);
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut start = 0;
    while start < replies.len() {
        let mut end = start;
        let mut count = 0;
        while end < replies.len() {
            let next = replies[end].attachments.len();
            if count > 0 && (count + next > 8 || (total > 8 && count + next > target_per_chunk)) {
                break;
            }
            count += next;
            end += 1;
            if count >= 8 {
                break;
            }
        }
        ranges.push(start..end);
        start = end;
    }
    let mut rendered: Vec<(std::ops::Range<usize>, Media)> = Vec::new();
    for range in ranges {
        let items: Vec<_> = replies[range.clone()]
            .iter()
            .flat_map(|r| r.attachments.iter())
            .collect();
        if items.len() < 2 || items.len() > 8 {
            continue;
        }
        let Some(sheet) = render(&items) else {
            return;
        };
        rendered.push((range, sheet));
    }
    if rendered.is_empty() {
        return;
    }
    let multi_sheet = rendered.len() > 1;
    for (sheet_idx, (range, sheet)) in rendered.into_iter().enumerate() {
        let mut first = 1;
        let sheet_prefix = if multi_sheet {
            format!("sheet {} ", sheet_idx + 1)
        } else {
            String::new()
        };
        for reply in &mut replies[range.clone()] {
            let count = reply.attachments.len();
            let panels = if count == 1 {
                first.to_string()
            } else {
                format!("{first}–{}", first + count - 1)
            };
            let marker = format!("[vision_look · {count} image(s) attached natively]");
            let question = reply
                .content
                .strip_prefix(&marker)
                .unwrap_or(&reply.content);
            reply.content = format!(
                "[vision_look · {sheet_prefix}sheet panel(s) {panels} in request order]{question}"
            )
            .replace("sheet sheet", "sheet")
            .into();
            reply.attachments = [].into();
            first += count;
        }
        let last = &mut replies[range.end - 1];
        last.attachments = [sheet].into();
        let hint = if super::vision_smartcell_enabled() {
            "Numbered SmartCell overview; use crop=[x,y,w,h] or auto_zoom_roi=true for sharp Lanczos3 detail zoom."
        } else {
            "Numbered overview; use raw_frames=true on detail crops before precise measurements."
        };
        last.content = format!("{}\n{hint}", last.content).into();
    }
}

/// Upgrade `>= 2` parallel unpacked linked single-image `vision_look` replies in one turn into a
/// Highlight/Prune SmartCell grid without touching already-packed sheets OR shrinking unrelated
/// dense text/code/document screenshots into cramped tiles!
fn pack_unpacked_parallel_smartcells(
    calls: &[crate::agent::club::ToolCall],
    replies: &mut [ChatMsg],
) -> bool {
    let eligible: Vec<usize> = calls
        .iter()
        .zip(replies.iter())
        .enumerate()
        .filter_map(|(idx, (call, reply))| {
            let already_sheet = is_packed_smartcell_reply(&reply.content);
            // Keep dense code/document single-image views at full lossless resolution!
            let dense_text = reply.content.contains("ui_or_document(")
                || reply.content.contains("fine_detail_or_text(");
            let ok = call.name == "vision_look"
                && call.args["raw_frames"].as_bool() != Some(true)
                && reply.role == ChatRole::Tool
                && reply.tool_call_id.as_ref() == Some(&call.id)
                && reply.attachments.len() == 1
                && !already_sheet
                && !dense_text;
            ok.then_some(idx)
        })
        .collect();
    if eligible.len() < 2 {
        return false;
    }
    let mut inputs = Vec::with_capacity(eligible.len());
    for (pos, &idx) in eligible.iter().enumerate() {
        let Some(Media::Image { b64, .. }) = replies[idx].attachments.first() else {
            return false;
        };
        let Ok(raw) = STANDARD.decode(b64) else {
            return false;
        };
        let Ok(rgb) = super::codec::decode_to_rgb(&raw) else {
            return false;
        };
        let raw_lbl = calls[idx].args["path"].as_str().unwrap_or("img");
        let short_lbl = std::path::Path::new(raw_lbl)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("img{}", pos + 1));
        inputs.push(super::smartcell::SmartCellInput {
            label: short_lbl,
            image: rgb,
            role_hint: None,
            roi_hint: None,
        });
    }
    // Only auto-merge parallel single-image calls when they share exact dimensions (linked frames
    // from the same video/screen/camera; avoid merging unrelated heterogeneous images).
    let (w0, h0) = (inputs[0].image.width(), inputs[0].image.height());
    let comparable = inputs
        .iter()
        .all(|c| c.image.width() == w0 && c.image.height() == h0);
    if !comparable {
        return false;
    }
    let Ok(packed) = super::smartcell::pack_smartcells(&inputs, true, false, 1440) else {
        return false;
    };
    let last_idx = *eligible.last().unwrap();
    for (pos, &idx) in eligible.iter().enumerate() {
        replies[idx].attachments = [].into();
        if idx != last_idx {
            replies[idx].content = format!(
                "[vision_look · packed into SmartCell batch cell #{}]",
                pos + 1
            )
            .into();
        }
    }
    replies[last_idx].attachments = packed.media.into();
    replies[last_idx].content = format!("{}\n{}", replies[last_idx].content, packed.receipt).into();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::club::ToolCall;
    use serde_json::json;

    fn batch() -> Vec<ChatMsg> {
        let calls = (0..3)
            .map(|i| ToolCall {
                id: format!("c{i}"),
                name: "vision_look".into(),
                args: json!({"path":format!("{i}.png")}),
            })
            .collect();
        let mut msgs = vec![ChatMsg::assistant_calls(calls)];
        for i in 0..3 {
            let mut color = [0, 0, 0];
            color[i] = 255;
            let img = RgbImage::from_pixel(1024, 768, Rgb(color));
            let mut png = std::io::Cursor::new(Vec::new());
            img.write_to(&mut png, image::ImageFormat::Png).unwrap();
            let mut msg = ChatMsg::tool(
                format!("c{i}"),
                format!("[vision_look · 1 image(s) attached natively]\nQuestion: Q{i}"),
            );
            msg.attachments = [Media::image_from_bytes(png.get_ref(), "sample").unwrap()].into();
            msgs.push(msg);
        }
        msgs
    }

    #[test]
    fn sight12_labels_in_order_and_keeps_each_question_and_id() {
        let _guard = crate::tests::env_lock();
        let _sc = crate::tests::TestEnvGuard::set("ANGEL_VISION_SMARTCELL", "0");
        let mut msgs = batch();
        pack(&mut msgs);
        for (i, msg) in msgs[1..].iter().enumerate() {
            assert_eq!(msg.tool_call_id, Some(format!("c{i}")));
            assert!(msg.content.contains(&format!("panel(s) {} ", i + 1)));
            assert!(msg.content.contains(&format!("Question: Q{i}")));
            assert_eq!(msg.attachments.len(), usize::from(i == 2));
        }
        let Media::Image { b64, .. } = &msgs[3].attachments[0] else {
            panic!()
        };
        let sheet = image::load_from_memory(&STANDARD.decode(b64).unwrap())
            .unwrap()
            .to_rgb8();
        assert!(sheet.width() <= 1280 && sheet.height() <= 1280);
        for (i, (x, y)) in [(320, 320), (960, 320), (320, 940)].into_iter().enumerate() {
            assert!(sheet.get_pixel(x, y)[i] > 240);
        }
    }

    #[test]
    fn sight12_raw_failed_or_malformed_batch_is_atomic() {
        let original = batch();
        for i in 0..4 {
            let mut msgs = original.clone();
            match i {
                0 => {
                    std::sync::Arc::make_mut(&mut msgs[0].tool_calls)[1].args["raw_frames"] =
                        json!(true)
                }
                1 => msgs[2].attachments = [].into(),
                2 => {
                    msgs[3].attachments = [Media::Image {
                        mime: "image/png".into(),
                        b64: "not a png".into(),
                    }]
                    .into()
                }
                _ => msgs[1].tool_call_id = Some("unexpected".into()),
            }
            let before = serde_json::to_value(&msgs).unwrap();
            pack(&mut msgs);
            assert_eq!(serde_json::to_value(&msgs).unwrap(), before);
        }
    }

    #[test]
    fn champ_chunks_over_eight_looks_into_multiple_sheets() {
        let _guard = crate::tests::env_lock();
        let _sc = crate::tests::TestEnvGuard::set("ANGEL_VISION_SMARTCELL", "0");
        let n = 11usize;
        let calls = (0..n)
            .map(|i| ToolCall {
                id: format!("c{i}"),
                name: "vision_look".into(),
                args: json!({"path": format!("{i}.png")}),
            })
            .collect();
        let mut msgs = vec![ChatMsg::assistant_calls(calls)];
        for i in 0..n {
            let img = RgbImage::from_pixel(320, 240, Rgb([(i * 20) as u8, 80, 160]));
            let mut png = std::io::Cursor::new(Vec::new());
            img.write_to(&mut png, image::ImageFormat::Png).unwrap();
            let mut msg = ChatMsg::tool(
                format!("c{i}"),
                format!("[vision_look · 1 image(s) attached natively]\nQuestion: Q{i}"),
            );
            msg.attachments = [Media::image_from_bytes(png.get_ref(), "sample").unwrap()].into();
            msgs.push(msg);
        }
        pack(&mut msgs);
        let sheet_replies: Vec<usize> = msgs[1..]
            .iter()
            .enumerate()
            .filter_map(|(idx, m)| (!m.attachments.is_empty()).then_some(idx))
            .collect();
        assert_eq!(sheet_replies, vec![5, 10]);
        for (i, msg) in msgs[1..].iter().enumerate() {
            assert_eq!(msg.tool_call_id, Some(format!("c{i}")));
            assert!(msg.content.contains(&format!("Question: Q{i}")));
            assert!(msg.content.contains("panel(s)"));
        }
    }
}
