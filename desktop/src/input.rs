use std::collections::HashSet;

use saola_engine::{
    Code, CompositionEvent, CompositionState, DevicePoint, ImeEvent, InputEvent, Key, KeyState,
    KeyboardEvent, Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent,
    MouseLeftViewportEvent, MouseMoveEvent, NamedKey, WebView, WheelDelta, WheelEvent, WheelMode,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{
    ElementState, Ime, KeyEvent, MouseButton as WindowButton, MouseScrollDelta, WindowEvent,
};
use winit::keyboard::{Key as WindowKey, KeyCode, KeyLocation, ModifiersState, PhysicalKey};

#[derive(Default)]
pub struct PageInput {
    position: Option<PhysicalPosition<f64>>,
    inside: bool,
    held: HashSet<MouseButton>,
    modifiers: ModifiersState,
    origin: PhysicalPosition<f64>,
    size: PhysicalSize<u32>,
}

impl PageInput {
    pub fn reset_pointer(&mut self) {
        self.held.clear();
        self.inside = false;
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn window_position(&self, point: DevicePoint) -> PhysicalPosition<f64> {
        PhysicalPosition::new(
            self.origin.x + f64::from(point.x),
            self.origin.y + f64::from(point.y),
        )
    }

    pub fn set_viewport(&mut self, rect: egui::epaint::ViewportInPixels) -> PhysicalSize<u32> {
        self.origin = PhysicalPosition::new(f64::from(rect.left_px), f64::from(rect.top_px));
        self.size = PhysicalSize::new(rect.width_px.max(1) as u32, rect.height_px.max(1) as u32);
        self.size
    }

    pub fn window_event(&mut self, view: &WebView, event: &WindowEvent, chrome_consumed: bool) {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.position = Some(*position);
                let point = self.point(*position);
                let inside = self.contains(point) && !chrome_consumed;
                if inside || !self.held.is_empty() {
                    view.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
                        point.into(),
                    )));
                }
                if self.inside && !inside {
                    view.notify_input_event(InputEvent::MouseLeftViewport(
                        MouseLeftViewportEvent::default(),
                    ));
                }
                self.inside = inside;
            }
            WindowEvent::CursorLeft { .. } => {
                if self.inside {
                    view.notify_input_event(InputEvent::MouseLeftViewport(
                        MouseLeftViewportEvent::default(),
                    ));
                }
                self.inside = false;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(position) = self.position else {
                    return;
                };
                let point = self.point(position);
                let button = mouse_button(*button);
                let action = match state {
                    ElementState::Pressed if self.inside && !chrome_consumed => {
                        self.held.insert(button);
                        view.set_focused(true);
                        MouseButtonAction::Down
                    }
                    ElementState::Released if self.held.remove(&button) => MouseButtonAction::Up,
                    _ => return,
                };
                view.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                    action,
                    button,
                    point.into(),
                )));
            }
            WindowEvent::MouseWheel { delta, .. } if self.inside && !chrome_consumed => {
                let Some(position) = self.position else {
                    return;
                };
                // Match desktop servoshell. Line ticks have already been
                // converted to pixels before the DOM receives the wheel event.
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (f64::from(*x) * 76.0, f64::from(*y) * 76.0)
                    }
                    MouseScrollDelta::PixelDelta(delta) => (delta.x, delta.y),
                };
                view.notify_input_event(InputEvent::Wheel(WheelEvent::new(
                    WheelDelta {
                        x,
                        y,
                        z: 0.0,
                        mode: WheelMode::DeltaPixel,
                    },
                    self.point(position).into(),
                    modifiers(self.modifiers),
                )));
            }
            WindowEvent::KeyboardInput { event, .. }
                if !chrome_consumed
                    && view.focused()
                    && !is_browser_shortcut(event, self.modifiers) =>
            {
                view.notify_input_event(InputEvent::Keyboard(keyboard(event, self.modifiers)));
            }
            WindowEvent::Ime(ime) if !chrome_consumed && view.focused() => {
                let compose = |state, data| {
                    view.notify_input_event(InputEvent::Ime(ImeEvent::Composition(
                        CompositionEvent { state, data },
                    )));
                };
                match ime {
                    Ime::Enabled => compose(CompositionState::Start, String::new()),
                    Ime::Preedit(text, _) => compose(CompositionState::Update, text.clone()),
                    Ime::Commit(text) => {
                        compose(CompositionState::Update, text.clone());
                        compose(CompositionState::End, text.clone());
                    }
                    Ime::Disabled => {
                        view.notify_input_event(InputEvent::Ime(ImeEvent::Dismissed));
                    }
                }
            }
            WindowEvent::Focused(false) => {
                if let Some(position) = self.position {
                    let point = self.point(position);
                    for button in self.held.drain() {
                        view.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                            MouseButtonAction::Up,
                            button,
                            point.into(),
                        )));
                    }
                }
                view.set_focused(false);
                self.modifiers = ModifiersState::empty();
            }
            _ => (),
        }
    }

    fn point(&self, position: PhysicalPosition<f64>) -> DevicePoint {
        DevicePoint::new(
            (position.x - self.origin.x) as f32,
            (position.y - self.origin.y) as f32,
        )
    }

    fn contains(&self, point: DevicePoint) -> bool {
        point.x >= 0.0
            && point.y >= 0.0
            && point.x < self.size.width as f32
            && point.y < self.size.height as f32
    }
}

fn mouse_button(button: WindowButton) -> MouseButton {
    match button {
        WindowButton::Left => MouseButton::Primary,
        WindowButton::Right => MouseButton::Secondary,
        WindowButton::Middle => MouseButton::Auxiliary,
        WindowButton::Back => MouseButton::Back,
        WindowButton::Forward => MouseButton::Forward,
        WindowButton::Other(button) => MouseButton::Other(button),
    }
}

fn is_browser_shortcut(event: &KeyEvent, mods: ModifiersState) -> bool {
    let command = if cfg!(target_os = "macos") {
        mods.super_key()
    } else {
        mods.control_key()
    };
    matches!(event.physical_key, PhysicalKey::Code(KeyCode::F5))
        || mods.alt_key()
            && matches!(
                event.physical_key,
                PhysicalKey::Code(KeyCode::ArrowLeft | KeyCode::ArrowRight)
            )
        || mods.control_key()
            && !mods.alt_key()
            && event.physical_key == PhysicalKey::Code(KeyCode::Tab)
        || mods.control_key()
            && !mods.shift_key()
            && !mods.alt_key()
            && !mods.super_key()
            && matches!(
                event.logical_key.as_ref(),
                WindowKey::Character("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            )
        || command
            && !mods.alt_key()
            && matches!(
                event.physical_key,
                PhysicalKey::Code(
                    KeyCode::Equal
                        | KeyCode::Minus
                        | KeyCode::Digit0
                        | KeyCode::NumpadAdd
                        | KeyCode::NumpadSubtract
                        | KeyCode::Numpad0
                )
            )
        || command
            && matches!(
                event.physical_key,
                PhysicalKey::Code(
                    KeyCode::KeyD
                        | KeyCode::KeyH
                        | KeyCode::KeyL
                        | KeyCode::KeyR
                        | KeyCode::KeyT
                        | KeyCode::KeyW
                )
            )
}

fn modifiers(state: ModifiersState) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CONTROL, state.control_key());
    modifiers.set(Modifiers::SHIFT, state.shift_key());
    modifiers.set(Modifiers::ALT, state.alt_key());
    modifiers.set(Modifiers::META, state.super_key());
    modifiers
}

fn keyboard(event: &KeyEvent, state: ModifiersState) -> KeyboardEvent {
    // Both pinned crates use UI Events names for their standard key enums.
    let key = match &event.logical_key {
        WindowKey::Character(text) => Key::Character(text.to_string()),
        WindowKey::Named(name) => Key::Named(
            format!("{name:?}")
                .parse()
                .unwrap_or(NamedKey::Unidentified),
        ),
        WindowKey::Dead(_) => Key::Named(NamedKey::Dead),
        WindowKey::Unidentified(_) => Key::Named(NamedKey::Unidentified),
    };
    let code = match event.physical_key {
        PhysicalKey::Code(KeyCode::SuperLeft) => Code::MetaLeft,
        PhysicalKey::Code(KeyCode::SuperRight) => Code::MetaRight,
        PhysicalKey::Code(code) => format!("{code:?}").parse().unwrap_or(Code::Unidentified),
        PhysicalKey::Unidentified(_) => Code::Unidentified,
    };
    let location = match event.location {
        KeyLocation::Standard => Location::Standard,
        KeyLocation::Left => Location::Left,
        KeyLocation::Right => Location::Right,
        KeyLocation::Numpad => Location::Numpad,
    };
    let key_state = match event.state {
        ElementState::Pressed => KeyState::Down,
        ElementState::Released => KeyState::Up,
    };
    KeyboardEvent::new_without_event(
        key_state,
        key,
        code,
        location,
        modifiers(state),
        event.repeat,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_dpi_input_matches_the_clipped_page_pixels() {
        let mut input = PageInput::default();
        let rect = egui::Rect::from_min_max(egui::pos2(3.6, 85.2), egui::pos2(801.0, 605.0));
        let viewport = egui::epaint::ViewportInPixels::from_points(&rect, 1.25, [1000, 750]);
        assert_eq!(input.set_viewport(viewport), PhysicalSize::new(995, 643));
        let inside = |x, y| input.contains(input.point(PhysicalPosition::new(x, y)));
        assert!(!inside(5.0, 106.0));
        assert!(inside(5.0, 107.0));
        assert!(inside(999.0, 749.0));
        assert!(!inside(1000.0, 749.0));
        assert!(!inside(999.0, 750.0));
    }
}
