#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chrome;
mod engine;
mod ui;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, OnceLock};

use euclid::Scale;
use servo::protocol_handler::ProtocolRegistry;
use servo::{
    DevicePoint, EventLoopWaker, InputEvent, LoadStatus, MouseButton, MouseButtonAction,
    MouseButtonEvent, MouseMoveEvent, NavigationRequest, OffscreenRenderingContext,
    RenderingContext, Servo, ServoBuilder, WebView, WebViewBuilder, WebViewDelegate, WheelDelta,
    WheelEvent, WheelMode, WindowRenderingContext,
};
use sylph_layout::{Frame, Metrics, Platform, Preset, Rect, Toolbars, arrange};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use engine::{Wake, Waker};
use ui::{Command, ShellState};

const HOME: &str = "https://servo.org";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Shell,
    Page,
}

struct Browser {
    window: Window,
    servo: Servo,
    window_context: Rc<WindowRenderingContext>,
    shell_context: Rc<OffscreenRenderingContext>,
    page_context: Rc<OffscreenRenderingContext>,
    shell: RefCell<Option<WebView>>,
    page: RefCell<Option<WebView>>,
    commands: Receiver<Command>,
    shell_ready: Cell<bool>,
    preset: Cell<Preset>,
    toolbars: RefCell<Toolbars>,
    compact: Cell<bool>,
    loading: Cell<bool>,
    title: RefCell<String>,
    modifiers: Cell<ModifiersState>,
    pointer: Cell<PhysicalPosition<f64>>,
    keyboard: Cell<Target>,
    hovered: Cell<Target>,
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

    fn shell(&self) -> Option<WebView> {
        self.shell.borrow().clone()
    }

    fn page(&self) -> Option<WebView> {
        self.page.borrow().clone()
    }

    fn target_of(&self, webview: &WebView) -> Option<Target> {
        let id = Some(webview.id());
        if self.page().map(|p| p.id()) == id {
            Some(Target::Page)
        } else if self.shell().map(|s| s.id()) == id {
            Some(Target::Shell)
        } else {
            None
        }
    }

    fn webview(&self, target: Target) -> Option<WebView> {
        match target {
            Target::Shell => self.shell(),
            Target::Page => self.page(),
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
        let content = self.frame().content;
        if let Some(page) = self.page() {
            page.resize(PhysicalSize::new(
                content.width.max(1),
                content.height.max(1),
            ));
        }
        self.push_state();
        self.window.request_redraw();
    }

    fn redraw(&self) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let content = self.frame().content;
        if let Some(shell) = self.shell() {
            shell.paint();
        }
        if let Some(page) = self.page() {
            page.paint();
        }
        self.window_context.prepare_for_rendering();
        let gl = self.window_context.glow_gl_api();
        chrome::clear(&gl);
        let whole = Rect::new(0, 0, size.width, size.height);
        if let Some(blit) = self.shell_context.render_to_parent_callback() {
            blit(&gl, chrome::gl_rect(whole, size.height));
        }
        if let Some(blit) = self.page_context.render_to_parent_callback() {
            blit(&gl, chrome::gl_rect(content, size.height));
        }
        self.window_context.present();
    }

    /// Sends the current page state and toolbar layout to the shell.
    fn push_state(&self) {
        let (Some(shell), true) = (self.shell(), self.shell_ready.get()) else {
            return;
        };
        let page = self.page();
        let url = page
            .as_ref()
            .and_then(|p| p.url())
            .map(|u| u.to_string())
            .unwrap_or_default();
        let frame = self.frame();
        let toolbars = self.toolbars.borrow();
        let title = self.title.borrow();
        let state = ShellState {
            url: &url,
            title: &title,
            loading: self.loading.get(),
            can_back: page.as_ref().is_some_and(|p| p.can_go_back()),
            can_forward: page.as_ref().is_some_and(|p| p.can_go_forward()),
            compact: self.compact.get(),
            platform: match Platform::current() {
                Platform::Windows => "windows",
                Platform::MacOs => "macos",
                Platform::Linux => "linux",
            },
            scale: self.window.scale_factor(),
            frame: &frame,
            toolbars: &toolbars,
        };
        let script = format!("window.sylph && sylph.update({})", state.to_json());
        shell.evaluate_javascript(script, |_| {});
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
    }

    /// Which webview is under the pointer, and the pointer in its coordinates.
    fn hit(&self) -> (Target, DevicePoint) {
        let p = self.pointer.get();
        let c = self.frame().content;
        let (x, y) = (p.x - c.x as f64, p.y - c.y as f64);
        if x >= 0.0 && y >= 0.0 && x < c.width as f64 && y < c.height as f64 {
            (Target::Page, DevicePoint::new(x as f32, y as f32))
        } else {
            (Target::Shell, DevicePoint::new(p.x as f32, p.y as f32))
        }
    }

    fn send(&self, target: Target, event: InputEvent) {
        if let Some(webview) = self.webview(target) {
            webview.notify_input_event(event);
        }
    }

    fn apply_preset(&self, preset: Preset) {
        self.preset.set(preset);
        *self.toolbars.borrow_mut() = preset.toolbars(Platform::current());
        self.relayout();
    }

    fn run(&self, command: Command) {
        match command {
            Command::Ready => {
                self.shell_ready.set(true);
                self.push_state();
            }
            Command::Navigate(text) => {
                if let (Some(url), Some(page)) = (ui::resolve_input(&text), self.page()) {
                    page.load(url);
                    self.focus(Target::Page);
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
                if let Some(page) = self.page() {
                    page.reload();
                }
            }
            Command::ToggleCompact => {
                self.compact.set(!self.compact.get());
                self.relayout();
            }
            Command::NextPreset => self.apply_preset(self.preset.get().next()),
            Command::FocusPage => self.focus(Target::Page),
        }
    }

    fn drain_commands(&self) {
        while let Ok(command) = self.commands.try_recv() {
            self.run(command);
        }
    }

    fn shortcut(&self, key: KeyCode) -> Option<Command> {
        let m = self.modifiers.get();
        let ctrl = m.control_key();
        Some(match key {
            KeyCode::KeyL if ctrl && m.shift_key() => Command::NextPreset,
            KeyCode::KeyL if ctrl => {
                self.focus(Target::Shell);
                self.run_in_shell("window.sylph && sylph.focusAddress()");
                return None;
            }
            KeyCode::KeyS if ctrl && m.alt_key() => Command::ToggleCompact,
            KeyCode::KeyR if ctrl => Command::Reload,
            KeyCode::F5 => Command::Reload,
            KeyCode::ArrowLeft if m.alt_key() => Command::Back,
            KeyCode::ArrowRight if m.alt_key() => Command::Forward,
            _ => return None,
        })
    }

    /// Ctrl+L focuses the address field itself, so it counts as handled too.
    fn is_shortcut(&self, key: KeyCode) -> bool {
        let m = self.modifiers.get();
        matches!(key, KeyCode::KeyL if m.control_key())
            || matches!(key, KeyCode::KeyS if m.control_key() && m.alt_key())
            || matches!(key, KeyCode::KeyR if m.control_key())
            || key == KeyCode::F5
            || matches!(key, KeyCode::ArrowLeft | KeyCode::ArrowRight if m.alt_key())
    }
}

impl WebViewDelegate for Browser {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        if self.target_of(&webview) != Some(Target::Page) {
            return;
        }
        let title = title.unwrap_or_default().trim().to_owned();
        if title.is_empty() {
            self.window.set_title("sylph");
        } else {
            self.window.set_title(&format!("{title} - sylph"));
        }
        *self.title.borrow_mut() = title;
        self.push_state();
    }

    fn notify_url_changed(&self, webview: WebView, _: Url) {
        if self.target_of(&webview) == Some(Target::Page) {
            self.push_state();
        }
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        if self.target_of(&webview) == Some(Target::Page) {
            self.loading.set(matches!(
                status,
                LoadStatus::Started | LoadStatus::HeadParsed
            ));
            self.push_state();
        }
    }

    fn notify_history_changed(&self, webview: WebView, _: Vec<Url>, _: usize) {
        if self.target_of(&webview) == Some(Target::Page) {
            self.push_state();
        }
    }

    fn request_navigation(&self, webview: WebView, request: NavigationRequest) {
        let to_shell_files =
            request.url.scheme() == "sylph" && request.url.host_str() == Some("ui");
        match self.target_of(&webview) {
            Some(Target::Shell) if !to_shell_files => request.deny(),
            Some(Target::Page) if request.url.scheme() == "sylph" => request.deny(),
            _ => request.allow(),
        }
    }

    fn notify_cursor_changed(&self, webview: WebView, cursor: servo::Cursor) {
        if self.target_of(&webview) != Some(self.hovered.get()) {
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
    Starting { waker: Waker, url: Url },
    Running(Rc<Browser>),
    Failed,
}

impl App {
    fn start(event_loop: &ActiveEventLoop, waker: Waker, url: Url) -> Result<Rc<Browser>, String> {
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
        let mut protocols = ProtocolRegistry::default();
        let wake = waker.clone();
        protocols
            .register(
                "sylph",
                ui::Handler::new(sender, shell_id.clone(), move || wake.wake()),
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
        let page_context = Rc::new(window_context.offscreen_context(PhysicalSize::new(1, 1)));
        let scale = Scale::new(window.scale_factor() as f32);
        let browser = Rc::new(Browser {
            window,
            servo,
            window_context,
            shell_context,
            page_context,
            shell: RefCell::new(None),
            page: RefCell::new(None),
            commands,
            shell_ready: Cell::new(false),
            preset: Cell::new(Preset::default()),
            toolbars: RefCell::new(Preset::default().toolbars(Platform::current())),
            compact: Cell::new(false),
            loading: Cell::new(false),
            title: RefCell::new(String::new()),
            modifiers: Cell::new(ModifiersState::default()),
            pointer: Cell::new(PhysicalPosition::new(0.0, 0.0)),
            keyboard: Cell::new(Target::Page),
            hovered: Cell::new(Target::Page),
        });

        let shell_url = Url::parse(ui::SHELL_URL).map_err(|e| format!("shell url: {e}"))?;
        let shell = WebViewBuilder::new(&browser.servo, browser.shell_context.clone())
            .url(shell_url)
            .hidpi_scale_factor(scale)
            .delegate(browser.clone())
            .build();
        let _ = shell_id.set(shell.id());
        shell.show();

        let page = WebViewBuilder::new(&browser.servo, browser.page_context.clone())
            .url(url)
            .hidpi_scale_factor(scale)
            .delegate(browser.clone())
            .build();
        page.show();
        page.set_focused(true);

        *browser.shell.borrow_mut() = Some(shell);
        *browser.page.borrow_mut() = Some(page);
        browser.relayout();
        Ok(browser)
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let App::Starting { waker, url } = self else {
            return;
        };
        match App::start(event_loop, waker.clone(), url.clone()) {
            Ok(browser) => *self = App::Running(browser),
            Err(err) => {
                eprintln!("sylph: {err}");
                *self = App::Failed;
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: Wake) {
        if let App::Running(browser) = self {
            browser.servo.spin_event_loop();
            browser.drain_commands();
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
                let scale = Scale::new(browser.window.scale_factor() as f32);
                for webview in [browser.shell(), browser.page()].into_iter().flatten() {
                    webview.set_hidpi_scale_factor(scale);
                }
                browser.relayout();
            }
            WindowEvent::ModifiersChanged(m) => browser.modifiers.set(m.state()),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key
                    && browser.is_shortcut(code)
                {
                    if event.state == ElementState::Pressed
                        && !event.repeat
                        && let Some(command) = browser.shortcut(code)
                    {
                        browser.run(command);
                    }
                    return;
                }
                let key = engine::keyboard_event(&event, browser.modifiers.get());
                browser.send(browser.keyboard.get(), InputEvent::Keyboard(key));
            }
            WindowEvent::CursorMoved { position, .. } => {
                browser.pointer.set(position);
                let (target, point) = browser.hit();
                browser.hovered.set(target);
                browser.send(
                    target,
                    InputEvent::MouseMove(MouseMoveEvent::new(point.into())),
                );
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (target, point) = browser.hit();
                let action = match state {
                    ElementState::Pressed => {
                        browser.focus(target);
                        MouseButtonAction::Down
                    }
                    ElementState::Released => MouseButtonAction::Up,
                };
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Primary,
                    winit::event::MouseButton::Right => MouseButton::Secondary,
                    winit::event::MouseButton::Middle => MouseButton::Auxiliary,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    winit::event::MouseButton::Other(n) => MouseButton::Other(n),
                };
                browser.send(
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
                browser.send(
                    target,
                    InputEvent::Wheel(WheelEvent::new(delta, point.into())),
                );
            }
            _ => {}
        }
    }
}

fn start_url() -> Url {
    let arg = std::env::args().nth(1);
    ui::resolve_input(arg.as_deref().unwrap_or(HOME))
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
    let mut app = App::Starting {
        waker,
        url: start_url(),
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("sylph: {err}");
        std::process::exit(1);
    }
    if matches!(app, App::Failed) {
        std::process::exit(1);
    }
}
