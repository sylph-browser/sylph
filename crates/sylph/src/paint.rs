use sylph_layout::{Frame, Metrics, Rect};

const BACKGROUND: u32 = 0xEEF2F8;
const PAGE: u32 = 0xFFFFFF;
const PAGE_EDGE: u32 = 0xDDE3EE;
const FIELD: u32 = 0xFFFFFF;
const TAB_ACTIVE: u32 = 0xFFFFFF;
const TAB_IDLE: u32 = 0xE3E8F1;

pub fn frame(buf: &mut [u32], width: u32, height: u32, frame: &Frame, metrics: &Metrics) {
    let mut canvas = Canvas { buf, width, height };
    canvas.buf.fill(BACKGROUND);

    let unit = metrics.gap.max(1.0);
    let s = |v: f64| (v * unit / 8.0).round() as u32;
    let radius = metrics.corner_radius.round() as u32;

    if let Some(sidebar) = frame.sidebar {
        let pad = s(10.0);
        let inner = Rect::new(
            sidebar.x + pad,
            sidebar.y + pad,
            sidebar.width.saturating_sub(2 * pad),
            0,
        );
        canvas.round_rect(
            Rect {
                height: s(36.0),
                ..inner
            },
            radius,
            FIELD,
        );
        let mut y = inner.y + s(52.0);
        for i in 0..6 {
            let color = if i == 0 { TAB_ACTIVE } else { TAB_IDLE };
            canvas.round_rect(
                Rect {
                    y,
                    height: s(32.0),
                    ..inner
                },
                radius,
                color,
            );
            y += s(38.0);
        }
    }

    if let Some(strip) = frame.tab_strip {
        let tab_width = s(200.0);
        let mut x = strip.x + s(10.0);
        for i in 0..4 {
            let color = if i == 0 { TAB_ACTIVE } else { TAB_IDLE };
            let tab = Rect::new(
                x,
                strip.y + s(6.0),
                tab_width,
                strip.height.saturating_sub(s(10.0)),
            );
            canvas.round_rect(tab, radius, color);
            x += tab_width + s(6.0);
        }
    }

    if let Some(toolbar) = frame.toolbar {
        let field = Rect::new(
            toolbar.x + s(96.0),
            toolbar.y + s(6.0),
            toolbar.width.saturating_sub(s(192.0)),
            toolbar.height.saturating_sub(s(12.0)),
        );
        canvas.round_rect(field, field.height / 2, FIELD);
    }

    let content = frame.content;
    if content.x == 0 && content.y == 0 {
        canvas.round_rect(content, 0, PAGE);
    } else {
        canvas.round_rect(content, radius, PAGE_EDGE);
        let inset = Rect::new(
            content.x + 1,
            content.y + 1,
            content.width.saturating_sub(2),
            content.height.saturating_sub(2),
        );
        canvas.round_rect(inset, radius.saturating_sub(1), PAGE);
    }
}

struct Canvas<'a> {
    buf: &'a mut [u32],
    width: u32,
    height: u32,
}

impl Canvas<'_> {
    fn round_rect(&mut self, rect: Rect, radius: u32, color: u32) {
        if rect.is_empty() {
            return;
        }
        let r = radius.min(rect.width / 2).min(rect.height / 2) as i64;
        let (x0, y0) = (rect.x as i64, rect.y as i64);
        let (x1, y1) = (
            rect.right().min(self.width) as i64,
            rect.bottom().min(self.height) as i64,
        );
        for y in y0..y1 {
            let row = (y as u32 * self.width) as usize;
            for x in x0..x1 {
                let dx = (x0 + r - x).max(x - (rect.right() as i64 - 1 - r)).max(0);
                let dy = (y0 + r - y).max(y - (rect.bottom() as i64 - 1 - r)).max(0);
                if dx * dx + dy * dy <= r * r {
                    self.buf[row + x as usize] = color;
                }
            }
        }
    }
}
