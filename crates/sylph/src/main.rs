#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chrome;
mod engine;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use euclid::{Point2D, Rect as GlRect, Scale, Size2D};
use servo::{
    DevicePoint, InputEvent, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent,
    OffscreenRenderingContext, RenderingContext, Servo, ServoBuilder, WebView, WebViewBuilder,
    WebViewDelegate, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use sylph_layout::{Frame, Metrics, Platform, Preset, Toolbars, arrange};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use engine::{Wake, Waker};

const HOME: &str = "https://servo.org";

struct Browser {
    window: Window,
    servo: Servo,
    window_context: Rc<WindowRenderingContext>,
    page_context: Rc<OffscreenRenderingContext>,
    page: RefCell<Option<WebView>>,
    preset: Cell<Preset>,
    toolbars: RefCell<Toolbars>,
    compact: Cell<bool>,
    modifiers: Cell<ModifiersState>,
    pointer: Cell<PhysicalPosition<f64>>,
}

impl Browser {
    fn frame(&self) -> (Frame, Metrics) {
        let size = self.window.inner_size();
        let metrics = Metrics::default().scaled(self.window.scale_factor());
        let frame = arrange(
            &self.toolbars.borrow(),
            self.compact.get(),
            size.width,
            size.height,
            &metrics,
        );
        (frame, metrics)
    }

    fn page(&self) -> Option<WebView> {
        self.page.borrow().clone()
    }

    fn relayout(&self) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.window_context.resize(size);
        let (frame, _) = self.frame();
        if let Some(page) = self.page() {
            page.resize(PhysicalSize::new(
                frame.content.width.max(1),
                frame.content.height.max(1),
            ));
        }
        self.window.request_redraw();
    }

    fn redraw(&self) {
        let Some(page) = self.page() else { return };
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let (frame, metrics) = self.frame();

        page.paint();
        self.window_context.prepare_for_rendering();
        let gl = self.window_context.glow_gl_api();
        chrome::draw(
            &gl,
            size.height,
            &chrome::shapes(&frame, &self.toolbars.borrow(), &metrics),
        );
        if let Some(blit) = self.page_context.render_to_parent_callback() {
            let (x, y, w, h) = chrome::gl_rect(frame.content, size.height);
            blit(&gl, GlRect::new(Point2D::new(x, y), Size2D::new(w, h)));
        }
        self.window_context.present();
    }

    /// Pointer position relative to the page, or `None` when it is over the chrome.
    fn page_point(&self) -> Option<DevicePoint> {
        let (frame, _) = self.frame();
        let p = self.pointer.get();
        let c = frame.content;
        let (x, y) = (p.x - c.x as f64, p.y - c.y as f64);
        (x >= 0.0 && y >= 0.0 && x < c.width as f64 && y < c.height as f64)
            .then(|| DevicePoint::new(x as f32, y as f32))
    }

    fn send(&self, event: InputEvent) {
        if let Some(page) = self.page() {
            page.notify_input_event(event);
        }
    }

    fn shortcut(&self, key: KeyCode) -> bool {
        let m = self.modifiers.get();
        match key {
            KeyCode::KeyL if m.control_key() && m.shift_key() => {
                let preset = self.preset.get().next();
                self.preset.set(preset);
                *self.toolbars.borrow_mut() = preset.toolbars(Platform::current());
            }
            KeyCode::KeyS if m.control_key() && m.alt_key() => {
                self.compact.set(!self.compact.get())
            }
            KeyCode::KeyR if m.control_key() => {
                if let Some(page) = self.page() {
                    page.reload();
                }
                return true;
            }
            KeyCode::ArrowLeft if m.alt_key() => {
                if let Some(page) = self.page().filter(|p| p.can_go_back()) {
                    page.go_back(1);
                }
                return true;
            }
            KeyCode::ArrowRight if m.alt_key() => {
                if let Some(page) = self.page().filter(|p| p.can_go_forward()) {
                    page.go_forward(1);
                }
                return true;
            }
            _ => return false,
        }
        self.relayout();
        true
    }
}

impl WebViewDelegate for Browser {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        match title.filter(|t| !t.trim().is_empty()) {
            Some(title) => self.window.set_title(&format!("{title} - sylph")),
            None => self.window.set_title("sylph"),
        }
    }

    fn notify_cursor_changed(&self, _: WebView, cursor: servo::Cursor) {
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

        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker))
            .build();
        servo.setup_logging();

        let page_context = Rc::new(window_context.offscreen_context(PhysicalSize::new(1, 1)));
        let scale = window.scale_factor() as f32;
        let browser = Rc::new(Browser {
            window,
            servo,
            window_context,
            page_context,
            page: RefCell::new(None),
            preset: Cell::new(Preset::default()),
            toolbars: RefCell::new(Preset::default().toolbars(Platform::current())),
            compact: Cell::new(false),
            modifiers: Cell::new(ModifiersState::default()),
            pointer: Cell::new(PhysicalPosition::new(0.0, 0.0)),
        });

        let page = WebViewBuilder::new(&browser.servo, browser.page_context.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(scale))
            .delegate(browser.clone())
            .build();
        page.show();
        page.set_focused(true);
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
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let App::Running(browser) = self else { return };
        browser.servo.spin_event_loop();

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => browser.redraw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(page) = browser.page() {
                    page.set_hidpi_scale_factor(Scale::new(browser.window.scale_factor() as f32));
                }
                browser.relayout();
            }
            WindowEvent::ModifiersChanged(m) => browser.modifiers.set(m.state()),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && let PhysicalKey::Code(code) = event.physical_key
                    && browser.shortcut(code)
                {
                    return;
                }
                let key = engine::keyboard_event(&event, browser.modifiers.get());
                browser.send(InputEvent::Keyboard(key));
            }
            WindowEvent::CursorMoved { position, .. } => {
                browser.pointer.set(position);
                if let Some(point) = browser.page_point() {
                    browser.send(InputEvent::MouseMove(MouseMoveEvent::new(point.into())));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(point) = browser.page_point() else {
                    return;
                };
                let action = match state {
                    ElementState::Pressed => MouseButtonAction::Down,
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
                browser.send(InputEvent::MouseButton(MouseButtonEvent::new(
                    action,
                    button,
                    point.into(),
                )));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let Some(point) = browser.page_point() else {
                    return;
                };
                let (x, y, mode) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        (dx as f64 * 76.0, dy as f64 * 76.0, WheelMode::DeltaLine)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
                };
                let delta = WheelDelta { x, y, z: 0.0, mode };
                browser.send(InputEvent::Wheel(WheelEvent::new(delta, point.into())));
            }
            _ => {}
        }
    }
}

fn start_url() -> Url {
    let arg = std::env::args().nth(1);
    let raw = arg.as_deref().unwrap_or(HOME);
    Url::parse(raw)
        .or_else(|_| Url::parse(&format!("https://{raw}")))
        .unwrap_or_else(|_| Url::parse(HOME).expect("home url is valid"))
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
