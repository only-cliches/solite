//! Host-independent gamepad-to-navigation translation.
//!
//! Hosts that already poll a controller (including Bevy applications) should
//! feed its current state to [`GamepadNavigation::update`]. The translator
//! handles bindings, analog dead zones and navigation key repeat.

use std::collections::{BTreeSet, HashMap};

use crate::NavigationAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadButton {
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    South,
    East,
    North,
    West,
    Start,
    Select,
    LeftShoulder,
    RightShoulder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadState {
    /// Currently held standardized buttons.
    pub buttons: [bool; 12],
    /// Left stick axes, each in `-1.0..=1.0`.
    pub left_x: f32,
    pub left_y: f32,
}

impl GamepadState {
    pub fn set_button(&mut self, button: GamepadButton, pressed: bool) {
        self.buttons[button_index(button)] = pressed;
    }

    pub fn is_pressed(&self, button: GamepadButton) -> bool {
        self.buttons[button_index(button)]
    }
}

const fn button_index(button: GamepadButton) -> usize {
    match button {
        GamepadButton::DpadUp => 0,
        GamepadButton::DpadDown => 1,
        GamepadButton::DpadLeft => 2,
        GamepadButton::DpadRight => 3,
        GamepadButton::South => 4,
        GamepadButton::East => 5,
        GamepadButton::North => 6,
        GamepadButton::West => 7,
        GamepadButton::Start => 8,
        GamepadButton::Select => 9,
        GamepadButton::LeftShoulder => 10,
        GamepadButton::RightShoulder => 11,
    }
}

/// Configurable physical-to-logical bindings and repeat behavior.
#[derive(Clone, Debug)]
pub struct GamepadBindings {
    pub buttons: HashMap<GamepadButton, NavigationAction>,
    /// Magnitude below which stick input is ignored. Clamped to `0.0..1.0`.
    pub dead_zone: f32,
    /// Seconds before a held direction starts repeating.
    pub repeat_delay: f32,
    /// Seconds between repeat actions.
    pub repeat_rate: f32,
}

#[derive(Clone, Copy, Debug)]
struct HeldAction {
    next_repeat: f32,
}

/// Converts sampled controller state into discrete navigation actions.
#[derive(Clone, Debug, Default)]
pub struct GamepadNavigation {
    pub bindings: GamepadBindings,
    held: HashMap<NavigationAction, HeldAction>,
}

impl Default for GamepadBindings {
    fn default() -> Self {
        use GamepadButton as B;
        use NavigationAction as A;
        Self {
            buttons: HashMap::from([
                (B::DpadUp, A::Up),
                (B::DpadDown, A::Down),
                (B::DpadLeft, A::Left),
                (B::DpadRight, A::Right),
                (B::South, A::Submit),
                (B::East, A::Cancel),
                (B::LeftShoulder, A::Previous),
                (B::RightShoulder, A::Next),
            ]),
            dead_zone: 0.25,
            repeat_delay: 0.35,
            repeat_rate: 0.09,
        }
    }
}

impl GamepadNavigation {
    pub fn new(bindings: GamepadBindings) -> Self {
        Self {
            bindings,
            held: HashMap::new(),
        }
    }

    /// Translate a sampled controller state. `delta_seconds` is elapsed host
    /// time since the previous sample. Actions are emitted once on press and
    /// then at the configured repeat cadence until released.
    pub fn update(&mut self, state: GamepadState, delta_seconds: f32) -> Vec<NavigationAction> {
        let mut active = BTreeSet::new();
        for (&button, &action) in &self.bindings.buttons {
            if state.is_pressed(button) {
                active.insert(action);
            }
        }
        let dead_zone = self.bindings.dead_zone.clamp(f32::EPSILON, 0.99);
        if state.left_x <= -dead_zone {
            active.insert(NavigationAction::Left);
        }
        if state.left_x >= dead_zone {
            active.insert(NavigationAction::Right);
        }
        if state.left_y <= -dead_zone {
            active.insert(NavigationAction::Up);
        }
        if state.left_y >= dead_zone {
            active.insert(NavigationAction::Down);
        }

        self.held.retain(|action, _| active.contains(action));
        let dt = delta_seconds.clamp(0.0, 1.0);
        let mut out = Vec::new();
        for action in active {
            match self.held.get_mut(&action) {
                None => {
                    self.held.insert(
                        action,
                        HeldAction {
                            next_repeat: self.bindings.repeat_delay.max(0.0),
                        },
                    );
                    out.push(action);
                }
                Some(_)
                    if matches!(action, NavigationAction::Submit | NavigationAction::Cancel) => {}
                Some(held) => {
                    held.next_repeat -= dt;
                    let rate = self.bindings.repeat_rate.max(0.001);
                    while held.next_repeat <= 0.0 {
                        out.push(action);
                        held.next_repeat += rate;
                    }
                }
            }
        }
        out
    }

    pub fn reset(&mut self) {
        self.held.clear();
    }
}

/// Convert one Web Gamepad API snapshot. This deliberately does not access or
/// create any browser UI/DOM elements.
#[cfg(all(feature = "gamepad", target_arch = "wasm32"))]
pub fn web_gamepad_state(gamepad: &wasm_bindgen::JsValue) -> GamepadState {
    let buttons = js_sys::Array::from(&web_get(gamepad, "buttons"));
    let axes = js_sys::Array::from(&web_get(gamepad, "axes"));
    let mut state = GamepadState::default();
    use GamepadButton as B;
    for (index, button) in [
        (0, B::South),
        (1, B::East),
        (2, B::West),
        (3, B::North),
        (4, B::LeftShoulder),
        (5, B::RightShoulder),
        (8, B::Select),
        (9, B::Start),
        (12, B::DpadUp),
        (13, B::DpadDown),
        (14, B::DpadLeft),
        (15, B::DpadRight),
    ] {
        let value = buttons.get(index);
        state.set_button(
            button,
            web_get(&value, "pressed").as_bool().unwrap_or(false),
        );
    }
    state.left_x = axes.get(0).as_f64().unwrap_or(0.0) as f32;
    state.left_y = axes.get(1).as_f64().unwrap_or(0.0) as f32;
    state
}

#[cfg(all(feature = "gamepad", target_arch = "wasm32"))]
fn web_get(value: &wasm_bindgen::JsValue, key: &str) -> wasm_bindgen::JsValue {
    js_sys::Reflect::get(value, &wasm_bindgen::JsValue::from_str(key))
        .unwrap_or(wasm_bindgen::JsValue::UNDEFINED)
}

/// Convert one gilrs gamepad snapshot.
#[cfg(all(
    feature = "gamepad",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub fn gilrs_state(gilrs: &gilrs::Gilrs) -> GamepadState {
    let Some((id, _)) = gilrs.gamepads().find(|(_, gamepad)| gamepad.is_connected()) else {
        return GamepadState::default();
    };
    gilrs_gamepad_state(&gilrs.gamepad(id))
}

#[cfg(all(
    feature = "gamepad",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
fn gilrs_gamepad_state(pad: &gilrs::Gamepad<'_>) -> GamepadState {
    use gilrs::{Axis, Button};
    let mut state = GamepadState::default();
    for (source, dest) in [
        (Button::DPadUp, GamepadButton::DpadUp),
        (Button::DPadDown, GamepadButton::DpadDown),
        (Button::DPadLeft, GamepadButton::DpadLeft),
        (Button::DPadRight, GamepadButton::DpadRight),
        (Button::South, GamepadButton::South),
        (Button::East, GamepadButton::East),
        (Button::North, GamepadButton::North),
        (Button::West, GamepadButton::West),
        (Button::LeftTrigger, GamepadButton::LeftShoulder),
        (Button::RightTrigger, GamepadButton::RightShoulder),
        (Button::Start, GamepadButton::Start),
        (Button::Select, GamepadButton::Select),
    ] {
        state.set_button(dest, pad.is_pressed(source));
    }
    state.left_x = pad.value(Axis::LeftStickX);
    state.left_y = -pad.value(Axis::LeftStickY);
    state
}

/// Desktop controller poller backed by gilrs. Create one per Solite instance
/// and call [`Self::poll`] from the host's frame/update loop. The poller owns
/// its gilrs context and consumes its events, so do not also poll that context
/// elsewhere. The first connected controller is used; disconnect resets held
/// repeat state, and a newly connected controller starts cleanly.
#[cfg(all(
    feature = "gamepad",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub struct GamepadPoller {
    gilrs: gilrs::Gilrs,
    navigation: GamepadNavigation,
    active_id: Option<gilrs::GamepadId>,
}

#[cfg(all(
    feature = "gamepad",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
impl GamepadPoller {
    pub fn new() -> Result<Self, gilrs::Error> {
        Ok(Self {
            gilrs: gilrs::Gilrs::new()?,
            navigation: GamepadNavigation::default(),
            active_id: None,
        })
    }

    pub fn with_navigation(navigation: GamepadNavigation) -> Result<Self, gilrs::Error> {
        Ok(Self {
            gilrs: gilrs::Gilrs::new()?,
            navigation,
            active_id: None,
        })
    }

    pub fn navigation(&self) -> &GamepadNavigation {
        &self.navigation
    }
    pub fn navigation_mut(&mut self) -> &mut GamepadNavigation {
        &mut self.navigation
    }

    pub fn poll(&mut self, delta_seconds: f32) -> Vec<NavigationAction> {
        while self.gilrs.next_event().is_some() {}
        let selected = self
            .active_id
            .filter(|id| self.gilrs.gamepad(*id).is_connected())
            .or_else(|| {
                self.gilrs
                    .gamepads()
                    .find(|(_, pad)| pad.is_connected())
                    .map(|(id, _)| id)
            });
        if selected != self.active_id {
            self.navigation.reset();
            self.active_id = selected;
        }
        let Some(id) = selected else {
            return Vec::new();
        };
        let state = gilrs_gamepad_state(&self.gilrs.gamepad(id));
        self.navigation.update(state, delta_seconds)
    }
}

/// Browser controller poller backed by `navigator.getGamepads()`. Call
/// [`Self::poll`] once per animation/game frame. It uses browser controller
/// state only and does not query or mutate the page DOM.
#[cfg(all(feature = "gamepad", target_arch = "wasm32"))]
pub struct GamepadPoller {
    navigation: GamepadNavigation,
    active_index: Option<i32>,
}

#[cfg(all(feature = "gamepad", target_arch = "wasm32"))]
impl GamepadPoller {
    pub fn new() -> Self {
        Self::with_navigation(GamepadNavigation::default())
    }
    pub fn with_navigation(navigation: GamepadNavigation) -> Self {
        Self {
            navigation,
            active_index: None,
        }
    }
    pub fn navigation(&self) -> &GamepadNavigation {
        &self.navigation
    }
    pub fn navigation_mut(&mut self) -> &mut GamepadNavigation {
        &mut self.navigation
    }

    /// Poll connected browser gamepads. Returns no actions when the Gamepad
    /// API is unavailable or no controller is connected.
    pub fn poll(&mut self, delta_seconds: f32) -> Vec<NavigationAction> {
        use wasm_bindgen::JsCast;
        let Some(window) = web_sys::window() else {
            return self.disconnected();
        };
        let navigator = window.navigator();
        let get_gamepads = web_get(navigator.as_ref(), "getGamepads");
        let Ok(get_gamepads) = get_gamepads.dyn_into::<js_sys::Function>() else {
            return self.disconnected();
        };
        let Ok(pads) = get_gamepads.call0(navigator.as_ref()) else {
            return self.disconnected();
        };
        let pads = js_sys::Array::from(&pads);
        let selected = (0..pads.length())
            .map(|i| pads.get(i))
            .find(|pad| web_get(pad, "connected").as_bool().unwrap_or(false));
        let Some(pad) = selected else {
            return self.disconnected();
        };
        let index = web_get(&pad, "index").as_f64().unwrap_or(-1.0) as i32;
        if self.active_index != Some(index) {
            self.navigation.reset();
            self.active_index = Some(index);
        }
        self.navigation
            .update(web_gamepad_state(&pad), delta_seconds)
    }

    fn disconnected(&mut self) -> Vec<NavigationAction> {
        if self.active_index.take().is_some() {
            self.navigation.reset();
        }
        Vec::new()
    }
}

/// Convert a Bevy gamepad component already updated by Bevy's input plugin.
/// This reads the world's existing state and never creates a second poller.
#[cfg(feature = "bevy")]
pub fn bevy_gamepad_state(gamepad: &bevy::input::gamepad::Gamepad) -> GamepadState {
    use bevy::input::gamepad::GamepadButton as B;
    let mut state = GamepadState::default();
    for (source, dest) in [
        (B::DPadUp, GamepadButton::DpadUp),
        (B::DPadDown, GamepadButton::DpadDown),
        (B::DPadLeft, GamepadButton::DpadLeft),
        (B::DPadRight, GamepadButton::DpadRight),
        (B::South, GamepadButton::South),
        (B::East, GamepadButton::East),
        (B::North, GamepadButton::North),
        (B::West, GamepadButton::West),
        (B::Start, GamepadButton::Start),
        (B::Select, GamepadButton::Select),
        (B::LeftTrigger, GamepadButton::LeftShoulder),
        (B::RightTrigger, GamepadButton::RightShoulder),
    ] {
        state.set_button(dest, gamepad.pressed(source));
    }
    let stick = gamepad.left_stick();
    state.left_x = stick.x;
    // Bevy reports positive Y up; GamepadState convention is positive Y down.
    state.left_y = -stick.y;
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NavigationAction as A;

    #[test]
    fn defaults_map_dpad_stick_submit_and_cancel() {
        let mut nav = GamepadNavigation::default();
        let mut state = GamepadState::default();
        state.set_button(GamepadButton::DpadUp, true);
        state.set_button(GamepadButton::South, true);
        state.left_x = -0.8;
        assert_eq!(
            nav.update(state, 0.016)
                .into_iter()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([A::Up, A::Left, A::Submit])
        );
        let mut released = GamepadState::default();
        released.set_button(GamepadButton::East, true);
        assert_eq!(nav.update(released, 0.016), vec![A::Cancel]);
    }

    #[test]
    fn dead_zone_and_repeat_are_configurable() {
        let mut nav = GamepadNavigation::default();
        nav.bindings.dead_zone = 0.5;
        nav.bindings.repeat_delay = 0.2;
        nav.bindings.repeat_rate = 0.1;
        let mut state = GamepadState::default();
        state.left_y = -0.4;
        assert!(nav.update(state, 0.0).is_empty());
        state.left_y = -0.9;
        assert_eq!(nav.update(state, 0.0), vec![A::Up]);
        assert!(nav.update(state, 0.15).is_empty());
        assert_eq!(nav.update(state, 0.06), vec![A::Up]);
        assert_eq!(nav.update(state, 0.21), vec![A::Up, A::Up]);
        assert!(nav.update(GamepadState::default(), 1.0).is_empty());
    }
}
