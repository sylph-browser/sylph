use glow::HasContext;
use sylph_layout::{Frame, Metrics, Rect};

pub const BACKGROUND: u32 = 0xEEF2F8;
const PAGE_EDGE: u32 = 0xDDE3EE;
const FIELD: u32 = 0xFFFFFF;
const TAB_ACTIVE: u32 = 0xFFFFFF;
const TAB_IDLE: u32 = 0xE3E8F1;

/// Flat placeholder shapes for the chrome until the HTML UI webview draws it.
pub fn shapes(frame: &Frame, metrics: &Metrics) -> Vec<(Rect, u32)> {
    let unit = metrics.gap.max(1.0);
    let s = |v: f64| (v * unit / 8.0).round() as u32;
    let mut out = Vec::new();

    if let Some(sidebar) = frame.sidebar {
        let pad = s(10.0);
        let x = sidebar.x + pad;
        let width = sidebar.width.saturating_sub(2 * pad);
        out.push((Rect::new(x, sidebar.y + pad, width, s(36.0)), FIELD));
        let mut y = sidebar.y + pad + s(52.0);
        for i in 0..6 {
            let color = if i == 0 { TAB_ACTIVE } else { TAB_IDLE };
            out.push((Rect::new(x, y, width, s(32.0)), color));
            y += s(38.0);
        }
    }

    if let Some(strip) = frame.tab_strip {
        let tab_width = s(200.0);
        let mut x = strip.x + s(10.0);
        for i in 0..4 {
            let color = if i == 0 { TAB_ACTIVE } else { TAB_IDLE };
            let height = strip.height.saturating_sub(s(10.0));
            out.push((Rect::new(x, strip.y + s(6.0), tab_width, height), color));
            x += tab_width + s(6.0);
        }
    }

    if let Some(toolbar) = frame.toolbar {
        out.push((
            Rect::new(
                toolbar.x + s(96.0),
                toolbar.y + s(6.0),
                toolbar.width.saturating_sub(s(192.0)),
                toolbar.height.saturating_sub(s(12.0)),
            ),
            FIELD,
        ));
    }

    let c = frame.content;
    if c.x != 0 || c.y != 0 {
        out.push((
            Rect::new(
                c.x.saturating_sub(1),
                c.y.saturating_sub(1),
                c.width + 2,
                c.height + 2,
            ),
            PAGE_EDGE,
        ));
    }
    out
}

/// Clears the window to the chrome background and fills the placeholder shapes.
/// GL counts y from the bottom, so rects are flipped against `window_height`.
pub fn draw(gl: &glow::Context, window_height: u32, shapes: &[(Rect, u32)]) {
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        set_clear_color(gl, BACKGROUND);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.enable(glow::SCISSOR_TEST);
        for (rect, color) in shapes {
            let (x, y, w, h) = gl_rect(*rect, window_height);
            gl.scissor(x, y, w, h);
            set_clear_color(gl, *color);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        gl.disable(glow::SCISSOR_TEST);
    }
}

pub fn gl_rect(rect: Rect, window_height: u32) -> (i32, i32, i32, i32) {
    let y = window_height as i64 - rect.bottom() as i64;
    (
        rect.x as i32,
        y as i32,
        rect.width as i32,
        rect.height as i32,
    )
}

unsafe fn set_clear_color(gl: &glow::Context, rgb: u32) {
    let channel = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    unsafe { gl.clear_color(channel(16), channel(8), channel(0), 1.0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use sylph_layout::{Layout, arrange};

    #[test]
    fn gl_rect_flips_y() {
        assert_eq!(gl_rect(Rect::new(10, 0, 50, 20), 100), (10, 80, 50, 20));
        assert_eq!(gl_rect(Rect::new(0, 80, 5, 20), 100), (0, 0, 5, 20));
    }

    #[test]
    fn every_layout_draws_something() {
        let m = Metrics::default();
        for layout in Layout::ALL {
            let frame = arrange(layout, false, 1280, 800, &m);
            assert!(!shapes(&frame, &m).is_empty(), "{layout:?}");
        }
    }
}
