//! Compressed transport for generated dots, with independently owned cells.
//!
//! Kitty PNG transport and Unicode placeholder rules:
//! https://sw.kovidgoyal.net/kitty/graphics-protocol/
//! The only encoder input is a composed Braille grid, never a source image.

use crate::ui::dots::canvas::DotGeometry;
use crate::ui::term::art::ColoredBrailleImage;
use base64::Engine;
use image::ImageEncoder;
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Rect, Size},
    style::Color,
};
use std::fmt::Write;
use std::num::NonZeroU16;

use angel_stage::marks::mark;

pub(crate) struct DotProtocol {
    size: Size,
    id: u32,
    upload: Option<String>,
}

impl DotProtocol {
    pub(crate) fn encode(
        geometry: DotGeometry,
        image: &ColoredBrailleImage,
        size: Size,
        id: u32,
    ) -> Result<Self, String> {
        Self::encode_on(geometry, image, size, id, None)
    }

    pub(crate) fn encode_on(
        geometry: DotGeometry,
        image: &ColoredBrailleImage,
        size: Size,
        id: u32,
        background: Option<[u8; 4]>,
    ) -> Result<Self, String> {
        Self::encode_for(geometry, image, size, id, background, tmux_passthrough())
    }

    /// Direct zero-PNG native-pixel RGBA upload for high-resolution ordered-dither
    /// dotmax surfaces in the `angel-glass` GPU window.
    pub(crate) fn encode_rgba(
        rgba: image::RgbaImage,
        size: Size,
        id: u32,
    ) -> Result<Self, String> {
        if size.width == 0
            || size.height == 0
            || size.width > 256
            || size.height > 256
            || id == 0
            || id > 0x00ff_ffff
        {
            return Err("dot placement outside bounded cell/id range".into());
        }
        let (width, height) = rgba.dimensions();
        if width == 0 || height == 0 {
            return Err("empty high-resolution dot canvas".into());
        }
        if crate::ui::glass::active() {
            crate::ui::glass::upload_picture(
                id,
                (width, height),
                rgba.into_raw(),
                (size.width, size.height),
            );
            return Ok(Self {
                size,
                id,
                upload: None,
            });
        }
        Err("high-resolution RGBA dot upload requires glass window".into())
    }

    fn encode_for(
        geometry: DotGeometry,
        image: &ColoredBrailleImage,
        size: Size,
        id: u32,
        background: Option<[u8; 4]>,
        tmux: bool,
    ) -> Result<Self, String> {
        if size.width == 0
            || size.height == 0
            || size.width > 256
            || size.height > 256
            || id == 0
            || id > 0x00ff_ffff
        {
            return Err("dot placement outside bounded cell/id range".into());
        }
        let rgba = match background {
            Some(background) => geometry.rasterize_on(image, background),
            None => geometry.rasterize(image),
        }
        .ok_or("invalid generated dot canvas")?;
        if crate::ui::glass::active() {
            crate::ui::glass::upload_picture(
                id,
                (geometry.width, geometry.height),
                rgba.into_raw(),
                (size.width, size.height),
            );
            return Ok(Self { size, id, upload: None });
        }
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new_with_quality(
            &mut png,
            image::codecs::png::CompressionType::Default,
            image::codecs::png::FilterType::Up,
        )
        .write_image(
            rgba.as_raw(),
            geometry.width,
            geometry.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| error.to_string())?;
        if png.len() > 384 * 1024 {
            return Err("dot frame exceeds bounded terminal payload".into());
        }
        let payload = base64::engine::general_purpose::STANDARD.encode(png);
        let (start, escape, end) = if tmux {
            ("\x1bPtmux;", "\x1b\x1b", "\x1b\\")
        } else {
            ("", "\x1b", "")
        };
        let mut upload = String::with_capacity(payload.len() + payload.len() / 100);
        let chunks = payload.as_bytes().chunks(4096);
        let count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            let more = u8::from(index + 1 < count);
            upload.push_str(start);
            if index == 0 {
                write!(
                    upload,
                    "{escape}_Gq=2,a=T,U=1,f=100,C=1,i={id},c={},r={},m={more};",
                    size.width, size.height
                )
                .unwrap();
            } else {
                write!(upload, "{escape}_Gq=2,m={more};").unwrap();
            }
            upload.push_str(std::str::from_utf8(chunk).expect("base64 is ASCII"));
            upload.push_str(escape);
            upload.push('\\');
            upload.push_str(end);
        }
        Ok(Self {
            size,
            id,
            upload: Some(upload),
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn size(&self) -> Size {
        self.size
    }

    pub(crate) fn image_id(&self) -> u32 {
        self.id
    }

    pub(crate) fn take_upload(&mut self) -> Option<String> {
        self.upload.take()
    }

    pub(crate) fn render(&self, area: Rect, buffer: &mut Buffer) {
        placeholders(self.id, self.size, area, buffer);
    }
}

pub(crate) fn placeholders(id: u32, size: Size, area: Rect, buffer: &mut Buffer) {
    let color = Color::Rgb((id >> 16) as u8, (id >> 8) as u8, id as u8);
    let max_span = angel_stage::marks::DIACRITICS.len() as u16;
    let width = area.width.min(size.width).min(max_span);
    let height = area.height.min(size.height).min(max_span);
    let forced_one = CellDiffOption::ForcedWidth(NonZeroU16::new(1).unwrap());
    let mut scratch = [0xF4u8, 0x8E, 0xBB, 0xAE, 0, 0, 0, 0, 0, 0, 0, 0];
    for y in 0..height {
        let y_len = mark(usize::from(y))
            .encode_utf8(&mut scratch[4..8])
            .len();
        let row_len = 4 + y_len;
        for x in 0..width {
            if let Some(cell) = buffer.cell_mut((area.x + x, area.y + y)) {
                let x_len = mark(usize::from(x))
                    .encode_utf8(&mut scratch[row_len..])
                    .len();
                let sym = std::str::from_utf8(&scratch[..row_len + x_len])
                    .expect("U+10EEEE and the marks encode valid UTF-8");
                cell.set_symbol(sym)
                    .set_fg(color)
                    .set_diff_option(forced_one);
            }
        }
    }
}

pub(crate) fn tmux_passthrough() -> bool {
    #[cfg(test)]
    {
        false
    }
    #[cfg(not(test))]
    {
        if crate::ui::glass::active() {
            return false;
        }
        static TMUX: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *TMUX.get_or_init(|| {
            std::env::var_os("TMUX").is_some()
                || std::env::var("TERM").is_ok_and(|term| term.starts_with("tmux"))
                || std::env::var("TERM_PROGRAM").is_ok_and(|program| program == "tmux")
        })
    }
}

#[cfg(test)]
pub(crate) fn decode_upload(upload: &str) -> image::RgbaImage {
    let mut payload = String::new();
    for command in upload.split("\x1b\\").filter(|command| !command.is_empty()) {
        let (_, chunk) = command.split_once(';').expect("kitty command payload");
        assert!(chunk.len() <= 4096, "kitty payload chunk must stay bounded");
        payload.push_str(chunk);
    }
    image::load_from_memory(
        &base64::engine::general_purpose::STANDARD
            .decode(payload)
            .expect("base64 payload"),
    )
    .expect("PNG payload")
    .to_rgba8()
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/dot_protocol__tests.rs"]
mod tests;
