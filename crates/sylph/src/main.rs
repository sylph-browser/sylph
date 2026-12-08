#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod paint;

use std::num::NonZeroU32;
use std::rc::Rc;

use sylph_layout::{Layout, Metrics, arrange};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct Shell {
    window: Rc<Window>,
    surface: Surface,
}

#[derive(Default)]
struct App {
    shell: Option<Shell>,
    layout: Layout,
    compact: bool,
    modifiers: ModifiersState,
}

impl App {
    fn redraw(&mut self) {
        let Some(shell) = self.shell.as_mut() else {
            return;
        };
        let size = shell.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if let Err(err) = shell.surface.resize(w, h) {
            eprintln!("sylph: resize failed: {err}");
            return;
        }
        let metrics = Metrics::default().scaled(shell.window.scale_factor());
        let frame = arrange(self.layout, self.compact, size.width, size.height, &metrics);
        let Ok(mut buffer) = shell.surface.buffer_mut() else {
            return;
        };
        paint::frame(&mut buffer, size.width, size.height, &frame, &metrics);
        if let Err(err) = buffer.present() {
            eprintln!("sylph: present failed: {err}");
        }
    }

    fn shortcut(&mut self, key: KeyCode) -> bool {
        let m = self.modifiers;
        match key {
            KeyCode::KeyL if m.control_key() && m.shift_key() => self.layout = self.layout.next(),
            KeyCode::KeyS if m.control_key() && m.alt_key() => self.compact = !self.compact,
            _ => return false,
        }
        true
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.shell.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("sylph")
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(480.0, 320.0));
        let window = Rc::new(event_loop.create_window(attributes).expect("create window"));
        let context = softbuffer::Context::new(window.clone()).expect("create graphics context");
        let surface = Surface::new(&context, window.clone()).expect("create surface");
        self.shell = Some(Shell { window, surface });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if self.shortcut(key)
                    && let Some(shell) = &self.shell
                {
                    shell.window.request_redraw();
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(shell) = &self.shell {
                    shell.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("create event loop");
    let mut app = App::default();
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("sylph: {err}");
        std::process::exit(1);
    }
}
