use servo::{Code, Key, KeyState, KeyboardEvent, Location, Modifiers, NamedKey};
use winit::event::{ElementState, KeyEvent};
use winit::event_loop::EventLoopProxy;
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey as WinitNamed};

#[derive(Debug)]
pub struct Wake;

#[derive(Clone)]
pub struct Waker(pub EventLoopProxy<Wake>);

impl servo::EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn servo::EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        let _ = self.0.send_event(Wake);
    }
}

pub fn keyboard_event(event: &KeyEvent, modifiers: ModifiersState) -> KeyboardEvent {
    let state = match event.state {
        ElementState::Pressed => KeyState::Down,
        ElementState::Released => KeyState::Up,
    };
    KeyboardEvent::new_without_event(
        state,
        key(&event.logical_key),
        Code::Unidentified,
        Location::Standard,
        convert_modifiers(modifiers),
        event.repeat,
        false,
    )
}

fn key(key: &WinitKey) -> Key {
    match key {
        WinitKey::Character(text) => Key::Character(text.to_string()),
        WinitKey::Named(WinitNamed::Space) => Key::Character(" ".to_owned()),
        WinitKey::Named(named) => Key::Named(named_key(*named)),
        _ => Key::Named(NamedKey::Unidentified),
    }
}

fn named_key(key: WinitNamed) -> NamedKey {
    match key {
        WinitNamed::Enter => NamedKey::Enter,
        WinitNamed::Tab => NamedKey::Tab,
        WinitNamed::Backspace => NamedKey::Backspace,
        WinitNamed::Delete => NamedKey::Delete,
        WinitNamed::Escape => NamedKey::Escape,
        WinitNamed::ArrowLeft => NamedKey::ArrowLeft,
        WinitNamed::ArrowRight => NamedKey::ArrowRight,
        WinitNamed::ArrowUp => NamedKey::ArrowUp,
        WinitNamed::ArrowDown => NamedKey::ArrowDown,
        WinitNamed::Home => NamedKey::Home,
        WinitNamed::End => NamedKey::End,
        WinitNamed::PageUp => NamedKey::PageUp,
        WinitNamed::PageDown => NamedKey::PageDown,
        WinitNamed::Shift => NamedKey::Shift,
        WinitNamed::Control => NamedKey::Control,
        WinitNamed::Alt => NamedKey::Alt,
        WinitNamed::Super => NamedKey::Meta,
        _ => NamedKey::Unidentified,
    }
}

fn convert_modifiers(state: ModifiersState) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::SHIFT, state.shift_key());
    modifiers.set(Modifiers::CONTROL, state.control_key());
    modifiers.set(Modifiers::ALT, state.alt_key());
    modifiers.set(Modifiers::META, state.super_key());
    modifiers
}

pub fn cursor_icon(cursor: servo::Cursor) -> Option<winit::window::CursorIcon> {
    use servo::Cursor as C;
    use winit::window::CursorIcon as W;
    Some(match cursor {
        C::None => return None,
        C::Pointer => W::Pointer,
        C::Text => W::Text,
        C::Wait => W::Wait,
        C::Progress => W::Progress,
        C::Crosshair => W::Crosshair,
        C::Move | C::AllScroll => W::Move,
        C::NotAllowed | C::NoDrop => W::NotAllowed,
        C::Grab => W::Grab,
        C::Grabbing => W::Grabbing,
        C::EwResize | C::EResize | C::WResize | C::ColResize => W::EwResize,
        C::NsResize | C::NResize | C::SResize | C::RowResize => W::NsResize,
        C::NeswResize | C::NeResize | C::SwResize => W::NeswResize,
        C::NwseResize | C::NwResize | C::SeResize => W::NwseResize,
        C::Help => W::Help,
        C::ZoomIn => W::ZoomIn,
        C::ZoomOut => W::ZoomOut,
        _ => W::Default,
    })
}
