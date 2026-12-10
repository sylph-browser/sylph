#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chrome;
mod engine;
mod favicon;
mod pages;
mod ui;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};

use euclid::Scale;
use servo::protocol_handler::ProtocolRegistry;
use servo::{
    CreateNewWebViewRequest, DevicePoint, EventLoopWaker, InputEvent, LoadStatus, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NavigationRequest,
    OffscreenRenderingContext, RenderingContext, Servo, ServoBuilder, WebView, WebViewBuilder,
    WebViewDelegate, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use sylph_layout::{
    Edge, Frame, Metrics, PlacedBar, Platform, Preset, Rect, Toolbars, arrange, edge_at, panes,
    peek,
};
use sylph_settings::import::{self, Source};
use sylph_settings::{HISTORY_LIMIT, Settings, Store, Theme, Visit};
use sylph_tabs::{Place, Strip};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use engine::{Wake, Waker};
use ui::{Command, ShellState, TabInfo};

const HOME: &str = "https://servo.org";
const NEW_TAB: &str = "sylph://newtab/";

/// How close to an edge, in logical pixels, the pointer must come for a hidden
/// bar to slide in, and how far past the bar it may wander before it hides.
const PEEK_REACH: f64 = 6.0;
const PEEK_MARGIN: f64 = 24.0;

/// Where keyboard input goes: the shell, or the active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Shell,
    Page,
}

/// Where pointer input goes: the shell, or one of the tabs on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Shell,
    Pane(u64),
}

/// One tab: its own webview, drawn into its own offscreen context.
struct Tab {
    id: u64,
    webview: WebView,
    context: Rc<OffscreenRenderingContext>,
    title: String,
    /// PNG data URL of the page icon, once the page has one.
    favicon: Option<String>,
    loading: bool,
    crashed: Option<String>,
}

struct Browser {
    window: Window,
    servo: Servo,
    window_context: Rc<WindowRenderingContext>,
    shell_context: Rc<OffscreenRenderingContext>,
    shell: RefCell<Option<WebView>>,
    tabs: RefCell<Vec<Tab>>,
    strip: RefCell<Strip>,
    active: Cell<usize>,
    next_tab: Cell<u64>,
    quit: Cell<bool>,
    commands: Receiver<Command>,
    shell_ready: Cell<bool>,
    preset: Cell<Preset>,
    toolbars: RefCell<Toolbars>,
    compact: Cell<bool>,
    /// In compact mode, the edge whose bars are shown over the page.
    peek: Cell<Option<Edge>>,
    /// Whether a text field in the shell has focus, which keeps a peek open.
    text_focus: Cell<bool>,
    /// Where the open command bar is drawn over the page, in device pixels.
    command_bar: Cell<Option<Rect>>,
    store: Rc<Store>,
    settings: RefCell<Settings>,
    /// Visited pages, newest first.
    history: RefCell<Vec<Visit>>,
    /// While the first-run setup is open, the browsers history can be imported from.
    setup: RefCell<Option<Vec<Source>>>,
    /// What internal pages show, shared with the protocol handler.
    pages: Arc<pages::Shared>,
    /// For work done on other threads to report back.
    sender: Sender<Command>,
    waker: Waker,
    /// The colour scheme last told to the webviews.
    told_dark: Cell<Option<bool>>,
    modifiers: Cell<ModifiersState>,
    pointer: Cell<PhysicalPosition<f64>>,
    keyboard: Cell<Target>,
    hovered: Cell<Hit>,
    /// The webview a mouse button went down on; it gets the pointer until release.
    grab: Cell<Option<Hit>>,
    /// The tabs currently shown, left to right.
    shown: RefCell<Vec<u64>>,
}

impl Browser {
    fn frame(&self) -> Frame {
        let size = self.window.inner_size();
        let metrics = Metrics::default().scaled(self.window.scale_factor());
        arrange(
            &self.toolbars.borrow(),
            self.compact.get(),
            size.width,
            size.height,
            &metrics,
        )
    }

    /// The bars shown over the page in compact mode, if any.
    fn peek_bars(&self) -> Vec<PlacedBar> {
        let Some(edge) = self.peek.get().filter(|_| self.compact.get()) else {
            return Vec::new();
        };
        let size = self.window.inner_size();
        let metrics = Metrics::default().scaled(self.window.scale_factor());
        peek(
            &self.toolbars.borrow(),
            edge,
            size.width,
            size.height,
            &metrics,
        )
    }

    fn peek_rects(&self) -> Vec<Rect> {
        self.peek_bars().into_iter().map(|b| b.rect).collect()
    }

    /// Parts of the shell drawn over the page: peeking bars and the command bar.
    fn overlay_rects(&self) -> Vec<Rect> {
        let mut rects = self.peek_rects();
        rects.extend(self.command_bar.get());
        rects
    }

    fn set_peek(&self, edge: Option<Edge>) {
        if self.peek.replace(edge) != edge {
            self.push_state();
            self.window.request_redraw();
        }
    }

    /// In compact mode, slides bars in when the pointer reaches their edge and
    /// out once it has left them, unless something is being typed into the
    /// shell or a mouse button is held on it.
    fn update_peek(&self) {
        if !self.compact.get() {
            self.set_peek(None);
            return;
        }
        let p = self.pointer.get();
        let scale = self.window.scale_factor();
        if self.peek.get().is_none() {
            let size = self.window.inner_size();
            let reach = PEEK_REACH * scale;
            let edge = edge_at(
                &self.toolbars.borrow(),
                p.x,
                p.y,
                size.width,
                size.height,
                reach,
            );
            if edge.is_some() {
                self.set_peek(edge);
            }
            return;
        }
        let margin = PEEK_MARGIN * scale;
        let near = self.peek_rects().iter().any(|r| {
            p.x >= r.x as f64 - margin
                && p.x < r.right() as f64 + margin
                && p.y >= r.y as f64 - margin
                && p.y < r.bottom() as f64 + margin
        });
        let typing = self.text_focus.get() && self.keyboard.get() == Target::Shell;
        let held = typing || self.grab.get() == Some(Hit::Shell);
        if !near && !held {
            self.set_peek(None);
        }
    }

    fn content_size(&self) -> PhysicalSize<u32> {
        let content = self.frame().content;
        PhysicalSize::new(content.width.max(1), content.height.max(1))
    }

    fn scale<Src, Dst>(&self) -> Scale<f32, Src, Dst> {
        Scale::new(self.window.scale_factor() as f32)
    }

    fn shell(&self) -> Option<WebView> {
        self.shell.borrow().clone()
    }

    /// The active tab's webview.
    fn page(&self) -> Option<WebView> {
        self.tabs
            .borrow()
            .get(self.active.get())
            .map(|t| t.webview.clone())
    }

    fn page_crashed(&self) -> bool {
        self.tabs
            .borrow()
            .get(self.active.get())
            .is_some_and(|t| t.crashed.is_some())
    }

    fn tab_index(&self, webview: &WebView) -> Option<usize> {
        let id = webview.id();
        self.tabs.borrow().iter().position(|t| t.webview.id() == id)
    }

    fn index_of_id(&self, id: u64) -> Option<usize> {
        self.tabs.borrow().iter().position(|t| t.id == id)
    }

    fn is_shell(&self, webview: &WebView) -> bool {
        self.shell().is_some_and(|s| s.id() == webview.id())
    }

    fn is_active(&self, webview: &WebView) -> bool {
        self.tab_index(webview) == Some(self.active.get())
    }

    fn hit_of(&self, webview: &WebView) -> Option<Hit> {
        if self.is_shell(webview) {
            return Some(Hit::Shell);
        }
        let id = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.webview.id() == webview.id())?
            .id;
        self.shown.borrow().contains(&id).then_some(Hit::Pane(id))
    }

    fn webview_of(&self, hit: Hit) -> Option<WebView> {
        match hit {
            Hit::Shell => self.shell(),
            Hit::Pane(id) => self
                .tabs
                .borrow()
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.webview.clone()),
        }
    }

    /// The tabs that belong on screen and where: the active tab's split, or the
    /// active tab alone.
    /// The tabs on screen and where. None while the setup covers the window.
    fn panes(&self) -> Vec<(u64, Rect)> {
        if self.setup.borrow().is_some() {
            return Vec::new();
        }
        let Some(active) = self.active_id() else {
            return Vec::new();
        };
        let content = self.frame().content;
        match self.strip.borrow().split_of(active) {
            Some(split) => {
                let gap = Metrics::default().scaled(self.window.scale_factor()).gap;
                split
                    .tabs
                    .iter()
                    .copied()
                    .zip(panes(content, &split.sizes, gap.round() as u32))
                    .collect()
            }
            None => vec![(active, content)],
        }
    }

    /// Shows the tabs that belong on screen at their size and hides the others.
    fn show_panes(&self) {
        let panes = self.panes();
        let ids: Vec<u64> = panes.iter().map(|&(id, _)| id).collect();
        let old = self.shown.replace(ids.clone());
        let active = self.active_id();
        let page_focused = self.keyboard.get() == Target::Page;
        for id in old.into_iter().filter(|id| !ids.contains(id)) {
            if let Some(webview) = self.webview_of(Hit::Pane(id)) {
                webview.set_focused(false);
                webview.hide();
            }
        }
        for (id, rect) in panes {
            if let Some(webview) = self.webview_of(Hit::Pane(id)) {
                webview.show();
                webview.resize(PhysicalSize::new(rect.width.max(1), rect.height.max(1)));
                webview.set_focused(page_focused && Some(id) == active);
            }
        }
    }

    fn webview(&self, target: Target) -> Option<WebView> {
        match target {
            Target::Shell => self.shell(),
            Target::Page => self.page(),
        }
    }

    fn with_tab(&self, webview: &WebView, update: impl FnOnce(&mut Tab)) {
        if let Some(index) = self.tab_index(webview)
            && let Some(tab) = self.tabs.borrow_mut().get_mut(index)
        {
            update(tab);
        }
    }

    fn relayout(&self) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.window_context.resize(size);
        if let Some(shell) = self.shell() {
            shell.resize(size);
        }
        self.show_panes();
        self.push_state();
        self.window.request_redraw();
    }

    fn redraw(&self) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if let Some(shell) = self.shell() {
            shell.paint();
        }
        // A crashed tab is not drawn, so the shell's crash panel under it shows through.
        let pages: Vec<_> = {
            let tabs = self.tabs.borrow();
            self.panes()
                .into_iter()
                .filter_map(|(id, rect)| {
                    let tab = tabs.iter().find(|t| t.id == id && t.crashed.is_none())?;
                    Some((tab.webview.clone(), tab.context.clone(), rect))
                })
                .collect()
        };
        for (webview, _, _) in &pages {
            webview.paint();
        }
        self.window_context.prepare_for_rendering();
        let gl = self.window_context.glow_gl_api();
        chrome::clear(&gl);
        let whole = Rect::new(0, 0, size.width, size.height);
        if let Some(blit) = self.shell_context.render_to_parent_callback() {
            blit(&gl, chrome::gl_rect(whole, size.height));
        }
        for (_, context, rect) in &pages {
            if let Some(blit) = context.render_to_parent_callback() {
                blit(&gl, chrome::gl_rect(*rect, size.height));
            }
        }
        let overlay = self.overlay_rects();
        if !overlay.is_empty() {
            chrome::overlay(
                &gl,
                &*self.shell_context,
                &*self.window_context,
                &overlay,
                size.height,
            );
        }
        self.window_context.present();
    }

    /// Sends the tabs, the active page's state and the toolbar layout to the shell.
    fn push_state(&self) {
        let (Some(shell), true) = (self.shell(), self.shell_ready.get()) else {
            return;
        };
        self.tell_theme(None);
        let script = {
            let tabs = self.tabs.borrow();
            let active = tabs.get(self.active.get());
            let page = active.map(|t| &t.webview);
            let url_of =
                |webview: &WebView| webview.url().map(|u| u.to_string()).unwrap_or_default();
            let url = page.map(url_of).unwrap_or_default();
            let strip = self.strip.borrow();
            let infos: Vec<TabInfo> = strip
                .order()
                .into_iter()
                .filter_map(|id| tabs.iter().find(|t| t.id == id))
                .map(|t| TabInfo {
                    id: t.id,
                    title: t.title.clone(),
                    favicon: t.favicon.clone(),
                    url: url_of(&t.webview),
                    loading: t.loading,
                    crashed: t.crashed.is_some(),
                    place: strip.place(t.id).unwrap_or(Place::Loose),
                    split: strip.split_of(t.id).map(|s| s.id),
                })
                .collect();
            let folders: Vec<_> = strip.visible_folders().into_iter().cloned().collect();
            let panes = self.panes();
            let setup = self.setup.borrow();
            let settings = self.settings.borrow();
            let mut frame = self.frame();
            frame.bars.extend(self.peek_bars());
            let toolbars = self.toolbars.borrow();
            let state = ShellState {
                url: &url,
                title: active.map_or("", |t| t.title.as_str()),
                loading: active.is_some_and(|t| t.loading),
                can_back: page.is_some_and(|p| p.can_go_back()),
                can_forward: page.is_some_and(|p| p.can_go_forward()),
                compact: self.compact.get(),
                crashed: active.and_then(|t| t.crashed.as_deref()),
                tabs: &infos,
                folders: &folders,
                workspaces: strip.workspaces(),
                workspace: strip.active_workspace(),
                active: active.map_or(0, |t| t.id),
                platform: match Platform::current() {
                    Platform::Windows => "windows",
                    Platform::MacOs => "macos",
                    Platform::Linux => "linux",
                },
                scale: self.window.scale_factor(),
                frame: &frame,
                toolbars: &toolbars,
                split: active.and_then(|t| strip.split_of(t.id)),
                panes: &panes,
                peek: self.peek.get().filter(|_| self.compact.get()),
                layout: self.preset.get(),
                theme: &settings.theme,
                themes: &settings.themes,
                dark: self.dark(),
                setup: setup.as_deref(),
            };
            format!("window.sylph && sylph.update({})", state.to_json())
        };
        shell.evaluate_javascript(script, |_| {});
    }

    fn update_window_title(&self) {
        let tabs = self.tabs.borrow();
        let title = tabs.get(self.active.get()).map_or("", |t| t.title.as_str());
        if title.is_empty() {
            self.window.set_title("sylph");
        } else {
            self.window.set_title(&format!("{title} - sylph"));
        }
    }

    fn run_in_shell(&self, script: &'static str) {
        if let Some(shell) = self.shell() {
            shell.evaluate_javascript(script, |_| {});
        }
    }

    fn focus(&self, target: Target) {
        if self.keyboard.replace(target) == target {
            return;
        }
        if let Some(shell) = self.shell() {
            shell.set_focused(target == Target::Shell);
        }
        if let Some(page) = self.page() {
            page.set_focused(target == Target::Page);
        }
        if target == Target::Page {
            self.run_in_shell("window.sylph && sylph.blur()");
        }
        self.update_peek();
    }

    /// Opens the command bar. With `new_tab`, what is picked opens in a new tab;
    /// otherwise it replaces the active page.
    fn open_command_bar(&self, new_tab: bool) {
        let script = {
            let url = self
                .page()
                .and_then(|p| p.url())
                .map(|u| u.to_string())
                .unwrap_or_default();
            let json = ui::command_bar_json(new_tab, &url, &self.history.borrow());
            format!("window.sylph && sylph.openCommandBar({json})")
        };
        self.focus(Target::Shell);
        if let Some(shell) = self.shell() {
            shell.evaluate_javascript(script, |_| {});
        }
    }

    /// Puts a tab's page at the top of the session history.
    fn remember(&self, webview: &WebView) {
        let Some(url) = webview
            .url()
            .filter(|u| matches!(u.scheme(), "http" | "https" | "file"))
        else {
            return;
        };
        let title = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.webview.id() == webview.id())
            .map(|t| t.title.clone());
        let Some(title) = title else { return };
        let url = url.to_string();
        let mut history = self.history.borrow_mut();
        if history
            .first()
            .is_some_and(|v| v.url == url && v.title == title)
        {
            return;
        }
        history.retain(|v| v.url != url);
        history.insert(0, Visit { url, title });
        history.truncate(HISTORY_LIMIT);
        self.store_history(&history);
    }

    fn store_history(&self, history: &[Visit]) {
        if let Err(e) = self.store.save_history(history) {
            eprintln!("sylph: save history: {e}");
        }
        self.pages.set_history(history);
    }

    /// Tells webviews whether to draw dark, so pages that follow
    /// `prefers-color-scheme` match the browser. Only `webview` when given,
    /// otherwise every webview if the scheme changed.
    fn tell_theme(&self, webview: Option<&WebView>) {
        let dark = self.dark();
        let theme = if dark {
            servo::Theme::Dark
        } else {
            servo::Theme::Light
        };
        if let Some(webview) = webview {
            webview.notify_theme_change(theme);
            return;
        }
        if self.told_dark.replace(Some(dark)) == Some(dark) {
            return;
        }
        for tab in self.tabs.borrow().iter() {
            tab.webview.notify_theme_change(theme);
        }
        if let Some(shell) = self.shell() {
            shell.notify_theme_change(theme);
        }
    }

    /// Looks into why a tab's page could not be reached, on another thread.
    fn diagnose(&self, webview: &WebView) {
        let (Some(tab), Some(url)) = (self.tab_index(webview), webview.url()) else {
            return;
        };
        let Some(tab) = self.tabs.borrow().get(tab).map(|t| t.id) else {
            return;
        };
        let Some(host) = url.host_str().map(str::to_owned) else {
            return;
        };
        let port = url.port_or_known_default().unwrap_or(443);
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let reach = pages::diagnose(&host, port);
            let _ = sender.send(Command::Diagnosed { tab, url, reach });
            waker.wake();
        });
    }

    /// Which webview is under the pointer, and the pointer in its coordinates.
    fn hit(&self) -> (Hit, DevicePoint) {
        let p = self.pointer.get();
        let over_bar = self.overlay_rects().iter().any(|r| {
            p.x >= r.x as f64
                && p.x < r.right() as f64
                && p.y >= r.y as f64
                && p.y < r.bottom() as f64
        });
        if over_bar {
            return (Hit::Shell, DevicePoint::new(p.x as f32, p.y as f32));
        }
        for (id, rect) in self.panes() {
            let (x, y) = (p.x - rect.x as f64, p.y - rect.y as f64);
            let inside = x >= 0.0 && y >= 0.0 && x < rect.width as f64 && y < rect.height as f64;
            let crashed = self
                .tabs
                .borrow()
                .iter()
                .any(|t| t.id == id && t.crashed.is_some());
            if inside && !crashed {
                return (Hit::Pane(id), DevicePoint::new(x as f32, y as f32));
            }
        }
        (Hit::Shell, DevicePoint::new(p.x as f32, p.y as f32))
    }

    /// Where pointer input goes: the webview holding the grab, even when the
    /// pointer has left it, otherwise the one under the pointer.
    fn pointer_target(&self) -> (Hit, DevicePoint) {
        let p = self.pointer.get();
        match self.grab.get() {
            Some(Hit::Shell) => (Hit::Shell, DevicePoint::new(p.x as f32, p.y as f32)),
            Some(Hit::Pane(id)) => match self.panes().into_iter().find(|&(t, _)| t == id) {
                Some((_, r)) => (
                    Hit::Pane(id),
                    DevicePoint::new((p.x - r.x as f64) as f32, (p.y - r.y as f64) as f32),
                ),
                None => self.hit(),
            },
            None => self.hit(),
        }
    }

    fn send(&self, target: Target, event: InputEvent) {
        if let Some(webview) = self.webview(target) {
            webview.notify_input_event(event);
        }
    }

    fn send_to(&self, hit: Hit, event: InputEvent) {
        if let Some(webview) = self.webview_of(hit) {
            webview.notify_input_event(event);
        }
    }

    fn apply_preset(&self, preset: Preset) {
        self.preset.set(preset);
        *self.toolbars.borrow_mut() = preset.toolbars(Platform::current());
        self.settings.borrow_mut().layout = preset.name().to_ascii_lowercase();
        self.save_settings();
        self.relayout();
    }

    /// Whether the shell is drawn dark: the theme setting, or the system's.
    fn dark(&self) -> bool {
        let system = self.window.theme() == Some(winit::window::Theme::Dark);
        self.settings.borrow().is_dark(system)
    }

    fn import(&self, source: Source) {
        let result = import::history(source).map(|visits| {
            let mut history = self.history.borrow_mut();
            let added = import::merge(&mut history, visits);
            self.store_history(&history);
            added
        });
        let json = match result {
            Ok(added) => format!(
                "{{\"from\":{},\"added\":{added}}}",
                ui::quote(source.name())
            ),
            Err(e) => format!(
                "{{\"from\":{},\"error\":{}}}",
                ui::quote(source.name()),
                ui::quote(&e)
            ),
        };
        if let Some(shell) = self.shell() {
            shell.evaluate_javascript(format!("window.sylph && sylph.imported({json})"), |_| {});
        }
    }

    fn save_settings(&self) {
        if let Err(e) = self.store.save_settings(&self.settings.borrow()) {
            eprintln!("sylph: save settings: {e}");
        }
    }

    fn new_context(&self) -> Rc<OffscreenRenderingContext> {
        Rc::new(self.window_context.offscreen_context(self.content_size()))
    }

    /// Every webview shares the browser as its delegate; the shell holds that handle.
    fn delegate(&self) -> Option<Rc<dyn WebViewDelegate>> {
        self.shell().map(|s| s.delegate())
    }

    fn open_tab(&self, url: Url) {
        let Some(delegate) = self.delegate() else {
            return;
        };
        let context = self.new_context();
        let webview = WebViewBuilder::new(&self.servo, context.clone())
            .url(url)
            .hidpi_scale_factor(self.scale())
            .delegate(delegate)
            .build();
        self.insert_tab(webview, context, None);
    }

    /// Adds a tab and switches to it. The strip decides where it shows up:
    /// next to its opener, or at the end of the loose tabs.
    fn insert_tab(
        &self,
        webview: WebView,
        context: Rc<OffscreenRenderingContext>,
        opener: Option<u64>,
    ) {
        let id = self.next_tab.get();
        self.next_tab.set(id + 1);
        webview.hide();
        self.tell_theme(Some(&webview));
        self.strip.borrow_mut().add(id, opener);
        let index = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.push(Tab {
                id,
                webview,
                context,
                title: String::new(),
                favicon: None,
                loading: true,
                crashed: None,
            });
            tabs.len() - 1
        };
        self.select(index);
    }

    fn active_id(&self) -> Option<u64> {
        self.tabs.borrow().get(self.active.get()).map(|t| t.id)
    }

    fn select_id(&self, id: u64) {
        if let Some(index) = self.index_of_id(id) {
            self.select(index);
        }
    }

    fn select(&self, index: usize) {
        {
            let tabs = self.tabs.borrow();
            let Some(new) = tabs.get(index) else { return };
            let mut strip = self.strip.borrow_mut();
            // A tab from another workspace brings its workspace along.
            if let Some(workspace) = strip
                .workspace_of(new.id)
                .filter(|_| !strip.is_visible(new.id))
            {
                strip.switch_workspace(workspace);
            }
            strip.focus(new.id);
        }
        self.active.set(index);
        self.show_panes();
        self.update_window_title();
        self.push_state();
        self.window.request_redraw();
    }

    fn close_tab(&self, index: usize) {
        let removed = {
            let mut tabs = self.tabs.borrow_mut();
            if index >= tabs.len() {
                return;
            }
            tabs.remove(index)
        };
        // The tab shown next is the one below the closed one in the sidebar,
        // or the one above it if it was the last.
        let next = {
            let mut strip = self.strip.borrow_mut();
            let order = strip.order();
            let at = order.iter().position(|&id| id == removed.id);
            strip.remove(removed.id);
            at.and_then(|at| {
                order
                    .get(at + 1)
                    .or_else(|| at.checked_sub(1).and_then(|before| order.get(before)))
                    .copied()
            })
        };
        // Dropping the last handle closes the webview in Servo.
        drop(removed);
        if self.tabs.borrow().is_empty() {
            self.quit.set(true);
            return;
        }
        let active = self.active.get();
        if index < active {
            self.active.set(active - 1);
            self.show_panes();
            self.push_state();
            self.window.request_redraw();
        } else if index == active {
            // The closed tab is gone, so there is nothing to hide in select().
            self.active.set(usize::MAX);
            // The last tab of a workspace makes way for a new one.
            match next {
                Some(id) => self.select_id(id),
                None => self.new_tab(),
            }
        } else {
            self.show_panes();
            self.push_state();
            self.window.request_redraw();
        }
    }

    fn cycle_tabs(&self, step: isize) {
        let order = self.strip.borrow().order();
        let len = order.len() as isize;
        let Some(at) = self
            .active_id()
            .and_then(|id| order.iter().position(|&o| o == id))
        else {
            return;
        };
        if len > 1 {
            let next = (at as isize + step).rem_euclid(len) as usize;
            self.select_id(order[next]);
        }
    }

    fn new_tab(&self) {
        if let Ok(url) = Url::parse(NEW_TAB) {
            self.open_tab(url);
            self.open_command_bar(false);
        }
    }

    fn switch_workspace(&self, id: u64) {
        if self.strip.borrow_mut().switch_workspace(id) {
            self.show_workspace();
        }
    }

    /// Shows the active workspace: keeps the current tab if it belongs there,
    /// otherwise picks the one last shown there, or opens a new tab.
    fn show_workspace(&self) {
        let (keep, shown) = {
            let strip = self.strip.borrow();
            let keep = self
                .active_id()
                .filter(|&id| strip.is_visible(id) && strip.place(id) != Some(Place::Essentials));
            (keep, strip.shown_tab(strip.active_workspace()))
        };
        match keep.or(shown) {
            Some(id) => self.select_id(id),
            None => self.new_tab(),
        }
    }

    /// Applies a change to the strip and shows it in the shell.
    fn edit_strip(&self, change: impl FnOnce(&mut Strip) -> bool) {
        let changed = change(&mut self.strip.borrow_mut());
        if changed {
            self.push_state();
        }
    }

    fn run(&self, command: Command) {
        match command {
            Command::Ready => {
                self.shell_ready.set(true);
                if self.setup.borrow().is_some() {
                    self.focus(Target::Shell);
                }
                self.push_state();
            }
            Command::SetLayout(preset) => self.apply_preset(preset),
            Command::SetTheme(theme) => {
                let known = match &theme {
                    Theme::Custom(name) => self
                        .settings
                        .borrow()
                        .themes
                        .iter()
                        .any(|t| &t.name == name),
                    _ => true,
                };
                if !known {
                    return;
                }
                self.settings.borrow_mut().theme = theme;
                self.save_settings();
                self.push_state();
            }
            Command::SaveTheme(theme) => {
                let saved = self.settings.borrow_mut().save_theme(theme);
                match saved {
                    Ok(()) => {
                        self.save_settings();
                        self.push_state();
                    }
                    Err(e) => eprintln!("sylph: theme: {e}"),
                }
            }
            Command::DeleteTheme(name) => {
                self.settings.borrow_mut().delete_theme(&name);
                self.save_settings();
                self.push_state();
            }
            Command::NextTheme => {
                let next = self.settings.borrow().next_theme();
                self.settings.borrow_mut().theme = next;
                self.save_settings();
                self.push_state();
            }
            Command::Import(source) => self.import(source),
            Command::Forget(url) => {
                let mut history = self.history.borrow_mut();
                history.retain(|v| v.url != url);
                self.store_history(&history);
            }
            Command::ClearHistory => {
                let mut history = self.history.borrow_mut();
                history.clear();
                self.store_history(&history);
            }
            Command::Diagnosed { tab, url, reach } => {
                let webview = self
                    .tabs
                    .borrow()
                    .iter()
                    .find(|t| t.id == tab)
                    .map(|t| t.webview.clone());
                if let Some(webview) = webview.filter(|w| w.url().as_ref() == Some(&url)) {
                    webview.evaluate_javascript(
                        format!(
                            "window.sylphDiagnose && sylphDiagnose({})",
                            ui::quote(reach.name())
                        ),
                        |_| {},
                    );
                }
            }
            Command::FinishSetup => {
                self.setup.replace(None);
                self.settings.borrow_mut().setup_done = true;
                self.save_settings();
                self.focus(Target::Page);
                self.relayout();
            }
            Command::Navigate(text) => {
                if let (Some(url), Some(page)) = (
                    ui::resolve_input(&text, &self.settings.borrow()),
                    self.page(),
                ) {
                    self.with_tab(&page, |t| t.crashed = None);
                    page.load(url);
                    self.focus(Target::Page);
                    self.window.request_redraw();
                }
            }
            Command::Back => {
                if let Some(page) = self.page().filter(|p| p.can_go_back()) {
                    page.go_back(1);
                }
            }
            Command::Forward => {
                if let Some(page) = self.page().filter(|p| p.can_go_forward()) {
                    page.go_forward(1);
                }
            }
            Command::Reload => {
                let Some(page) = self.page() else { return };
                // Servo swaps a crashed page for its own crash document under the
                // same URL, so a crashed tab needs a fresh load rather than a reload.
                match page.url().filter(|_| self.page_crashed()) {
                    Some(url) => page.load(url),
                    None => page.reload(),
                }
                self.with_tab(&page, |t| t.crashed = None);
                self.push_state();
                self.window.request_redraw();
            }
            Command::ToggleCompact => {
                self.compact.set(!self.compact.get());
                self.settings.borrow_mut().compact = self.compact.get();
                self.save_settings();
                self.peek.set(None);
                self.relayout();
            }
            Command::NextPreset => self.apply_preset(self.preset.get().next()),
            Command::FocusPage => self.focus(Target::Page),
            Command::NewTab => self.new_tab(),
            Command::CloseTab(id) => {
                if let Some(index) = self.index_of_id(id) {
                    self.close_tab(index);
                }
            }
            Command::SelectTab(id) => self.select_id(id),
            Command::MoveTab { id, to, before } => {
                self.edit_strip(|s| s.move_tab(id, to, before));
            }
            Command::PinTab(id) => self.edit_strip(|s| s.pin(id)),
            Command::UnpinTab(id) => self.edit_strip(|s| s.unpin(id)),
            Command::NewFolder(tab) => {
                self.edit_strip(|s| s.new_folder("New folder", tab).is_some());
            }
            Command::RenameFolder(id, name) => self.edit_strip(|s| s.rename_folder(id, &name)),
            Command::SetFolderOpen(id, open) => self.edit_strip(|s| s.set_folder_open(id, open)),
            Command::RemoveFolder(id) => self.edit_strip(|s| s.remove_folder(id)),
            Command::NewWorkspace => {
                let id = self.strip.borrow_mut().new_workspace();
                self.switch_workspace(id);
            }
            Command::SwitchWorkspace(id) => self.switch_workspace(id),
            Command::RenameWorkspace(id, name) => {
                self.edit_strip(|s| s.rename_workspace(id, &name));
            }
            Command::SetWorkspaceIcon(id, icon) => {
                self.edit_strip(|s| s.set_workspace_icon(id, &icon));
            }
            Command::SetWorkspaceAccent(id, accent) => {
                self.edit_strip(|s| s.set_workspace_accent(id, &accent));
            }
            Command::RemoveWorkspace(id) => {
                if self.strip.borrow_mut().remove_workspace(id) {
                    self.show_workspace();
                }
            }
            Command::MoveToWorkspace { tab, workspace } => {
                if self.strip.borrow_mut().move_to_workspace(tab, workspace) {
                    self.show_workspace();
                }
            }
            Command::Split { tab, with } => {
                let split = self.strip.borrow_mut().split(tab, with);
                if split.is_some() {
                    self.select_id(with);
                }
            }
            Command::Unsplit(tab) => {
                let changed = self.strip.borrow_mut().unsplit(tab);
                if changed {
                    self.relayout();
                }
            }
            Command::OpenCommandBar { new_tab } => self.open_command_bar(new_tab),
            Command::OverlayRect(rect) => {
                let scale = self.window.scale_factor();
                let size = self.window.inner_size();
                let rect = rect.map(|[x, y, w, h]| {
                    let px = |v: f64, max: u32| ((v * scale).round().max(0.0) as u32).min(max);
                    let (x, y) = (px(x, size.width), px(y, size.height));
                    Rect::new(x, y, px(w, size.width - x), px(h, size.height - y))
                });
                self.command_bar.set(rect);
                self.window.request_redraw();
            }
            Command::Open(text) => {
                let url = ui::resolve_input(&text, &self.settings.borrow());
                if let Some(url) = url {
                    self.open_tab(url);
                    self.focus(Target::Page);
                }
            }
            Command::TextFocus(on) => {
                self.text_focus.set(on);
                self.update_peek();
            }
            Command::ResizeSplit(id, sizes) => {
                let changed = self.strip.borrow_mut().resize_split(id, &sizes);
                if changed {
                    self.relayout();
                }
            }
        }
    }

    fn drain_commands(&self) {
        while let Ok(command) = self.commands.try_recv() {
            self.run(command);
        }
    }

    /// Handles a shortcut key. Returns false if the key is not a shortcut, so it
    /// goes to the focused webview instead. Releases of shortcut keys are swallowed.
    fn shortcut(&self, key: KeyCode, pressed: bool) -> bool {
        if self.setup.borrow().is_some() {
            return false;
        }
        let m = self.modifiers.get();
        let ctrl = m.control_key();
        let shift = m.shift_key();
        let command = match key {
            KeyCode::KeyL if ctrl && shift => Some(Command::NextPreset),
            KeyCode::KeyL if ctrl => {
                if pressed {
                    self.open_command_bar(false);
                }
                None
            }
            KeyCode::KeyS if ctrl && m.alt_key() => Some(Command::ToggleCompact),
            KeyCode::KeyT if ctrl && m.alt_key() => Some(Command::NextTheme),
            KeyCode::KeyR if ctrl => Some(Command::Reload),
            KeyCode::F5 => Some(Command::Reload),
            KeyCode::ArrowLeft if m.alt_key() => Some(Command::Back),
            KeyCode::ArrowRight if m.alt_key() => Some(Command::Forward),
            KeyCode::KeyT if ctrl => Some(Command::OpenCommandBar { new_tab: true }),
            KeyCode::KeyW | KeyCode::F4 if ctrl => {
                if pressed {
                    self.close_tab(self.active.get());
                }
                None
            }
            KeyCode::Tab | KeyCode::PageDown | KeyCode::PageUp if ctrl => {
                if pressed {
                    let back = key == KeyCode::PageUp || (key == KeyCode::Tab && shift);
                    self.cycle_tabs(if back { -1 } else { 1 });
                }
                None
            }
            _ => match digit(key) {
                Some(n) if m.alt_key() && !ctrl => {
                    if pressed {
                        let workspaces: Vec<u64> = self
                            .strip
                            .borrow()
                            .workspaces()
                            .iter()
                            .map(|w| w.id)
                            .collect();
                        // Alt+9 always means the last workspace.
                        let id = if n == 9 {
                            workspaces.last()
                        } else {
                            workspaces.get(n - 1)
                        };
                        if let Some(&id) = id {
                            self.switch_workspace(id);
                        }
                    }
                    None
                }
                Some(n) if ctrl => {
                    if pressed {
                        let order = self.strip.borrow().order();
                        // Ctrl+9 always means the last tab.
                        let tab = if n == 9 {
                            order.last()
                        } else {
                            order.get(n - 1)
                        };
                        if let Some(&id) = tab {
                            self.select_id(id);
                        }
                    }
                    None
                }
                _ => return false,
            },
        };
        if pressed && let Some(command) = command {
            self.run(command);
        }
        true
    }
}

fn digit(key: KeyCode) -> Option<usize> {
    Some(match key {
        KeyCode::Digit1 => 1,
        KeyCode::Digit2 => 2,
        KeyCode::Digit3 => 3,
        KeyCode::Digit4 => 4,
        KeyCode::Digit5 => 5,
        KeyCode::Digit6 => 6,
        KeyCode::Digit7 => 7,
        KeyCode::Digit8 => 8,
        KeyCode::Digit9 => 9,
        _ => return None,
    })
}

impl WebViewDelegate for Browser {
    fn notify_new_frame_ready(&self, webview: WebView) {
        if self.hit_of(&webview).is_some() {
            self.window.request_redraw();
        }
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        let title = title.unwrap_or_default().trim().to_owned();
        if title == pages::UNREACHABLE_TITLE {
            self.diagnose(&webview);
        }
        self.with_tab(&webview, |t| t.title = title);
        self.remember(&webview);
        if self.is_active(&webview) {
            self.update_window_title();
        }
        self.push_state();
    }

    fn notify_favicon_changed(&self, webview: WebView) {
        let icon = webview
            .favicon()
            .and_then(|image| favicon::data_url(&image));
        self.with_tab(&webview, |t| t.favicon = icon);
        self.push_state();
    }

    fn notify_url_changed(&self, webview: WebView, url: Url) {
        if self.tab_index(&webview).is_some() {
            self.pages.set_internal(webview.id(), Some(&url));
            self.remember(&webview);
            self.push_state();
        }
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        let loading = matches!(status, LoadStatus::Started | LoadStatus::HeadParsed);
        self.with_tab(&webview, |t| {
            t.loading = loading;
            // A new document brings its own icon, if any.
            if matches!(status, LoadStatus::Started) {
                t.favicon = None;
            }
        });
        if self.tab_index(&webview).is_some() {
            self.push_state();
        }
    }

    fn notify_history_changed(&self, webview: WebView, _: Vec<Url>, _: usize) {
        if self.is_active(&webview) {
            self.push_state();
        }
    }

    fn notify_crashed(&self, webview: WebView, reason: String, _backtrace: Option<String>) {
        if self.is_shell(&webview) {
            eprintln!("sylph: the browser interface crashed: {reason}");
            return;
        }
        self.with_tab(&webview, |t| {
            t.crashed = Some(reason);
            t.loading = false;
        });
        self.push_state();
        self.window.request_redraw();
    }

    fn notify_closed(&self, webview: WebView) {
        if let Some(index) = self.tab_index(&webview) {
            self.close_tab(index);
        }
    }

    fn request_create_new(&self, parent: WebView, request: CreateNewWebViewRequest) {
        // Only pages may open windows; the shell never needs one.
        let Some(opener) = self.tab_index(&parent).map(|i| self.tabs.borrow()[i].id) else {
            return;
        };
        let context = self.new_context();
        let webview = request
            .builder(context.clone())
            .hidpi_scale_factor(self.scale())
            .delegate(parent.delegate())
            .build();
        self.insert_tab(webview, context, Some(opener));
    }

    fn request_navigation(&self, webview: WebView, request: NavigationRequest) {
        let to_shell_files =
            request.url.scheme() == "sylph" && request.url.host_str() == Some("ui");
        let allowed = if self.is_shell(&webview) {
            to_shell_files
        } else {
            request.url.scheme() != "sylph"
        };
        if allowed {
            request.allow();
        } else {
            request.deny();
        }
    }

    fn notify_cursor_changed(&self, webview: WebView, cursor: servo::Cursor) {
        if self.hit_of(&webview) != Some(self.hovered.get()) {
            return;
        }
        match engine::cursor_icon(cursor) {
            Some(icon) => {
                self.window.set_cursor_visible(true);
                self.window.set_cursor(icon);
            }
            None => self.window.set_cursor_visible(false),
        }
    }
}

enum App {
    Starting {
        waker: Waker,
        url: Url,
        store: Rc<Store>,
        settings: Box<Settings>,
    },
    Running(Rc<Browser>),
    Failed,
}

impl App {
    fn start(
        event_loop: &ActiveEventLoop,
        waker: Waker,
        url: Url,
        store: Rc<Store>,
        settings: Settings,
    ) -> Result<Rc<Browser>, String> {
        let preset = Preset::from_name(&settings.layout).unwrap_or_default();
        let setup = (!settings.setup_done).then(import::available);
        let history = store.load_history();
        let attributes = Window::default_attributes()
            .with_title("sylph")
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(480.0, 320.0));
        let window = event_loop
            .create_window(attributes)
            .map_err(|e| format!("create window: {e}"))?;
        let display = event_loop
            .display_handle()
            .map_err(|e| format!("display handle: {e}"))?;
        let handle = window
            .window_handle()
            .map_err(|e| format!("window handle: {e}"))?;
        let window_context = Rc::new(
            WindowRenderingContext::new(display, handle, window.inner_size())
                .map_err(|e| format!("rendering context: {e:?}"))?,
        );
        window_context
            .make_current()
            .map_err(|e| format!("make current: {e:?}"))?;

        let (sender, commands) = channel();
        let shell_id = Arc::new(OnceLock::new());
        let pages = Arc::new(pages::Shared::default());
        if let Ok(mut data) = pages.data.lock() {
            data.history = history.clone();
            data.search = settings.search.clone();
            data.version = env!("CARGO_PKG_VERSION");
            data.servo = "0.8";
            data.config = sylph_settings::config_dir()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
        }
        let mut protocols = ProtocolRegistry::default();
        let wake = waker.clone();
        let waker_for_browser = waker.clone();
        protocols
            .register(
                "sylph",
                ui::Handler::new(sender.clone(), shell_id.clone(), pages.clone(), move || {
                    wake.wake()
                }),
            )
            .map_err(|e| format!("register sylph scheme: {e:?}"))?;

        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker))
            .protocol_registry(protocols)
            .build();
        servo.setup_logging();

        let size = window.inner_size();
        let shell_context = Rc::new(
            window_context
                .offscreen_context(PhysicalSize::new(size.width.max(1), size.height.max(1))),
        );
        let browser = Rc::new(Browser {
            window,
            servo,
            window_context,
            shell_context,
            shell: RefCell::new(None),
            tabs: RefCell::new(Vec::new()),
            strip: RefCell::new(Strip::new()),
            active: Cell::new(0),
            next_tab: Cell::new(1),
            quit: Cell::new(false),
            commands,
            shell_ready: Cell::new(false),
            preset: Cell::new(preset),
            toolbars: RefCell::new(preset.toolbars(Platform::current())),
            compact: Cell::new(settings.compact),
            peek: Cell::new(None),
            text_focus: Cell::new(false),
            command_bar: Cell::new(None),
            store,
            settings: RefCell::new(settings),
            history: RefCell::new(history),
            setup: RefCell::new(setup),
            pages,
            sender,
            waker: waker_for_browser,
            told_dark: Cell::new(None),
            modifiers: Cell::new(ModifiersState::default()),
            pointer: Cell::new(PhysicalPosition::new(0.0, 0.0)),
            keyboard: Cell::new(Target::Page),
            hovered: Cell::new(Hit::Shell),
            grab: Cell::new(None),
            shown: RefCell::new(Vec::new()),
        });

        let shell_url = Url::parse(ui::SHELL_URL).map_err(|e| format!("shell url: {e}"))?;
        let shell = WebViewBuilder::new(&browser.servo, browser.shell_context.clone())
            .url(shell_url)
            .hidpi_scale_factor(browser.scale())
            .delegate(browser.clone())
            .build();
        let _ = shell_id.set(shell.id());
        shell.show();
        *browser.shell.borrow_mut() = Some(shell);

        browser.open_tab(url);
        browser.relayout();
        Ok(browser)
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let App::Starting {
            waker,
            url,
            store,
            settings,
        } = self
        else {
            return;
        };
        match App::start(
            event_loop,
            waker.clone(),
            url.clone(),
            store.clone(),
            (**settings).clone(),
        ) {
            Ok(browser) => *self = App::Running(browser),
            Err(err) => {
                eprintln!("sylph: {err}");
                *self = App::Failed;
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _: Wake) {
        if let App::Running(browser) = self {
            browser.servo.spin_event_loop();
            browser.drain_commands();
            if browser.quit.get() {
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let App::Running(browser) = self else { return };
        browser.servo.spin_event_loop();
        browser.drain_commands();

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => browser.redraw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let webviews: Vec<WebView> = browser
                    .shell()
                    .into_iter()
                    .chain(browser.tabs.borrow().iter().map(|t| t.webview.clone()))
                    .collect();
                for webview in webviews {
                    webview.set_hidpi_scale_factor(browser.scale());
                }
                browser.relayout();
            }
            WindowEvent::ModifiersChanged(m) => browser.modifiers.set(m.state()),
            WindowEvent::ThemeChanged(_) => browser.push_state(),
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed && !event.repeat;
                let handled = match event.physical_key {
                    PhysicalKey::Code(code) => browser.shortcut(code, pressed),
                    _ => false,
                };
                if !handled {
                    let key = engine::keyboard_event(&event, browser.modifiers.get());
                    browser.send(browser.keyboard.get(), InputEvent::Keyboard(key));
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                browser.pointer.set(position);
                browser.update_peek();
                let (target, point) = browser.pointer_target();
                browser.hovered.set(target);
                browser.send_to(
                    target,
                    InputEvent::MouseMove(MouseMoveEvent::new(point.into())),
                );
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (target, point) = browser.pointer_target();
                let action = match state {
                    ElementState::Pressed => {
                        if browser.grab.get().is_none() {
                            browser.grab.set(Some(target));
                        }
                        match target {
                            Hit::Shell => browser.focus(Target::Shell),
                            Hit::Pane(id) => {
                                // Clicking another pane of the split makes it the active tab.
                                if browser.active_id() != Some(id) {
                                    browser.select_id(id);
                                }
                                browser.focus(Target::Page);
                            }
                        }
                        MouseButtonAction::Down
                    }
                    ElementState::Released => {
                        browser.grab.set(None);
                        browser.update_peek();
                        MouseButtonAction::Up
                    }
                };
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Primary,
                    winit::event::MouseButton::Right => MouseButton::Secondary,
                    winit::event::MouseButton::Middle => MouseButton::Auxiliary,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    winit::event::MouseButton::Other(n) => MouseButton::Other(n),
                };
                browser.send_to(
                    target,
                    InputEvent::MouseButton(MouseButtonEvent::new(action, button, point.into())),
                );
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (target, point) = browser.hit();
                let (x, y, mode) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        (dx as f64 * 76.0, dy as f64 * 76.0, WheelMode::DeltaLine)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
                };
                let delta = WheelDelta { x, y, z: 0.0, mode };
                browser.send_to(
                    target,
                    InputEvent::Wheel(WheelEvent::new(delta, point.into())),
                );
            }
            _ => {}
        }
        if browser.quit.get() {
            event_loop.exit();
        }
    }
}

fn start_url(settings: &Settings) -> Url {
    let arg = std::env::args().nth(1);
    ui::resolve_input(arg.as_deref().unwrap_or(HOME), settings)
        .unwrap_or_else(|| Url::parse(HOME).expect("home url is valid"))
}

fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let event_loop = match EventLoop::<Wake>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            eprintln!("sylph: event loop: {err}");
            std::process::exit(1);
        }
    };
    let waker = Waker(event_loop.create_proxy());
    let mut store = Store::new(sylph_settings::config_dir());
    let (settings, error) = store.load_settings();
    if let Some(error) = error {
        eprintln!("sylph: settings: {error}");
    }
    let mut app = App::Starting {
        waker,
        url: start_url(&settings),
        store: Rc::new(store),
        settings: Box::new(settings),
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("sylph: {err}");
        std::process::exit(1);
    }
    if matches!(app, App::Failed) {
        std::process::exit(1);
    }
}
