use glow::HasContext;
use sylph_layout::{Frame, Item, Metrics, Rect, Toolbars};

pub const BACKGROUND: u32 = 0xEEF2F8;
const PAGE_EDGE: u32 = 0xDDE3EE;
const FIELD: u32 = 0xFFFFFF;
const TAB_ACTIVE: u32 = 0xFFFFFF;
const TAB_IDLE: u32 = 0xE3E8F1;
const CONTROL: u32 = 0xD5DCE8;

/// Flat placeholder shapes for the chrome until the HTML UI webview draws it.
pub fn shapes(frame: &Frame, toolbars: &Toolbars, metrics: &Metrics) -> Vec<(Rect, u32)> {
    let s = |v: f64| (v * metrics.scale).round() as u32;
    let mut out = Vec::new();

    for placed in &frame.bars {
        let Some(bar) = toolbars.bars.get(placed.index) else {
            continue;
        };
        let r = placed.rect;
        if placed.edge.is_vertical() {
            let pad = s(10.0);
            let x = r.x + pad;
            let width = r.width.saturating_sub(2 * pad);
            let mut y = r.y + pad;
            if bar.has(Item::WindowControls) {
                y += s(32.0);
            }
            if bar.has(Item::Address) {
                out.push((Rect::new(x, y, width, s(36.0)), FIELD));
                y += s(52.0);
            }
            if bar.has(Item::Tabs) {
                for i in 0..6 {
                    let color = if i == 0 { TAB_ACTIVE } else { TAB_IDLE };
                    out.push((Rect::new(x, y, width, s(32.0)), color));
                    y += s(38.0);
                }
            }
            continue;
        }

        let mut left = r.x + s(10.0);
        let mut right = r.right().saturating_sub(s(10.0));
        let controls = 3 * s(46.0);
        if bar.items.first() == Some(&Item::WindowControls) {
            for i in 0..3 {
                out.push((
                    Rect::new(
                        left + i * s(20.0),
                        (r.y + r.height / 2).saturating_sub(s(6.0)),
                        s(12.0),
                        s(12.0),
                    ),
                    CONTROL,
                ));
            }
            left += s(76.0);
        } else if bar.items.last() == Some(&Item::WindowControls) {
            right = r.right().saturating_sub(controls);
            for i in 0..3 {
                out.push((
                    Rect::new(
                        right + i * s(46.0) + s(17.0),
                        (r.y + r.height / 2).saturating_sub(s(6.0)),
                        s(12.0),
                        s(12.0),
                    ),
                    CONTROL,
                ));
            }
            right = right.saturating_sub(s(10.0));
        }
        let height = r.height.saturating_sub(s(12.0));
        if bar.has(Item::Tabs) {
            let tab_width = s(200.0);
            let mut x = left;
            for i in 0..4 {
                if x + tab_width > right {
                    break;
                }
                let color = if i == 0 { TAB_ACTIVE } else { TAB_IDLE };
                out.push((Rect::new(x, r.y + s(6.0), tab_width, height), color));
                x += tab_width + s(6.0);
            }
        } else if bar.has(Item::Address) {
            if bar.has(Item::Navigation) {
                left += s(96.0);
            }
            let width = right.saturating_sub(left).min(s(720.0));
            let x = left + (right.saturating_sub(left) - width) / 2;
            out.push((Rect::new(x, r.y + s(6.0), width, height), FIELD));
        }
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
    use sylph_layout::{Platform, Preset, arrange};

    #[test]
    fn gl_rect_flips_y() {
        assert_eq!(gl_rect(Rect::new(10, 0, 50, 20), 100), (10, 80, 50, 20));
        assert_eq!(gl_rect(Rect::new(0, 80, 5, 20), 100), (0, 0, 5, 20));
    }

    #[test]
    fn shapes_stay_inside_the_window() {
        let m = Metrics::default();
        for platform in [Platform::Windows, Platform::MacOs] {
            for preset in Preset::ALL {
                let t = preset.toolbars(platform);
                let frame = arrange(&t, false, 1280, 800, &m);
                let shapes = shapes(&frame, &t, &m);
                assert!(!shapes.is_empty(), "{preset:?}");
                for (r, _) in shapes {
                    assert!(r.right() <= 1281 && r.bottom() <= 801, "{preset:?} {r:?}");
                }
            }
        }
    }
}
