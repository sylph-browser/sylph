use glow::HasContext;
use servo::RenderingContext;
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

/// Copies `rects` of the shell's frame over what is already in the window, for
/// bars that slide in over the page. The shell is as large as the window, so a
/// rect is the same in both.
pub fn overlay(
    gl: &glow::Context,
    shell: &dyn RenderingContext,
    window: &dyn RenderingContext,
    rects: &[Rect],
    window_height: u32,
) {
    // Binding a context's framebuffer is the only way to learn which one it is.
    shell.prepare_for_rendering();
    let source = unsafe { gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING) };
    window.prepare_for_rendering();
    let target = unsafe { gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING) };
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, source);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
        for rect in rects {
            let r = gl_rect(*rect, window_height);
            let (x0, y0, x1, y1) = (r.min_x(), r.min_y(), r.max_x(), r.max_y());
            gl.blit_framebuffer(
                x0,
                y0,
                x1,
                y1,
                x0,
                y0,
                x1,
                y1,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, target);
    }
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
