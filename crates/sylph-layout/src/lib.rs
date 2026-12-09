//! Splits a browser window into toolbars and page content.
//!
//! Toolbars sit on any window edge and can be combined freely, e.g. a tab
//! sidebar on the left plus an address bar on top. [`Preset`] provides the
//! starting points offered during setup.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn is_vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    WindowControls,
    SidebarToggle,
    Navigation,
    Address,
    Tabs,
    Essentials,
    Workspaces,
    Extensions,
    Downloads,
    Spacer,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub edge: Edge,
    /// Width for side bars, height for top and bottom bars, in logical pixels.
    pub size: f64,
    pub items: Vec<Item>,
}

impl Bar {
    pub fn new(edge: Edge, size: f64, items: impl Into<Vec<Item>>) -> Bar {
        Bar {
            edge,
            size,
            items: items.into(),
        }
    }

    pub fn has(&self, item: Item) -> bool {
        self.items.contains(&item)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }

    /// Window controls always sit at the window edge: far left on macOS,
    /// far right everywhere else.
    pub fn controls_edge(self) -> Edge {
        match self {
            Platform::MacOs => Edge::Left,
            Platform::Windows | Platform::Linux => Edge::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Tabs in a sidebar, address field in a bar on top.
    #[default]
    Breeze,
    /// Everything in one sidebar.
    Drift,
    /// Tab strip and address bar across the top.
    Classic,
    /// Only the address bar.
    Calm,
    /// Breeze with the sidebar on the right.
    Mirror,
    /// Tabs on the left, address on top, extensions and downloads at the bottom.
    Layers,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::Breeze,
        Preset::Drift,
        Preset::Classic,
        Preset::Calm,
        Preset::Mirror,
        Preset::Layers,
    ];

    pub fn next(self) -> Preset {
        let i = Preset::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Preset::ALL[(i + 1) % Preset::ALL.len()]
    }

    /// The preset with this name, ignoring case.
    pub fn from_name(name: &str) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(name))
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Breeze => "Breeze",
            Preset::Drift => "Drift",
            Preset::Classic => "Classic",
            Preset::Calm => "Calm",
            Preset::Mirror => "Mirror",
            Preset::Layers => "Layers",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Preset::Breeze => "Tabs on the side, address on top",
            Preset::Drift => "Everything in the sidebar",
            Preset::Classic => "Tabs and address across the top",
            Preset::Calm => "Just the address bar",
            Preset::Mirror => "Sidebar on the right",
            Preset::Layers => "Bars on three edges",
        }
    }

    pub fn toolbars(self, platform: Platform) -> Toolbars {
        use Item::*;
        let bars = match self {
            Preset::Breeze => vec![
                Bar::new(Edge::Left, 248.0, [Essentials, Tabs, Workspaces]),
                Bar::new(
                    Edge::Top,
                    44.0,
                    [SidebarToggle, Navigation, Address, Extensions, Downloads],
                ),
            ],
            Preset::Drift => vec![Bar::new(
                Edge::Left,
                248.0,
                [
                    Navigation, Address, Essentials, Tabs, Workspaces, Extensions,
                ],
            )],
            Preset::Classic => vec![
                Bar::new(Edge::Top, 40.0, [Tabs]),
                Bar::new(
                    Edge::Top,
                    44.0,
                    [Navigation, Address, Extensions, Downloads],
                ),
            ],
            Preset::Calm => vec![Bar::new(Edge::Top, 40.0, [Navigation, Address])],
            Preset::Mirror => vec![
                Bar::new(Edge::Right, 248.0, [Essentials, Tabs, Workspaces]),
                Bar::new(
                    Edge::Top,
                    44.0,
                    [Navigation, Address, Extensions, Downloads, SidebarToggle],
                ),
            ],
            Preset::Layers => vec![
                Bar::new(Edge::Left, 248.0, [Essentials, Tabs, Workspaces]),
                Bar::new(Edge::Top, 44.0, [SidebarToggle, Navigation, Address]),
                Bar::new(Edge::Bottom, 32.0, [Spacer, Extensions, Downloads]),
            ],
        };
        let mut toolbars = Toolbars { bars };
        toolbars.place_window_controls(platform);
        toolbars
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toolbars {
    pub bars: Vec<Bar>,
}

impl Toolbars {
    /// Puts the window controls at the platform's edge of the topmost bar that
    /// reaches that edge, and removes them from everywhere else.
    pub fn place_window_controls(&mut self, platform: Platform) {
        for bar in &mut self.bars {
            bar.items.retain(|i| *i != Item::WindowControls);
        }
        let edge = platform.controls_edge();
        let host = self
            .bars
            .iter()
            .position(|b| b.edge == Edge::Top)
            .or_else(|| self.bars.iter().position(|b| b.edge == edge))
            .or_else(|| (!self.bars.is_empty()).then_some(0));
        if let Some(i) = host {
            let items = &mut self.bars[i].items;
            match edge {
                Edge::Left => items.insert(0, Item::WindowControls),
                _ => items.push(Item::WindowControls),
            }
        }
    }

    /// Moves `item` into bar `to` at `index`, taking it out of whichever bar held it.
    pub fn move_item(&mut self, item: Item, to: usize, index: usize) -> bool {
        if to >= self.bars.len() || item == Item::WindowControls {
            return false;
        }
        for bar in &mut self.bars {
            bar.items.retain(|i| *i != item);
        }
        let items = &mut self.bars[to].items;
        items.insert(index.min(items.len()), item);
        true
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub scale: f64,
    pub gap: f64,
    pub corner_radius: f64,
}

impl Default for Metrics {
    fn default() -> Metrics {
        Metrics {
            scale: 1.0,
            gap: 8.0,
            corner_radius: 10.0,
        }
    }
}

impl Metrics {
    pub fn scaled(&self, scale: f64) -> Metrics {
        Metrics {
            scale: self.scale * scale,
            gap: self.gap * scale,
            corner_radius: self.corner_radius * scale,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedBar {
    pub index: usize,
    pub edge: Edge,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub bars: Vec<PlacedBar>,
    pub content: Rect,
}

/// Lays out a `width` x `height` window. Side bars take the full height,
/// top and bottom bars span the space between them and stack in order.
/// Compact mode hides every bar and gives the page the whole window; see
/// [`peek`] for bringing a bar back over it.
pub fn arrange(
    toolbars: &Toolbars,
    compact: bool,
    width: u32,
    height: u32,
    metrics: &Metrics,
) -> Frame {
    arrange_bars(toolbars, |_| !compact, width, height, metrics)
}

/// The bars on `edge`, laid out alone over the whole window. In compact mode
/// they slide in over the page while the pointer is at that edge.
pub fn peek(
    toolbars: &Toolbars,
    edge: Edge,
    width: u32,
    height: u32,
    metrics: &Metrics,
) -> Vec<PlacedBar> {
    arrange_bars(toolbars, |b| b.edge == edge, width, height, metrics).bars
}

/// The edge a pointer at (`x`, `y`) touches, within `reach` pixels, if any
/// bar lives on it. Side edges win in the corners.
pub fn edge_at(
    toolbars: &Toolbars,
    x: f64,
    y: f64,
    width: u32,
    height: u32,
    reach: f64,
) -> Option<Edge> {
    let has = |e: Edge| toolbars.bars.iter().any(|b| b.edge == e);
    let (w, h) = (width as f64, height as f64);
    let inside = x >= 0.0 && y >= 0.0 && x < w && y < h;
    [
        (Edge::Left, x < reach),
        (Edge::Right, x >= w - reach),
        (Edge::Top, y < reach),
        (Edge::Bottom, y >= h - reach),
    ]
    .into_iter()
    .find(|&(e, near)| inside && near && has(e))
    .map(|(e, _)| e)
}

fn arrange_bars(
    toolbars: &Toolbars,
    keep: impl Fn(&Bar) -> bool,
    width: u32,
    height: u32,
    metrics: &Metrics,
) -> Frame {
    let px = |v: f64| (v * metrics.scale).round().max(0.0) as u32;
    let (mut left, mut right, mut top, mut bottom) = (0u32, width, 0u32, height);
    let mut placed = Vec::new();

    let visible = toolbars.bars.iter().enumerate().filter(|(_, b)| keep(b));

    let (side, flat): (Vec<_>, Vec<_>) = visible.partition(|(_, b)| b.edge.is_vertical());
    for (index, bar) in side.into_iter().chain(flat) {
        let free_w = right - left;
        let free_h = bottom - top;
        let rect = match bar.edge {
            Edge::Left => {
                let w = px(bar.size).min(free_w / 2);
                left += w;
                Rect::new(left - w, top, w, free_h)
            }
            Edge::Right => {
                let w = px(bar.size).min(free_w / 2);
                right -= w;
                Rect::new(right, top, w, free_h)
            }
            Edge::Top => {
                let h = px(bar.size).min(free_h / 2);
                top += h;
                Rect::new(left, top - h, free_w, h)
            }
            Edge::Bottom => {
                let h = px(bar.size).min(free_h / 2);
                bottom -= h;
                Rect::new(left, bottom, free_w, h)
            }
        };
        placed.push(PlacedBar {
            index,
            edge: bar.edge,
            rect,
        });
    }

    let content = if placed.is_empty() {
        Rect::new(0, 0, width, height)
    } else {
        let gap = px(metrics.gap / metrics.scale.max(f64::EPSILON))
            .min((right - left) / 4)
            .min((bottom - top) / 4);
        let edge_gap = |touching: bool| if touching { 0 } else { gap };
        let has = |e: Edge| placed.iter().any(|b| b.edge == e);
        let l = left + edge_gap(has(Edge::Left));
        let r = right - edge_gap(has(Edge::Right));
        let t = top + edge_gap(has(Edge::Top));
        let b = bottom - gap;
        Rect::new(l, t, r.saturating_sub(l), b.saturating_sub(t))
    };

    Frame {
        bars: placed,
        content,
    }
}

/// Splits `content` into side-by-side panes, `gap` apart. `sizes` are each
/// pane's share of the width; they need not add up to one. The last pane takes
/// whatever rounding leaves over, so the panes always fill `content` exactly.
pub fn panes(content: Rect, sizes: &[f32], gap: u32) -> Vec<Rect> {
    let n = sizes.len() as u32;
    if n < 2 {
        return vec![content];
    }
    let total: f64 = sizes.iter().map(|&s| s.max(0.0) as f64).sum();
    let free = content.width.saturating_sub(gap * (n - 1));
    let mut rects = Vec::with_capacity(sizes.len());
    let mut share = 0.0;
    let mut x = 0;
    for (i, &size) in sizes.iter().enumerate() {
        let end = if i + 1 == sizes.len() {
            free
        } else {
            share += if total > 0.0 {
                size.max(0.0) as f64 / total
            } else {
                1.0 / n as f64
            };
            ((free as f64 * share).round() as u32).clamp(x, free)
        };
        let left = content.x + x + gap * i as u32;
        rects.push(Rect::new(left, content.y, end - x, content.height));
        x = end;
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    fn frame(preset: Preset) -> Frame {
        arrange(
            &preset.toolbars(Platform::Windows),
            false,
            1280,
            800,
            &Metrics::default(),
        )
    }

    #[test]
    fn presets_are_found_by_name() {
        assert_eq!(Preset::from_name("mirror"), Some(Preset::Mirror));
        assert_eq!(Preset::from_name("CALM"), Some(Preset::Calm));
        assert_eq!(Preset::from_name("nope"), None);
    }

    #[test]
    fn next_cycles_through_all_presets() {
        let mut p = Preset::default();
        for _ in 0..Preset::ALL.len() {
            p = p.next();
        }
        assert_eq!(p, Preset::default());
    }

    #[test]
    fn bars_and_content_never_overlap() {
        for preset in Preset::ALL {
            let f = frame(preset);
            for bar in &f.bars {
                assert!(!overlaps(bar.rect, f.content), "{preset:?} {bar:?}");
                for other in &f.bars {
                    if other != bar {
                        assert!(!overlaps(bar.rect, other.rect), "{preset:?}");
                    }
                }
            }
            assert!(f.content.right() <= 1280 && f.content.bottom() <= 800);
        }
    }

    #[test]
    fn sidebar_with_search_puts_top_bar_beside_sidebar() {
        let f = frame(Preset::Breeze);
        let side = &f.bars.iter().find(|b| b.edge == Edge::Left).unwrap().rect;
        let top = &f.bars.iter().find(|b| b.edge == Edge::Top).unwrap().rect;
        assert_eq!(side.height, 800);
        assert_eq!(top.x, side.right());
        assert_eq!(top.right(), 1280);
        assert_eq!(f.content.y, top.bottom());
    }

    #[test]
    fn classic_stacks_two_top_bars() {
        let f = frame(Preset::Classic);
        assert_eq!(f.bars[0].rect.bottom(), f.bars[1].rect.y);
        assert_eq!(f.content.y, f.bars[1].rect.bottom());
    }

    #[test]
    fn layers_uses_three_edges() {
        let f = frame(Preset::Layers);
        let bottom = f.bars.iter().find(|b| b.edge == Edge::Bottom).unwrap();
        let side = f.bars.iter().find(|b| b.edge == Edge::Left).unwrap();
        assert_eq!(bottom.rect.bottom(), 800);
        assert_eq!(bottom.rect.x, side.rect.right());
        assert!(f.content.bottom() <= bottom.rect.y);
    }

    #[test]
    fn right_handed_sidebar_is_on_the_right() {
        let f = frame(Preset::Mirror);
        let side = f.bars.iter().find(|b| b.edge == Edge::Right).unwrap();
        assert_eq!(side.rect.right(), 1280);
    }

    #[test]
    fn window_controls_follow_the_platform() {
        let win = Preset::Breeze.toolbars(Platform::Windows);
        let mac = Preset::Breeze.toolbars(Platform::MacOs);
        let top = |t: &Toolbars| t.bars.iter().find(|b| b.edge == Edge::Top).unwrap().clone();
        assert_eq!(top(&win).items.last(), Some(&Item::WindowControls));
        assert_eq!(top(&mac).items.first(), Some(&Item::WindowControls));
        let count = |t: &Toolbars| {
            t.bars
                .iter()
                .flat_map(|b| &b.items)
                .filter(|i| **i == Item::WindowControls)
                .count()
        };
        assert_eq!(count(&win), 1);
        assert_eq!(count(&mac), 1);
    }

    #[test]
    fn sidebar_only_hosts_controls_in_the_sidebar() {
        let mac = Preset::Drift.toolbars(Platform::MacOs);
        assert_eq!(mac.bars[0].items[0], Item::WindowControls);
    }

    #[test]
    fn items_move_between_bars() {
        let mut t = Preset::Breeze.toolbars(Platform::Windows);
        assert!(t.move_item(Item::Address, 0, 0));
        assert_eq!(t.bars[0].items[0], Item::Address);
        assert!(!t.bars[1].has(Item::Address));
        assert!(!t.move_item(Item::WindowControls, 0, 0));
        assert!(!t.move_item(Item::Tabs, 9, 0));
    }

    #[test]
    fn compact_gives_the_page_the_whole_window() {
        let t = Preset::Breeze.toolbars(Platform::Windows);
        let f = arrange(&t, true, 1280, 800, &Metrics::default());
        assert!(f.bars.is_empty());
        assert_eq!(f.content, Rect::new(0, 0, 1280, 800));
    }

    #[test]
    fn peeking_lays_out_one_edge_alone() {
        let t = Preset::Breeze.toolbars(Platform::Windows);
        let left = peek(&t, Edge::Left, 1280, 800, &Metrics::default());
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].index, 0);
        assert_eq!(left[0].rect, Rect::new(0, 0, 248, 800));
        let top = peek(&t, Edge::Top, 1280, 800, &Metrics::default());
        assert_eq!(top[0].index, 1);
        assert_eq!(top[0].rect, Rect::new(0, 0, 1280, 44));
        assert!(peek(&t, Edge::Bottom, 1280, 800, &Metrics::default()).is_empty());
    }

    #[test]
    fn edges_with_bars_can_be_touched() {
        let t = Preset::Breeze.toolbars(Platform::Windows);
        let at = |x, y| edge_at(&t, x, y, 1280, 800, 4.0);
        assert_eq!(at(2.0, 400.0), Some(Edge::Left));
        assert_eq!(at(600.0, 1.0), Some(Edge::Top));
        assert_eq!(at(1.0, 1.0), Some(Edge::Left));
        assert_eq!(at(1279.0, 400.0), None);
        assert_eq!(at(600.0, 799.0), None);
        assert_eq!(at(600.0, 400.0), None);
        assert_eq!(at(-3.0, 400.0), None);
    }

    #[test]
    fn no_bars_gives_page_the_whole_window() {
        let f = arrange(&Toolbars::default(), false, 1280, 800, &Metrics::default());
        assert_eq!(f.content, Rect::new(0, 0, 1280, 800));
    }

    #[test]
    fn tiny_windows_do_not_underflow() {
        for preset in Preset::ALL {
            for (w, h) in [(0, 0), (1, 1), (10, 5), (300, 40)] {
                let t = preset.toolbars(Platform::Linux);
                let f = arrange(&t, false, w, h, &Metrics::default());
                assert!(f.content.right() <= w.max(f.content.x));
                assert!(f.content.bottom() <= h.max(f.content.y));
            }
        }
    }

    #[test]
    fn metrics_scale_with_display() {
        let t = Preset::Drift.toolbars(Platform::Windows);
        let f = arrange(&t, false, 2560, 1600, &Metrics::default().scaled(2.0));
        assert_eq!(f.bars[0].rect.width, 496);
    }

    #[test]
    fn panes_fill_the_content_area() {
        let content = Rect::new(100, 50, 1001, 600);
        assert_eq!(panes(content, &[1.0], 8), [content]);
        let two = panes(content, &[1.0, 1.0], 8);
        assert_eq!(two[0], Rect::new(100, 50, 497, 600));
        assert_eq!(two[1], Rect::new(605, 50, 496, 600));
        let three = panes(content, &[0.5, 0.25, 0.25], 10);
        assert_eq!(three.last().unwrap().right(), content.right());
        assert_eq!(three[0].width, 491);
        assert_eq!(three[1].x, three[0].right() + 10);
        let squeezed = panes(Rect::new(0, 0, 10, 10), &[1.0, 1.0, 1.0], 8);
        assert!(squeezed.iter().all(|r| r.width == 0));
    }
}
