//! winit integration: forward winit `WindowEvent`s into an [`Instance`].
//!
//! Enabled with the `winit` cargo feature. Hosts that drive an instance from
//! a `winit::application::ApplicationHandler` can replace ~80 lines of
//! per-example boilerplate (keyboard translation, mouse-button translation,
//! cursor tracking, modifier tracking) with:
//!
//! ```ignore
//! use solite::winit::WinitBridge;
//!
//! struct App { instance: Instance, bridge: WinitBridge, window: Window }
//!
//! impl ApplicationHandler for App {
//!     fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
//!         let r = self.bridge.handle_for_window(&self.window, &mut self.instance, &ev);
//!         if r.close_requested { el.exit(); }
//!         if r.needs_redraw || r.jobs_pending { self.window.request_redraw(); }
//!     }
//! }
//! ```
//!
//! Forward `RedrawRequested` before drawing. An event loop that sleeps between
//! frames should also include [`WinitBridge::next_pointer_poll_deadline`] in its
//! wake schedule. On that wake, call [`WinitBridge::poll_pointer`] and request a
//! redraw if it reports one.
//!
//! Behaviors handled:
//! - HiDPI: when the host sets the scale factor (via
//!   [`WinitBridge::set_scale_factor`] / [`with_scale_factor`], or
//!   automatically on `ScaleFactorChanged`), the bridge converts physical
//!   pointer/touch positions and `Resized` sizes into the logical pixels the
//!   instance uses. Hosts no longer hand-roll `position / scale`; they can also
//!   call [`WinitBridge::to_logical_size`] / [`scale_factor`] for instance
//!   creation. Defaults to `1.0` (no scaling) so existing 1:1 hosts are
//!   unaffected.
//! - Modifier state (`ModifiersChanged`) is tracked internally so the host
//!   doesn't have to thread it through every key event.
//! - Cursor position (`CursorMoved`) is tracked so mouse-button and wheel
//!   events know where they happened.
//! - Logical key + text → browser `KeyboardEvent.key` translation runs
//!   through [`key_to_string`], which correctly returns `"Tab"` (not `"\t"`)
//!   for named keys.
//! - `MouseInput` is split into `MouseEvent::Down` / `Up` for the focused
//!   button.
//! - `MouseWheel` is forwarded with both line- and pixel-delta units
//!   converted to pixels (with a default 16-px line height).
//! - `CursorLeft` clears hover state.
//! - `Resized` resizes the instance.
//!
//! Text hosts should call [`WinitBridge::sync_ime_window`] after each forwarded
//! input event. It enables/disables the platform IME from the focused control,
//! applies the cursor rectangle in physical pixels, and returns its
//! [`TextInputPurpose`]. `WindowEvent::Ime` edits are forwarded as
//! [`TextInputEvent`] with winit's byte-indexed preedit cursor unchanged. While
//! native IME mode is active, printable `KeyboardInput` text is suppressed so
//! a commit is not inserted twice; named keys such as arrows and Enter still
//! reach Solite. Hosts can query [`WinitEventTarget::text_input_state`] to
//! inspect the current purpose, caret, and surrounding text.

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{ImePurpose, Window};

#[cfg(feature = "a11y")]
use crate::TickResult;
use crate::instance::Instance;
use crate::scene::Scene;
use crate::viewport::ViewportEnvironment;
use crate::{
    InputError, InputResult, KeyboardEvent, MouseButton, MouseEvent, TextInputEvent,
    TextInputPurpose, TextInputState, TouchEvent, TouchPhase,
};
use web_time::{Duration, Instant};

/// Anything that can absorb mouse + keyboard events from the bridge. Both
/// [`Instance`] (single render target) and [`Scene`] (multi-surface
/// composition) implement this so the same bridge can drive either.
pub trait WinitEventTarget {
    fn dispatch_mouse(
        &mut self,
        x: f32,
        y: f32,
        event: MouseEvent,
    ) -> Result<InputResult, InputError>;
    fn dispatch_key_down(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError>;
    fn dispatch_key_up(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError>;
    /// Targets without text fields can leave IME input to the host.
    fn dispatch_text_input(&mut self, _event: TextInputEvent) -> Result<InputResult, InputError> {
        Ok(InputResult::default())
    }
    fn text_input_state(&mut self) -> Result<Option<TextInputState>, InputError> {
        Ok(None)
    }
    fn cursor_icon(&mut self) -> Result<Option<crate::CursorIcon>, InputError> {
        Ok(None)
    }
    fn cancel_pointers(&mut self) -> Result<InputResult, InputError>;
    /// Forward a single-finger touch event. The default implementation maps
    /// touch onto the mouse pipeline (Started→Down, Moved→Move, Ended
    /// →Up) so any target gets basic touch-as-pointer for free. [`Instance`]
    /// overrides this with full tap/pan/momentum gesture handling.
    fn dispatch_touch(&mut self, event: TouchEvent) -> Result<InputResult, InputError> {
        let TouchEvent { x, y, phase, .. } = event;
        match phase {
            TouchPhase::Started => self.dispatch_mouse(
                x,
                y,
                MouseEvent::Down {
                    x,
                    y,
                    button: MouseButton::Left,
                },
            ),
            TouchPhase::Moved => self.dispatch_mouse(x, y, MouseEvent::Move { x, y }),
            TouchPhase::Cancelled => self.cancel_pointers(),
            TouchPhase::Ended => self.dispatch_mouse(
                x,
                y,
                MouseEvent::Up {
                    x,
                    y,
                    button: MouseButton::Left,
                },
            ),
        }
    }
    /// Optional: resize the underlying render target. The default does
    /// nothing — implementations that need bespoke layout (like multi-
    /// surface scenes) should handle Resized themselves.
    fn resize(&mut self, _width: u32, _height: u32) {}
    /// Optional: apply a complete viewport environment. The default keeps
    /// existing targets source-compatible by falling back to size-only resize.
    fn set_viewport_environment(&mut self, environment: ViewportEnvironment) {
        self.resize(environment.logical_width, environment.logical_height);
    }
    /// Resize from a window event, which supplies dimensions and scale only.
    fn resize_with_scale_factor(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.set_viewport_environment(ViewportEnvironment::new(width, height, scale_factor));
    }
}

impl WinitEventTarget for Instance {
    fn dispatch_mouse(
        &mut self,
        x: f32,
        y: f32,
        event: MouseEvent,
    ) -> Result<InputResult, InputError> {
        Instance::dispatch_mouse(self, x, y, event)
    }
    fn dispatch_key_down(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        Instance::dispatch_key_down(self, event)
    }
    fn dispatch_key_up(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        Instance::dispatch_key_up(self, event)
    }
    fn dispatch_text_input(&mut self, event: TextInputEvent) -> Result<InputResult, InputError> {
        Instance::dispatch_text_input(self, event)
    }
    fn text_input_state(&mut self) -> Result<Option<TextInputState>, InputError> {
        Instance::text_input_state(self)
    }
    fn cursor_icon(&mut self) -> Result<Option<crate::CursorIcon>, InputError> {
        Instance::cursor_icon(self)
    }
    fn dispatch_touch(&mut self, event: TouchEvent) -> Result<InputResult, InputError> {
        Instance::dispatch_touch(self, event)
    }
    fn cancel_pointers(&mut self) -> Result<InputResult, InputError> {
        Instance::cancel_pointers(self)
    }
    fn resize(&mut self, width: u32, height: u32) {
        Instance::resize(self, width, height);
    }
    fn set_viewport_environment(&mut self, environment: ViewportEnvironment) {
        Instance::set_viewport_environment(self, environment);
    }
    fn resize_with_scale_factor(&mut self, width: u32, height: u32, scale_factor: f64) {
        Instance::resize_with_scale_factor(self, width, height, scale_factor);
    }
}

impl<T> WinitEventTarget for Scene<T> {
    fn dispatch_mouse(
        &mut self,
        x: f32,
        y: f32,
        event: MouseEvent,
    ) -> Result<InputResult, InputError> {
        Scene::dispatch_mouse(self, x, y, event)
    }
    fn dispatch_key_down(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        Scene::dispatch_key_down(self, event)
    }
    fn dispatch_key_up(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        Scene::dispatch_key_up(self, event)
    }
    fn dispatch_text_input(&mut self, event: TextInputEvent) -> Result<InputResult, InputError> {
        Scene::dispatch_text_input(self, event)
    }
    fn text_input_state(&mut self) -> Result<Option<TextInputState>, InputError> {
        Scene::text_input_state(self)
    }
    fn cursor_icon(&mut self) -> Result<Option<crate::CursorIcon>, InputError> {
        let Some(id) = self.hovered_surface() else {
            return Ok(None);
        };
        match self
            .surfaces_mut()
            .iter_mut()
            .find(|surface| surface.id == id)
        {
            Some(surface) => surface.instance.cursor_icon(),
            None => Ok(None),
        }
    }
    fn dispatch_touch(&mut self, event: TouchEvent) -> Result<InputResult, InputError> {
        self.dispatch_pointer(event.into())
    }
    fn cancel_pointers(&mut self) -> Result<InputResult, InputError> {
        Scene::cancel_pointers(self)
    }
    // No `resize` — `Scene` lays out per-surface; the host owns that policy.
}

/// Approximate pixel height of a single line of text. Used to convert
/// `MouseScrollDelta::LineDelta` into pixel deltas for instances that don't
/// distinguish the two.
const LINE_HEIGHT_PX: f32 = 16.0;

/// Tracks primary mouse input for winit hosts that handle their own hit testing.
/// On macOS, call [`Self::poll`] each frame to handle delayed window events.
#[derive(Default)]
pub struct WinitPrimaryButton {
    down: bool,
    #[cfg(target_os = "macos")]
    hardware_down: bool,
    #[cfg(target_os = "macos")]
    awaiting_window_press: bool,
}

impl WinitPrimaryButton {
    /// Reconcile a winit primary button event with any transition already sampled.
    pub fn handle(&mut self, state: ElementState) -> Option<ElementState> {
        #[cfg(target_os = "macos")]
        {
            if state == ElementState::Released && self.hardware_down && macos_primary_button_down()
            {
                return None;
            }
            if std::mem::take(&mut self.awaiting_window_press) && state == ElementState::Pressed {
                return None;
            }
        }
        self.transition(state == ElementState::Pressed)
    }

    /// Sample the primary mouse button. Start a press only when the focused
    /// window accepts input at the current pointer position.
    pub fn poll(&mut self, accepts_press: bool) -> Option<ElementState> {
        #[cfg(target_os = "macos")]
        {
            return self.sample_hardware(macos_primary_button_down(), accepts_press);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = accepts_press;
            None
        }
    }

    #[cfg(target_os = "macos")]
    fn sample_hardware(&mut self, down: bool, accepts_press: bool) -> Option<ElementState> {
        if std::mem::replace(&mut self.hardware_down, down) == down {
            return None;
        }
        if !down {
            return self.transition(false);
        }
        if accepts_press && !self.down {
            self.awaiting_window_press = true;
            return self.transition(true);
        }
        None
    }

    /// Release the button when the window loses focus or is suspended.
    pub fn reset(&mut self) -> Option<ElementState> {
        #[cfg(target_os = "macos")]
        {
            self.awaiting_window_press = false;
            self.hardware_down = macos_primary_button_down();
        }
        self.transition(false)
    }

    fn transition(&mut self, down: bool) -> Option<ElementState> {
        (std::mem::replace(&mut self.down, down) != down).then_some(if down {
            ElementState::Pressed
        } else {
            ElementState::Released
        })
    }
}

#[cfg(target_os = "macos")]
fn macos_primary_button_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceButtonState(state_id: i32, button: u32) -> bool;
    }

    // SAFETY: These are CoreGraphics's HID system state ID and left button ID.
    unsafe { CGEventSourceButtonState(1, 0) }
}

/// Stateful bridge that owns modifier + cursor state and forwards winit
/// `WindowEvent`s into an [`Instance`].
///
/// Cheap to construct; one bridge per window. Not `Send`/`Sync` because it
/// holds references to the same instance that lives on the render thread.
pub struct WinitBridge {
    /// Currently-held modifier keys. Updated on `ModifiersChanged`.
    modifiers: ModifiersState,
    /// Last known cursor position in **logical** (scale-divided) coordinates —
    /// the same space the instance lays out in.
    cursor: (f32, f32),
    cursor_inside: bool,
    focused: bool,
    ime_active: bool,
    ime_composing: bool,
    primary_button: WinitPrimaryButton,
    /// Device pixel ratio. Pointer/touch positions and `Resized` sizes arrive
    /// from winit in physical pixels; the bridge divides by this to hand the
    /// instance logical coordinates. Defaults to `1.0` (no scaling), so hosts
    /// that don't call [`set_scale_factor`](Self::set_scale_factor) keep the
    /// previous 1:1 behavior. Updated automatically on `ScaleFactorChanged`.
    scale: f64,
}

impl Default for WinitBridge {
    fn default() -> Self {
        Self {
            modifiers: ModifiersState::empty(),
            cursor: (0.0, 0.0),
            cursor_inside: false,
            focused: false,
            ime_active: false,
            ime_composing: false,
            primary_button: WinitPrimaryButton::default(),
            scale: 1.0,
        }
    }
}

/// Native IME configuration derived from the currently focused text control.
/// Cursor coordinates and extent are physical window pixels for winit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WinitImeState {
    pub purpose: TextInputPurpose,
    pub cursor_position: PhysicalPosition<f64>,
    pub cursor_size: PhysicalSize<f64>,
}

/// Outcome of forwarding a single winit event.
#[derive(Debug, Clone, Copy, Default)]
pub struct WinitForward {
    /// Instance reported that the next paint will change something. Hosts
    /// usually translate this into `Window::request_redraw()`.
    pub needs_redraw: bool,
    /// JS still has queued microtasks. Hosts should schedule another tick
    /// soon (typically same as `request_redraw`).
    pub jobs_pending: bool,
    /// `CloseRequested` was observed. Hosts usually translate this into
    /// `EventLoop::exit()`.
    pub close_requested: bool,
    pub consumed: bool,
    pub error: Option<InputError>,
}

impl WinitForward {
    fn from_result(result: Result<InputResult, InputError>) -> Self {
        match result {
            Ok(r) => Self {
                needs_redraw: r.needs_paint,
                jobs_pending: r.jobs_pending,
                consumed: r.consumed,
                ..Self::default()
            },
            Err(error) => Self {
                error: Some(error),
                ..Self::default()
            },
        }
    }
}

/// Reusable scheduler for wake-ups in `ApplicationHandler::about_to_wait`.
///
/// Winit apps that depend on external non-event sources (file watchers,
/// background async work, debuggers) can use this helper to wake the event
/// loop at a fixed cadence while still honoring cursor-blink deadlines.
#[derive(Debug, Clone, Copy)]
pub struct WinitPollScheduler {
    interval: Duration,
    next_poll: Instant,
    enabled: bool,
}

impl WinitPollScheduler {
    pub fn with_interval(interval: Duration) -> Self {
        Self {
            interval,
            next_poll: Instant::now() + interval,
            enabled: false,
        }
    }

    pub fn with_default_interval() -> Self {
        Self::with_interval(Duration::from_millis(50))
    }

    /// Enable/disable the periodic polling path. Disabled scheduler does not
    /// influence control-flow or polling decisions.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Return true when enough idle time has elapsed since the last poll.
    /// Call this from `about_to_wait`, and on a `true` return value run your
    /// non-event-driven poll step (e.g. `FileWatch::poll`).
    pub fn should_poll(&mut self) -> bool {
        if !self.enabled {
            return false;
        }

        let now = Instant::now();
        if now < self.next_poll {
            return false;
        }
        self.next_poll = now + self.interval;
        true
    }

    /// Set the event-loop control flow so that we wake at the earlier of the
    /// next blink deadline and the next scheduled poll tick.
    ///
    /// If the scheduler is disabled and no blink deadline exists, this falls
    /// back to `ControlFlow::Wait`.
    pub fn set_next_wakeup(&mut self, event_loop: &ActiveEventLoop, next_blink: Option<Instant>) {
        if !self.enabled {
            event_loop.set_control_flow(match next_blink {
                Some(deadline) => ControlFlow::WaitUntil(deadline),
                None => ControlFlow::Wait,
            });
            return;
        }

        let deadline = match next_blink {
            Some(blink) => self.next_poll.min(blink),
            None => self.next_poll,
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
    }
}

impl WinitBridge {
    /// Fresh bridge with empty modifier state and a `(0, 0)` cursor.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reflect the host's current modifier mask. Hosts that get
    /// modifier state from somewhere other than `ModifiersChanged`
    /// (touch-bar, virtual keyboard) can set it directly.
    pub fn set_modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// Read the currently-held modifier mask.
    pub fn modifiers(&self) -> ModifiersState {
        self.modifiers
    }

    /// Builder form of [`set_scale_factor`](Self::set_scale_factor).
    pub fn with_scale_factor(mut self, scale: f64) -> Self {
        self.set_scale_factor(scale);
        self
    }

    /// Set the device pixel ratio (`window.scale_factor()`). The bridge then
    /// converts incoming physical pointer/touch positions and `Resized` sizes
    /// into the logical pixels the instance uses, so hosts no longer hand-roll
    /// `position / scale`. Non-finite or non-positive values are ignored
    /// (scale stays unchanged). Call this once after creating the window and
    /// whenever the scale changes (the bridge also tracks `ScaleFactorChanged`
    /// automatically when those events are forwarded to [`handle`](Self::handle)).
    pub fn set_scale_factor(&mut self, scale: f64) {
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
    }

    /// Current device pixel ratio. Pass this to
    /// [`InstanceConfig::scale_factor`](crate::InstanceConfig) when creating an
    /// instance so its texture is allocated at the right physical resolution.
    pub fn scale_factor(&self) -> f64 {
        self.scale
    }

    /// Convert a physical surface size (e.g. from `WindowEvent::Resized` or
    /// `gpu.config`) into the logical size to pass to
    /// [`Instance::resize`](crate::Instance::resize). Each axis is clamped to a
    /// minimum of 1 and rounded to the nearest pixel.
    pub fn to_logical_size(&self, physical_width: u32, physical_height: u32) -> (u32, u32) {
        (
            ((physical_width as f64) / self.scale).max(1.0).round() as u32,
            ((physical_height as f64) / self.scale).max(1.0).round() as u32,
        )
    }

    /// Build a baseline viewport environment from a physical surface size.
    ///
    /// Mobile hosts should usually start with this and then layer in safe-area,
    /// keyboard, color-scheme, and text-scale values from native APIs.
    pub fn viewport_environment_for_physical_size(
        &self,
        physical_width: u32,
        physical_height: u32,
    ) -> ViewportEnvironment {
        ViewportEnvironment::from_physical_size(physical_width, physical_height, self.scale)
    }

    /// Convert a physical window-local position into logical (CSS) pixels.
    pub fn to_logical_pos(&self, x: f64, y: f64) -> (f32, f32) {
        ((x / self.scale) as f32, (y / self.scale) as f32)
    }

    /// Read the last known cursor position.
    pub fn cursor(&self) -> (f32, f32) {
        self.cursor
    }

    /// Forward a window event and synchronize the native cursor or browser canvas cursor.
    pub fn handle_for_window(
        &mut self,
        window: &Window,
        target: &mut impl WinitEventTarget,
        event: &WindowEvent,
    ) -> WinitForward {
        let result = self.handle(target, event);
        match event {
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } => {
                self.sync_cursor(window, target);
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) => {
                window.set_cursor(crate::CursorIcon::Default);
            }
            _ => {}
        }
        result
    }

    /// Apply the target's current cursor to the window.
    pub fn sync_cursor(&self, window: &Window, target: &mut impl WinitEventTarget) {
        if let Ok(icon) = target.cursor_icon() {
            window.set_cursor(icon.unwrap_or_default());
        }
    }

    /// Return the focused text control's purpose and native cursor rectangle.
    /// The rectangle is converted from Solite logical pixels to winit's
    /// physical window coordinates.
    pub fn ime_state(
        &self,
        target: &mut impl WinitEventTarget,
    ) -> Result<Option<WinitImeState>, InputError> {
        Ok(target
            .text_input_state()?
            .map(|state| winit_ime_state(self.scale, state)))
    }

    /// Synchronize the native window's IME permission and candidate cursor.
    /// Call after forwarding input that can change text focus or caret position.
    /// `None` disables native IME input until a text field is focused again.
    pub fn sync_ime_window(
        &self,
        window: &Window,
        target: &mut impl WinitEventTarget,
    ) -> Result<Option<WinitImeState>, InputError> {
        let state = if self.focused {
            self.ime_state(target)?
        } else {
            None
        };
        window.set_ime_allowed(state.is_some());
        if let Some(state) = state {
            window.set_ime_purpose(if state.purpose == TextInputPurpose::Password {
                ImePurpose::Password
            } else {
                ImePurpose::Normal
            });
            window.set_ime_cursor_area(state.cursor_position, state.cursor_size);
        }
        Ok(state)
    }

    /// Wake an idle winit event loop to sample a held button on macOS.
    pub fn next_pointer_poll_deadline(&self) -> Option<Instant> {
        (cfg!(target_os = "macos")
            && self.focused
            && (self.cursor_inside || self.primary_button.down))
            .then(|| Instant::now() + Duration::from_millis(16))
    }

    /// Sample a primary button transition without drawing. Timer driven hosts
    /// can call this when the pointer poll deadline expires.
    pub fn poll_pointer(&mut self, target: &mut impl WinitEventTarget) -> WinitForward {
        let state = self.primary_button.poll(self.focused && self.cursor_inside);
        self.forward_primary_button(target, state)
    }

    /// Forward one winit `WindowEvent` into `target`. See module docs.
    pub fn handle(
        &mut self,
        target: &mut impl WinitEventTarget,
        event: &WindowEvent,
    ) -> WinitForward {
        match event {
            WindowEvent::RedrawRequested => self.poll_pointer(target),
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
                if !focused {
                    self.primary_button.reset();
                    self.modifiers = ModifiersState::empty();
                    let mut result = target.cancel_pointers();
                    if self.ime_composing {
                        result = merge_input_results(
                            result,
                            target.dispatch_text_input(TextInputEvent::Cancel),
                        );
                    }
                    self.ime_active = false;
                    self.ime_composing = false;
                    WinitForward::from_result(result)
                } else {
                    WinitForward::default()
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                WinitForward::default()
            }
            WindowEvent::CloseRequested => WinitForward {
                close_requested: true,
                ..WinitForward::default()
            },
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.set_scale_factor(*scale_factor);
                WinitForward {
                    needs_redraw: true,
                    ..WinitForward::default()
                }
            }
            WindowEvent::Moved(_) => WinitForward {
                needs_redraw: true,
                ..WinitForward::default()
            },
            WindowEvent::Resized(size) => {
                // The instance lays out in logical pixels; convert before
                // resizing. Hosts that also own a GPU surface still configure
                // it at the physical `size` themselves.
                let (width, height) = self.to_logical_size(size.width, size.height);
                target.resize_with_scale_factor(width, height, self.scale_factor());
                WinitForward {
                    needs_redraw: true,
                    ..WinitForward::default()
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_inside = true;
                self.cursor = self.to_logical_pos(position.x, position.y);
                let r = target.dispatch_mouse(
                    self.cursor.0,
                    self.cursor.1,
                    MouseEvent::Move {
                        x: self.cursor.0,
                        y: self.cursor.1,
                    },
                );
                WinitForward::from_result(r)
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_inside = false;
                // Move pointer offscreen so blitz clears `:hover`.
                let r = target.dispatch_mouse(-1.0, -1.0, MouseEvent::Move { x: -1.0, y: -1.0 });
                WinitForward::from_result(r)
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(btn) = winit_to_solite_button(*button) else {
                    return WinitForward::default();
                };
                if btn == MouseButton::Left {
                    let state = self.primary_button.handle(*state);
                    return self.forward_primary_button(target, state);
                }
                let (x, y) = self.cursor;
                let mouse_event = match state {
                    ElementState::Pressed => MouseEvent::Down { x, y, button: btn },
                    ElementState::Released => MouseEvent::Up { x, y, button: btn },
                };
                let r = target.dispatch_mouse(x, y, mouse_event);
                WinitForward::from_result(r)
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * LINE_HEIGHT_PX, y * LINE_HEIGHT_PX),
                    MouseScrollDelta::PixelDelta(PhysicalPosition { x, y }) => {
                        (*x as f32, *y as f32)
                    }
                };
                let (x, y) = self.cursor;
                let r = target.dispatch_mouse(
                    x,
                    y,
                    MouseEvent::Wheel {
                        x,
                        y,
                        delta_x: dx,
                        delta_y: dy,
                    },
                );
                WinitForward::from_result(r)
            }
            WindowEvent::KeyboardInput { event, .. } => self.handle_key_event(target, event),
            WindowEvent::Ime(event) => self.handle_ime_event(target, event),
            WindowEvent::Touch(touch) => {
                let (x, y) = self.to_logical_pos(touch.location.x, touch.location.y);
                self.cursor = (x, y);
                let phase = match touch.phase {
                    winit::event::TouchPhase::Started => TouchPhase::Started,
                    winit::event::TouchPhase::Moved => TouchPhase::Moved,
                    winit::event::TouchPhase::Ended => TouchPhase::Ended,
                    winit::event::TouchPhase::Cancelled => TouchPhase::Cancelled,
                };
                let r = target.dispatch_touch(TouchEvent {
                    id: touch.id,
                    phase,
                    x,
                    y,
                });
                WinitForward::from_result(r)
            }
            _ => WinitForward::default(),
        }
    }

    fn forward_primary_button(
        &self,
        target: &mut impl WinitEventTarget,
        state: Option<ElementState>,
    ) -> WinitForward {
        let (x, y) = self.cursor;
        let button = MouseButton::Left;
        let event = match state {
            Some(ElementState::Pressed) => MouseEvent::Down { x, y, button },
            Some(ElementState::Released) => MouseEvent::Up { x, y, button },
            None => return WinitForward::default(),
        };
        WinitForward::from_result(target.dispatch_mouse(x, y, event))
    }

    fn handle_key_event(
        &mut self,
        target: &mut impl WinitEventTarget,
        event: &KeyEvent,
    ) -> WinitForward {
        let key = key_to_dispatch(
            &event.logical_key,
            event.text.as_deref(),
            self.ime_composing,
            self.modifiers.control_key() || self.modifiers.super_key(),
        );
        let code = match &event.physical_key {
            PhysicalKey::Code(code) => format!("{code:?}"),
            _ => String::new(),
        };
        let kb_event = KeyboardEvent {
            key,
            code,
            key_code: 0,
            repeat: event.repeat,
            shift_key: self.modifiers.shift_key(),
            ctrl_key: self.modifiers.control_key(),
            alt_key: self.modifiers.alt_key(),
            meta_key: self.modifiers.super_key(),
        };
        let r = match event.state {
            ElementState::Pressed => target.dispatch_key_down(kb_event),
            ElementState::Released => target.dispatch_key_up(kb_event),
        };
        WinitForward::from_result(r)
    }

    fn handle_ime_event(
        &mut self,
        target: &mut impl WinitEventTarget,
        event: &Ime,
    ) -> WinitForward {
        match event {
            Ime::Enabled => {
                self.ime_active = true;
                WinitForward::default()
            }
            Ime::Preedit(text, _) => {
                self.ime_active = true;
                self.ime_composing = !text.is_empty();
                WinitForward::from_result(
                    target.dispatch_text_input(text_event_from_winit_ime(event).unwrap()),
                )
            }
            Ime::Commit(_) => {
                self.ime_active = true;
                self.ime_composing = false;
                WinitForward::from_result(
                    target.dispatch_text_input(text_event_from_winit_ime(event).unwrap()),
                )
            }
            Ime::Disabled => {
                self.ime_active = false;
                let cancel = std::mem::replace(&mut self.ime_composing, false);
                if cancel {
                    WinitForward::from_result(target.dispatch_text_input(TextInputEvent::Cancel))
                } else {
                    WinitForward::default()
                }
            }
        }
    }
}

fn merge_input_results(
    first: Result<InputResult, InputError>,
    second: Result<InputResult, InputError>,
) -> Result<InputResult, InputError> {
    match (first, second) {
        (Ok(a), Ok(b)) => Ok(a.merge(b)),
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

fn key_to_dispatch(key: &Key, text: Option<&str>, ime_composing: bool, shortcut: bool) -> String {
    if ime_composing
        && !shortcut
        && (text.is_some() || matches!(key, Key::Character(_) | Key::Dead(_)))
    {
        String::new()
    } else {
        key_to_string(key, if shortcut { None } else { text })
    }
}

fn text_event_from_winit_ime(event: &Ime) -> Option<TextInputEvent> {
    match event {
        Ime::Preedit(text, cursor) => Some(TextInputEvent::Preedit {
            text: text.clone(),
            cursor: *cursor,
        }),
        Ime::Commit(text) => Some(TextInputEvent::Commit(text.clone())),
        Ime::Enabled | Ime::Disabled => None,
    }
}

fn winit_ime_state(scale: f64, state: TextInputState) -> WinitImeState {
    WinitImeState {
        purpose: state.purpose,
        cursor_position: PhysicalPosition::new(
            (state.caret.x as f64 * scale).round(),
            (state.caret.y as f64 * scale).round(),
        ),
        cursor_size: PhysicalSize::new(
            (state.caret.width as f64 * scale).round().max(1.0),
            (state.caret.height as f64 * scale).round().max(1.0),
        ),
    }
}

/// Screen-reader bridge: a thin wrapper over [`accesskit_winit::Adapter`] that
/// pushes solite's enriched accessibility tree to the OS and routes assistive-
/// technology action requests back into an [`Instance`].
///
/// The host owns it (the adapter needs the winit `Window` + an event-loop
/// proxy). Construct it **before the window is first shown** (create the window
/// invisible, build the adapter, then make it visible). Typical wiring:
///
/// ```ignore
/// // A user-event type the adapter can post into:
/// enum UserEvent { A11y(accesskit_winit::Event) }
/// impl From<accesskit_winit::Event> for UserEvent {
///     fn from(e: accesskit_winit::Event) -> Self { UserEvent::A11y(e) }
/// }
///
/// // On window creation:
/// let mut a11y = A11yAdapter::new(event_loop, &window, proxy.clone());
///
/// // In window_event, before handling: feed winit events to the adapter,
/// // and after a tick that paints: a11y.update(&instance).
/// a11y.process_event(&window, &event);
///
/// // In user_event: route AccessKit requests into the instance.
/// if let UserEvent::A11y(e) = user_event {
///     if let Some(_tick) = a11y.handle_window_event(&mut instance, &e.window_event) {
///         window.request_redraw();
///     }
/// }
/// ```
#[cfg(feature = "a11y")]
pub struct A11yAdapter {
    adapter: accesskit_winit::Adapter,
}

#[cfg(feature = "a11y")]
impl A11yAdapter {
    /// Create the adapter for `window`, posting AccessKit events into the
    /// winit event loop via `proxy`. Must be called before the window is shown.
    pub fn new<T>(
        event_loop: &ActiveEventLoop,
        window: &winit::window::Window,
        proxy: winit::event_loop::EventLoopProxy<T>,
    ) -> Self
    where
        T: From<accesskit_winit::Event> + Send + 'static,
    {
        Self {
            adapter: accesskit_winit::Adapter::with_event_loop_proxy(event_loop, window, proxy),
        }
    }

    /// Forward a winit window event to the adapter. Call for every window
    /// event, before the application handles it.
    pub fn process_event(&mut self, window: &winit::window::Window, event: &WindowEvent) {
        self.adapter.process_event(window, event);
    }

    /// Push the instance's current accessibility tree if an AT is attached.
    /// Cheap when no screen reader is active (the closure isn't called).
    pub fn update(&mut self, instance: &Instance) {
        self.adapter
            .update_if_active(|| instance.accessibility_tree());
    }

    /// Handle one [`accesskit_winit::WindowEvent`] (delivered via the user-event
    /// channel). Applies action requests to `instance`, returning the resulting
    /// [`TickResult`] when one was performed (so the host can request a redraw).
    pub fn handle_window_event(
        &mut self,
        instance: &mut Instance,
        event: &accesskit_winit::WindowEvent,
    ) -> Option<TickResult> {
        match event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.adapter
                    .update_if_active(|| instance.accessibility_tree());
                None
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                let tick = instance.perform_accessibility_action(request);
                self.adapter
                    .update_if_active(|| instance.accessibility_tree());
                Some(tick)
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => None,
        }
    }
}

/// Translate winit's `Key` (and optional `text`) into the string value
/// expected in [`KeyboardEvent::key`].
///
/// Named keys (Tab, Enter, Escape, Backspace, Delete, ArrowLeft, …) take
/// precedence over winit's `text` field because winit fills `text` with the
/// control character for them (`"\t"`, `"\r"`, `"\x1b"`, …). The browser
/// `KeyboardEvent.key` contract (which `Instance::dispatch_key` matches
/// against) wants the WHATWG name instead.
pub fn key_to_string(logical_key: &Key, text: Option<&str>) -> String {
    if let Key::Named(named) = logical_key {
        return match named {
            // The browser spec emits Space as the literal " ".
            NamedKey::Space => " ".to_string(),
            _ => format!("{named:?}"),
        };
    }
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        return text.to_string();
    }
    match logical_key {
        Key::Character(text) => text.to_string(),
        Key::Named(named) => format!("{named:?}"),
        Key::Unidentified(_) => "Unidentified".to_string(),
        Key::Dead(Some(c)) => c.to_string(),
        Key::Dead(None) => String::new(),
    }
}

fn winit_to_solite_button(button: winit::event::MouseButton) -> Option<MouseButton> {
    match button {
        winit::event::MouseButton::Left => Some(MouseButton::Left),
        winit::event::MouseButton::Right => Some(MouseButton::Right),
        winit::event::MouseButton::Middle => Some(MouseButton::Middle),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::SmolStr;

    #[test]
    fn default_bridge_is_scale_1_and_identity() {
        let bridge = WinitBridge::new();
        assert_eq!(bridge.scale_factor(), 1.0);
        assert_eq!(bridge.to_logical_pos(40.0, 80.0), (40.0, 80.0));
        assert_eq!(bridge.to_logical_size(640, 480), (640, 480));
    }

    #[test]
    fn scale_factor_divides_positions_and_sizes() {
        let bridge = WinitBridge::new().with_scale_factor(2.0);
        assert_eq!(bridge.to_logical_pos(40.0, 80.0), (20.0, 40.0));
        // 1281 physical / 2 = 640.5 → rounds to 641.
        assert_eq!(bridge.to_logical_size(1280, 1281), (640, 641));
    }

    #[test]
    fn viewport_environment_uses_logical_size_and_scale() {
        let bridge = WinitBridge::new().with_scale_factor(3.0);
        let environment = bridge.viewport_environment_for_physical_size(1170, 2532);
        assert_eq!(environment.logical_width, 390);
        assert_eq!(environment.logical_height, 844);
        assert_eq!(environment.scale_factor, 3.0);
        assert_eq!(environment.physical_size(), (1170, 2532));
    }

    #[test]
    fn set_scale_factor_ignores_invalid_values() {
        let mut bridge = WinitBridge::new().with_scale_factor(1.5);
        bridge.set_scale_factor(0.0);
        bridge.set_scale_factor(-2.0);
        bridge.set_scale_factor(f64::NAN);
        assert_eq!(
            bridge.scale_factor(),
            1.5,
            "bad scales leave the value unchanged"
        );
    }

    #[test]
    fn to_logical_size_clamps_to_minimum_one() {
        let bridge = WinitBridge::new().with_scale_factor(4.0);
        assert_eq!(bridge.to_logical_size(0, 2), (1, 1));
    }

    #[test]
    fn key_to_string_returns_whatwg_name_for_named_keys() {
        // The bug we hit in the kitchen sink: winit fills `text` with a
        // control character for named keys. The translator must ignore it
        // for named variants, otherwise Tab navigation silently fails.
        assert_eq!(key_to_string(&Key::Named(NamedKey::Tab), Some("\t")), "Tab");
        assert_eq!(
            key_to_string(&Key::Named(NamedKey::Enter), Some("\r")),
            "Enter"
        );
        assert_eq!(
            key_to_string(&Key::Named(NamedKey::Escape), Some("\x1b")),
            "Escape"
        );
        assert_eq!(
            key_to_string(&Key::Named(NamedKey::Backspace), Some("\u{8}")),
            "Backspace"
        );
        assert_eq!(
            key_to_string(&Key::Named(NamedKey::ArrowLeft), None),
            "ArrowLeft"
        );
    }

    #[test]
    fn key_to_string_returns_literal_space_for_space_key() {
        assert_eq!(key_to_string(&Key::Named(NamedKey::Space), Some(" ")), " ");
    }

    #[test]
    fn key_to_string_prefers_text_for_character_keys() {
        // Letter keys should use text so shifted (`"A"`) and IME-composed
        // variants come through.
        let key = Key::Character(SmolStr::new_inline("a"));
        assert_eq!(key_to_string(&key, Some("A")), "A");
    }

    #[test]
    fn ime_text_events_keep_preedit_byte_cursor_and_commit_text() {
        let preedit = Ime::Preedit("😀".into(), Some((4, 4)));
        assert_eq!(
            text_event_from_winit_ime(&preedit),
            Some(TextInputEvent::Preedit {
                text: "😀".into(),
                cursor: Some((4, 4))
            })
        );
        assert_eq!(
            text_event_from_winit_ime(&Ime::Commit("かな".into())),
            Some(TextInputEvent::Commit("かな".into()))
        );
        assert_eq!(text_event_from_winit_ime(&Ime::Enabled), None);
    }

    #[test]
    fn ime_text_keys_are_not_inserted_a_second_time_by_keyboard_events() {
        let letter = Key::Character("a".into());
        assert_eq!(key_to_dispatch(&letter, Some("a"), true, false), "");
        assert_eq!(key_to_dispatch(&letter, Some("a"), true, true), "a");
        assert_eq!(
            key_to_dispatch(&Key::Named(NamedKey::Enter), None, true, false),
            "Enter"
        );
        assert_eq!(key_to_dispatch(&letter, Some("a"), false, false), "a");
    }

    #[test]
    fn shortcuts_use_the_logical_key_instead_of_control_text() {
        let letter = Key::Character("c".into());
        assert_eq!(key_to_dispatch(&letter, Some("\u{3}"), false, true), "c");
    }

    #[test]
    fn ime_cursor_area_scales_from_logical_pixels() {
        let state = TextInputState {
            caret: crate::SurfaceRect::new(3.0, 5.0, 1.5, 20.0),
            purpose: TextInputPurpose::Email,
            session: 0,
            activation: 0,
            multiline: false,
            input_mode: None,
            enter_key_hint: None,
            surrounding_text: String::new(),
            anchor: 0,
            focus: 0,
            composing: false,
        };
        let native = winit_ime_state(2.0, state);
        assert_eq!(native.purpose, TextInputPurpose::Email);
        assert_eq!(native.cursor_position, PhysicalPosition::new(6.0, 10.0));
        assert_eq!(native.cursor_size, PhysicalSize::new(3.0, 40.0));
    }

    #[test]
    fn winit_button_left_maps_to_solite_left() {
        assert_eq!(
            winit_to_solite_button(winit::event::MouseButton::Left),
            Some(MouseButton::Left)
        );
        assert_eq!(
            winit_to_solite_button(winit::event::MouseButton::Middle),
            Some(MouseButton::Middle)
        );
        assert!(
            winit_to_solite_button(winit::event::MouseButton::Other(7)).is_none(),
            "extra buttons fall back to None"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sampled_press_and_release_are_not_replayed_by_delayed_window_events() {
        let mut button = WinitPrimaryButton::default();
        assert_eq!(
            button.sample_hardware(true, true),
            Some(ElementState::Pressed)
        );
        assert_eq!(
            button.sample_hardware(false, true),
            Some(ElementState::Released)
        );
        assert_eq!(button.handle(ElementState::Pressed), None);
        assert_eq!(button.handle(ElementState::Released), None);

        assert_eq!(
            button.handle(ElementState::Pressed),
            Some(ElementState::Pressed)
        );
        assert_eq!(
            button.handle(ElementState::Released),
            Some(ElementState::Released)
        );
    }
}
