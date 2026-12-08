use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::imageops::{self, FilterType};
use image::{ImageFormat, RgbaImage};
use servo::{Image, PixelFormat};

/// Largest edge kept; enough for a 24px icon on a 2x display.
const MAX_EDGE: u32 = 48;

/// Turns a page favicon into a PNG data URL the shell can show in an `<img>`.
pub fn data_url(icon: &Image) -> Option<String> {
    let image = to_rgba(icon)?;
    let image = if image.width() > MAX_EDGE || image.height() > MAX_EDGE {
        let scale = MAX_EDGE as f32 / image.width().max(image.height()) as f32;
        let width = ((image.width() as f32 * scale).round() as u32).max(1);
        let height = ((image.height() as f32 * scale).round() as u32).max(1);
        imageops::resize(&image, width, height, FilterType::Triangle)
    } else {
        image
    };
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(png)))
}

fn to_rgba(icon: &Image) -> Option<RgbaImage> {
    let pixels = (icon.width as usize).checked_mul(icon.height as usize)?;
    if pixels == 0 {
        return None;
    }
    let data = icon.data();
    // Servo hands out decoded images with premultiplied alpha.
    let rgba: Vec<u8> = match icon.format {
        PixelFormat::RGBA8 => data
            .get(..pixels * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, a]| unpremultiply(r, g, b, a))
            .collect(),
        PixelFormat::BGRA8 => data
            .get(..pixels * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[b, g, r, a]| unpremultiply(r, g, b, a))
            .collect(),
        PixelFormat::RGB8 => data
            .get(..pixels * 3)?
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        PixelFormat::KA8 => data
            .get(..pixels * 2)?
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[k, a]| [k, k, k, a])
            .collect(),
        PixelFormat::K8 => data
            .get(..pixels)?
            .iter()
            .flat_map(|&k| [k, k, k, 255])
            .collect(),
    };
    RgbaImage::from_raw(icon.width, icon.height, rgba)
}

fn unpremultiply(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
    if a == 0 || a == 255 {
        return [r, g, b, a];
    }
    let undo = |c: u8| ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
    [undo(r), undo(g), undo(b), a]
}

#[cfg(test)]
mod tests {
    use super::unpremultiply;

    #[test]
    fn unpremultiply_restores_colour() {
        assert_eq!(unpremultiply(64, 0, 128, 128), [128, 0, 255, 128]);
        assert_eq!(unpremultiply(10, 20, 30, 255), [10, 20, 30, 255]);
        assert_eq!(unpremultiply(0, 0, 0, 0), [0, 0, 0, 0]);
    }
}
