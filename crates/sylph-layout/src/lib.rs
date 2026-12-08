//! Splits a browser window into chrome and content for each supported layout.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// Vertical tabs on the left, like Zen or Arc.
    #[default]
    SidebarLeft,
    /// Vertical tabs on the right.
    SidebarRight,
    /// A tab strip and toolbar across the top, like Chrome.
    TopBar,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::SidebarLeft, Layout::SidebarRight, Layout::TopBar];

    pub fn next(self) -> Layout {
        match self {
            Layout::SidebarLeft => Layout::SidebarRight,
            Layout::SidebarRight => Layout::TopBar,
            Layout::TopBar => Layout::SidebarLeft,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::SidebarLeft => "sidebar-left",
            Layout::SidebarRight => "sidebar-right",
            Layout::TopBar => "top-bar",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> u32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> u32 {
        self.y + self.height
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Sizes in logical pixels; [`Metrics::scaled`] converts them for the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub sidebar_width: f64,
    pub tab_strip_height: f64,
    pub toolbar_height: f64,
    pub gap: f64,
    pub corner_radius: f64,
}

impl Default for Metrics {
    fn default() -> Metrics {
        Metrics {
            sidebar_width: 248.0,
            tab_strip_height: 40.0,
            toolbar_height: 44.0,
            gap: 8.0,
            corner_radius: 10.0,
        }
    }
}

impl Metrics {
    pub fn scaled(&self, scale: f64) -> Metrics {
        Metrics {
            sidebar_width: self.sidebar_width * scale,
            tab_strip_height: self.tab_strip_height * scale,
            toolbar_height: self.toolbar_height * scale,
            gap: self.gap * scale,
            corner_radius: self.corner_radius * scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub sidebar: Option<Rect>,
    pub tab_strip: Option<Rect>,
    pub toolbar: Option<Rect>,
    pub content: Rect,
}

/// Lays out a `width` x `height` window. In compact mode the sidebar is hidden
/// and the page gets the whole window, the way Zen's compact mode works.
pub fn arrange(layout: Layout, compact: bool, width: u32, height: u32, metrics: &Metrics) -> Frame {
    let px = |v: f64| v.round().max(0.0) as u32;
    let gap = px(metrics.gap).min(width / 4).min(height / 4);

    if compact && layout != Layout::TopBar {
        return Frame {
            sidebar: None,
            tab_strip: None,
            toolbar: None,
            content: Rect::new(0, 0, width, height),
        };
    }

    match layout {
        Layout::SidebarLeft | Layout::SidebarRight => {
            let sidebar_width = px(metrics.sidebar_width).min(width / 2);
            let content_width = width.saturating_sub(sidebar_width + gap);
            let content_height = height.saturating_sub(2 * gap);
            let (sidebar_x, content_x) = if layout == Layout::SidebarLeft {
                (0, sidebar_width)
            } else {
                (content_width + gap, gap)
            };
            Frame {
                sidebar: Some(Rect::new(sidebar_x, 0, sidebar_width, height)),
                tab_strip: None,
                toolbar: None,
                content: Rect::new(content_x, gap, content_width, content_height),
            }
        }
        Layout::TopBar => {
            let strip = if compact {
                0
            } else {
                px(metrics.tab_strip_height)
            };
            let toolbar = px(metrics.toolbar_height);
            let chrome = (strip + toolbar).min(height / 2);
            let strip = strip.min(chrome);
            Frame {
                sidebar: None,
                tab_strip: (strip > 0).then(|| Rect::new(0, 0, width, strip)),
                toolbar: Some(Rect::new(0, strip, width, chrome - strip)),
                content: Rect::new(
                    gap,
                    chrome,
                    width.saturating_sub(2 * gap),
                    height.saturating_sub(chrome + gap),
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn next_cycles_through_all_layouts() {
        let mut layout = Layout::default();
        for _ in 0..Layout::ALL.len() {
            layout = layout.next();
        }
        assert_eq!(layout, Layout::default());
    }

    #[test]
    fn sidebar_and_content_never_overlap() {
        for layout in [Layout::SidebarLeft, Layout::SidebarRight] {
            let frame = arrange(layout, false, 1280, 800, &Metrics::default());
            let sidebar = frame.sidebar.unwrap();
            assert!(!overlaps(sidebar, frame.content), "{layout:?}");
            assert!(frame.content.right() <= 1280);
        }
    }

    #[test]
    fn sidebar_side_follows_layout() {
        let m = Metrics::default();
        let left = arrange(Layout::SidebarLeft, false, 1280, 800, &m);
        let right = arrange(Layout::SidebarRight, false, 1280, 800, &m);
        assert_eq!(left.sidebar.unwrap().x, 0);
        assert_eq!(right.sidebar.unwrap().right(), 1280);
        assert_eq!(left.content.width, right.content.width);
    }

    #[test]
    fn top_bar_stacks_strip_toolbar_content() {
        let frame = arrange(Layout::TopBar, false, 1280, 800, &Metrics::default());
        let strip = frame.tab_strip.unwrap();
        let toolbar = frame.toolbar.unwrap();
        assert_eq!(strip.bottom(), toolbar.y);
        assert_eq!(toolbar.bottom(), frame.content.y);
        assert!(frame.sidebar.is_none());
    }

    #[test]
    fn compact_gives_page_the_whole_window() {
        let frame = arrange(Layout::SidebarRight, true, 1280, 800, &Metrics::default());
        assert_eq!(frame.content, Rect::new(0, 0, 1280, 800));
        assert!(frame.sidebar.is_none());
    }

    #[test]
    fn tiny_windows_do_not_underflow() {
        for layout in Layout::ALL {
            for (w, h) in [(0, 0), (1, 1), (10, 5), (300, 40)] {
                let frame = arrange(layout, false, w, h, &Metrics::default());
                assert!(frame.content.right() <= w.max(frame.content.x));
                assert!(frame.content.bottom() <= h.max(frame.content.y));
            }
        }
    }

    #[test]
    fn metrics_scale_with_display() {
        let m = Metrics::default().scaled(2.0);
        let frame = arrange(Layout::SidebarLeft, false, 2560, 1600, &m);
        assert_eq!(frame.sidebar.unwrap().width, 496);
    }
}
