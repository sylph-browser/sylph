use glow::HasContext;
use sylph_layout::Rect;

pub const BACKGROUND: u32 = 0xEEF2F8;

/// Clears the bound framebuffer to the chrome background, shown wherever
/// neither webview has drawn yet.
pub fn clear(gl: &glow::Context) {
    let channel = |shift: u32| ((BACKGROUND >> shift) & 0xFF) as f32 / 255.0;
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(channel(16), channel(8), channel(0), 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// GL counts y from the bottom, so rects are flipped against `window_height`.
pub fn gl_rect(rect: Rect, window_height: u32) -> euclid::default::Rect<i32> {
    let y = window_height as i64 - rect.bottom() as i64;
    euclid::rect(
        rect.x as i32,
        y as i32,
        rect.width as i32,
        rect.height as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gl_rect_flips_y() {
        assert_eq!(
            gl_rect(Rect::new(10, 0, 50, 20), 100),
            euclid::rect(10, 80, 50, 20)
        );
        assert_eq!(
            gl_rect(Rect::new(0, 80, 5, 20), 100),
            euclid::rect(0, 0, 5, 20)
        );
    }
}
