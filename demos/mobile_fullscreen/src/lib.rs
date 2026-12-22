//! Shared core for the mobile fullscreen and desktop driving demos.
//!
//! The native shell owns the real window/surface. This crate demonstrates the
//! Solite-side contract: collect platform viewport values, normalize physical
//! pixels into logical CSS pixels, and expose a `ViewportEnvironment` that can
//! be applied with `Instance::sync_fullscreen_viewport`.

use serde_json::json;
#[cfg(any(target_os = "ios", target_os = "android"))]
mod mobile_accessibility;
#[cfg(any(target_os = "ios", target_os = "android", test))]
#[cfg_attr(test, allow(dead_code))]
mod native_keyboard;

use solite::{FullscreenViewport, Insets, StateHandle, ViewportColorScheme, ViewportEnvironment};
use std::sync::{Mutex, OnceLock};

#[path = "../../drive_game/src/renderer.rs"]
pub(crate) mod car_renderer;
#[path = "../../drive_game/src/game.rs"]
pub(crate) mod game;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(any(target_os = "android", target_os = "ios", feature = "desktop", test))]
#[allow(dead_code)]
mod mobile_winit;

#[cfg(feature = "desktop")]
pub fn run_desktop() {
    let event_loop = winit::event_loop::EventLoop::new().expect("create event loop");
    mobile_winit::run(event_loop);
}

pub const COMPONENT_SOURCE: &str = r#"
import { bindKeyboardChat, createEffect, useKeyboard } from "solite-runtime";

function App() {
  const textIn = (parent, text) => {
    const node = __sol_createTextNode(text);
    __sol_insertNode(parent, node, null);
    return node;
  };
  const el = (tag, cls, text) => {
    const node = __sol_createElement(tag);
    if (cls) __sol_setProperty(node, "className", cls);
    if (text) textIn(node, text);
    return node;
  };
  const root = el("div", "screen portrait");
  const header = el("div", "header");
  const brand = el("div", "brand", "SOLITE / DRIVE");
  const gear = el("div", "gear");
  const gearValue = textIn(gear, "D");
  __sol_insertNode(header, brand, null);
  __sol_insertNode(header, gear, null);
  __sol_insertNode(root, header, null);

  const keyboard = useKeyboard();
  const open = el("button", "keyboard-toggle", "Keyboard demo");
  __sol_insertNode(header, open, null);
  const panel = el("section", "keyboard-demo");
  __sol_setProperty(panel, "role", "dialog");
  __sol_setProperty(panel, "aria-label", "Keyboard lab");
  const actions = el("div", "keyboard-actions");
  const title = el("strong", "", "Keyboard lab");
  const close = el("button", "", "Close");
  const mode = el("button", "", "Chat");
  const overlayButton = el("button", "", "Show overlay");
  for (const child of [title, close, mode, overlayButton]) __sol_insertNode(actions, child, null);
  __sol_insertNode(panel, actions, null);
  __sol_setProperty(panel, "data-solite-keyboard-taps", "handled");
  __sol_setProperty(panel, "style:display", "none");
  const form = el("div", "keyboard-scroll");
  __sol_setProperty(form, "data-solite-keyboard-dismiss", "on-drag");
  __sol_setProperty(form, "data-solite-keyboard-offset", "12");
  for (const [label, type, hint] of [
    ["Name", "text", "next"], ["Email", "email", "next"], ["PIN", "password", "next"],
    ["Address", "text", "next"], ["Notes", "textarea", "enter"]
  ]) {
    const row = el("label", "keyboard-field", label);
    const field = el(type === "textarea" ? type : "input");
    if (type !== "textarea") __sol_setProperty(field, "type", type);
    __sol_setProperty(field, "enterkeyhint", hint);
    __sol_setProperty(field, "aria-label", label);
    __sol_insertNode(row, field, null);
    __sol_insertNode(form, row, null);
  }
  __sol_insertNode(panel, form, null);

  const chat = el("div", "keyboard-chat");
  __sol_setProperty(chat, "style:display", "none");
  const messages = el("div", "keyboard-scroll");
  for (let i = 1; i <= 12; i++) __sol_insertNode(messages, el("p", "", `Message ${i}`), null);
  __sol_insertNode(chat, messages, null);
  const composer = el("input");
  __sol_setProperty(composer, "placeholder", "Message");
  __sol_setProperty(composer, "aria-label", "Message");
  __sol_setProperty(composer, "enterkeyhint", "send");
  __sol_insertNode(chat, composer, null);
  __sol_insertNode(panel, chat, null);
  __sol_insertNode(root, panel, null);

  let isChat = false;
  const anchor = bindKeyboardChat(messages);
  __sol_setProperty(messages, "onScroll", anchor.onScroll);
  __sol_setProperty(messages, "onPointerDown", anchor.onPointerDown);
  __sol_setProperty(messages, "onPointerUp", anchor.onPointerUp);
  __sol_setProperty(messages, "onPointerCancel", anchor.onPointerCancel);
  let draft = "";
  __sol_setProperty(composer, "onInput", event => { draft = event.value; });
  __sol_setProperty(composer, "onSubmit", () => {
    if (!draft.trim()) return;
    __sol_insertNode(messages, el("p", "", draft), null);
    draft = "";
    __sol_setProperty(composer, "value", "");
  });
  const overlay = el("div", "keyboard-overlay", "This app overlay leaves the editor focused.");
  const overlayClose = el("button", "", "Dismiss overlay");
  __sol_insertNode(overlay, overlayClose, null);
  __sol_insertNode(panel, overlay, null);
  const display = (node, visible, shown = "block") => __sol_setProperty(node, "style:display", visible ? shown : "none");
  display(overlay, false);
  __sol_setProperty(overlayButton, "onClick", () => display(overlay, true));
  __sol_setProperty(overlayClose, "onClick", () => display(overlay, false));
  const showKeyboardLab = visible => {
    display(panel, visible, "flex");
    for (const node of [header, dashboard, meters, controls, hint]) {
      __sol_setProperty(node, "aria-hidden", visible ? "true" : "false");
    }
  };
  __sol_setProperty(open, "onClick", () => showKeyboardLab(true));
  __sol_setProperty(close, "onClick", () => { showKeyboardLab(false); display(overlay, false); });
  __sol_setProperty(mode, "onClick", () => {
    isChat = !isChat;
    __sol_setText(__sol_getFirstChild(mode), isChat ? "Form" : "Chat");
    display(form, !isChat);
    display(chat, isChat, "flex");
  });
  const keyboardStatus = textIn(actions, "");
  createEffect(() => keyboard(), frame => {
    __sol_setText(keyboardStatus, frame.visible ? `Keyboard ${frame.phase}` : "Keyboard hidden");
  });

  const dashboard = el("div", "dashboard");
  const speed = el("div", "speed");
  const speedValue = textIn(speed, "0");
  const speedUnit = el("div", "speed-unit", "MPH");
  const speedBlock = el("div", "speed-block");
  __sol_insertNode(speedBlock, speed, null);
  __sol_insertNode(speedBlock, speedUnit, null);
  const details = el("div", "details");
  const heading = el("div", "metric");
  const headingValue = textIn(heading, "HEADING 000°");
  const coords = el("div", "metric muted");
  const coordsValue = textIn(coords, "POS 0.0 / 0.0");
  __sol_insertNode(details, heading, null);
  __sol_insertNode(details, coords, null);
  __sol_insertNode(dashboard, speedBlock, null);
  __sol_insertNode(dashboard, details, null);
  __sol_insertNode(root, dashboard, null);

  const meters = el("div", "meters");
  const meter = (label, fillClass) => {
    const item = el("div", "meter");
    const header = el("div", "meter-header");
    const valueLabel = el("div", "meter-value");
    const value = textIn(valueLabel, "0%");
    const track = el("div", "meter-track");
    const fill = el("div", `meter-fill ${fillClass}`);
    __sol_insertNode(header, el("div", "meter-label", label), null);
    __sol_insertNode(header, valueLabel, null);
    __sol_insertNode(track, fill, null);
    if (fillClass === "steer") __sol_insertNode(track, el("div", "meter-center"), null);
    __sol_insertNode(item, header, null);
    __sol_insertNode(item, track, null);
    __sol_insertNode(meters, item, null);
    return { value, fill };
  };
  const steerMeter = meter("STEER", "steer");
  const brakeMeter = meter("BRAKE", "brake-fill");
  const throttleMeter = meter("THROTTLE", "throttle-fill");
  __sol_insertNode(root, meters, null);

  const pads = [
    el("div", "pad", "◀"),
    el("div", "pad", "▶"),
    el("div", "pad brake", "BRAKE"),
    el("div", "pad throttle", "GO"),
  ];
  __sol_insertNode(pads[0], el("div", "control-label", "STEER"), null);
  __sol_insertNode(pads[2], el("div", "control-label", "DRIVE"), null);
  const controls = el("div", "pads");
  for (const pad of pads) __sol_insertNode(controls, pad, null);
  __sol_insertNode(root, controls, null);
  const activePointers = new Map();
  const counts = [0, 0, 0, 0];
  const publish = () => { globalThis.state.padPressed = counts.map(count => count > 0); };
  pads.forEach((pad, index) => {
    __sol_setProperty(pad, "onPointerDown", event => {
      event.consume();
      event.currentTarget.setPointerCapture(event.pointerId);
      if (!activePointers.has(event.pointerId)) {
        activePointers.set(event.pointerId, index);
        counts[index]++;
        publish();
      }
    });
    const release = event => {
      event.consume();
      const pressed = activePointers.get(event.pointerId);
      if (pressed !== undefined) {
        activePointers.delete(event.pointerId);
        counts[pressed] = Math.max(0, counts[pressed] - 1);
        publish();
      }
    };
    __sol_setProperty(pad, "onPointerUp", release);
    __sol_setProperty(pad, "onPointerCancel", release);
    __sol_setProperty(pad, "onPointerEnter", () => __sol_setProperty(pad, "class:hovered", true));
    __sol_setProperty(pad, "onPointerLeave", () => __sol_setProperty(pad, "class:hovered", false));
  });
  createEffect(() => ({
    pressed: globalThis.state.padPressed,
  }), ({ pressed }) => {
    pads.forEach((pad, i) => {
      __sol_setProperty(pad, "class:pressed", Boolean(pressed?.[i]));
    });
  });
  const hint = el("div", "hint", "HOLD CONTROLS  ·  ARROWS OR MOUSE ALSO WORK");
  __sol_insertNode(root, hint, null);

  createEffect(() => {
    const viewport = globalThis.state.viewport || {};
    const car = globalThis.state.car || {};
    return {
      layout: viewport.orientation || "portrait",
      speed: `${Math.abs(car.speedMph || 0).toFixed(0)}`,
      heading: `HEADING ${(car.headingDeg || 0).toFixed(0).padStart(3, "0")}°`,
      coords: `POS ${(car.x || 0).toFixed(1)} / ${(car.y || 0).toFixed(1)}`,
      gear: (car.speedMph || 0) < -0.5 ? "R" : "D",
      steering: car.steering || 0,
      brake: car.brake || 0,
      throttle: car.throttle || 0,
    };
  }, ({ layout, speed: speedText, heading: headingText, coords: coordsText, gear: gearText, steering: steeringValue, brake: brakeValue, throttle: throttleValue }) => {
    __sol_setProperty(root, "className", `screen ${layout}`);
    __sol_setText(speedValue, speedText);
    __sol_setText(headingValue, headingText);
    __sol_setText(coordsValue, coordsText);
    __sol_setText(gearValue, gearText);
    const steeringPct = Math.round(Math.abs(steeringValue) * 100);
    __sol_setText(steerMeter.value, `${steeringValue < 0 ? "R" : steeringValue > 0 ? "L" : ""} ${steeringPct}%`.trim());
    __sol_setProperty(steerMeter.fill, "className", `meter-fill steer ${steeringValue < 0 ? "steer-right" : "steer-left"}`);
    __sol_setProperty(steerMeter.fill, "style:width", `${steeringPct / 2}%`);
    __sol_setText(brakeMeter.value, `${Math.round(brakeValue * 100)}%`);
    __sol_setProperty(brakeMeter.fill, "style:width", `${Math.round(brakeValue * 100)}%`);
    __sol_setText(throttleMeter.value, `${Math.round(throttleValue * 100)}%`);
    __sol_setProperty(throttleMeter.fill, "style:width", `${Math.round(throttleValue * 100)}%`);
  });

  return root;
}

export default App;
"#;

pub const STYLE_SOURCE: &str = r#"
.keyboard-demo {
    position: absolute; z-index: 10;
    top: max(8px, var(--solite-safe-area-inset-top));
    left: max(8px, var(--solite-safe-area-inset-left));
    right: max(8px, var(--solite-safe-area-inset-right));
    height: max(0px, calc(var(--solite-usable-height) - 12px));
    display: flex; flex-direction: column; padding: 12px; gap: 6px;
    box-sizing: border-box; background: #16251e; border-radius: 12px;
}
.keyboard-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
@media (orientation: landscape) {
    .keyboard-demo { padding: 8px; gap: 4px; }
}
.keyboard-scroll { overflow: auto; flex: 1; min-height: 0; }
.keyboard-chat { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.keyboard-field { min-height: 75px; display: block; }
.keyboard-field input, .keyboard-field textarea, .keyboard-chat input {
    display: block; width: 100%; background: #f5faf7; color: #16251e; padding: 6px;
    box-sizing: border-box;
}
.keyboard-field textarea { height: 110px; }
.keyboard-overlay { position: absolute; left: 12px; right: 12px; bottom: 35px; padding: 16px; background: #294b39; }
.keyboard-demo button, .keyboard-toggle { padding: 4px 10px; color: #16251e; background: #a2e4b3; }
.screen {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100vh;
    box-sizing: border-box;
    padding: calc(14px + var(--solite-safe-area-inset-top)) calc(16px + var(--solite-safe-area-inset-right)) calc(var(--solite-bottom-occlusion) + 26px) calc(16px + var(--solite-safe-area-inset-left));
    display: flex;
    flex-direction: column;
    color: #f5faf7;
    font-family: system-ui, sans-serif;
    background: transparent;
}
.header, .dashboard { display: flex; align-items: center; justify-content: space-between; }
.header { min-height: 30px; }
.brand, .control-label, .hint { color: rgba(226,246,242,.68); font-size: 10px; font-weight: 700; letter-spacing: 1.7px; }
.gear { width: 28px; height: 28px; display: flex; align-items: center; justify-content: center; border: 1px solid rgba(255,255,255,.3); border-radius: 50%; font-size: 13px; font-weight: 700; }
.dashboard { align-self: flex-start; gap: 20px; margin-top: 8px; padding: 10px 16px; border: 1px solid rgba(210,242,237,.22); border-radius: 14px; background: rgba(5,18,24,.58); }
.speed-block { display: flex; align-items: baseline; gap: 6px; }
.speed { font-size: 38px; line-height: 1; font-weight: 700; font-variant-numeric: tabular-nums; }
.speed-unit { font-size: 10px; letter-spacing: 1.4px; color: #67ded0; font-weight: 700; }
.details { display: flex; flex-direction: column; gap: 5px; }
.metric { font-size: 10px; letter-spacing: .7px; font-weight: 700; font-variant-numeric: tabular-nums; }
.muted { color: rgba(226,246,242,.62); }
.meters { width: 100%; margin-top: auto; margin-bottom: 12px; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
.meter { min-width: 0; box-sizing: border-box; padding: 8px 9px; border: 1px solid rgba(210,242,237,.25); border-radius: 10px; background: rgba(5,18,24,.76); }
.meter-header { display: flex; align-items: center; justify-content: space-between; gap: 4px; margin-bottom: 6px; }
.meter-label, .meter-value { font-size: 8px; font-weight: 700; letter-spacing: .8px; font-variant-numeric: tabular-nums; white-space: nowrap; }
.meter-label { color: rgba(226,246,242,.72); }
.meter-value { color: #f5faf7; }
.meter-track { position: relative; width: 100%; height: 8px; overflow: hidden; border-radius: 99px; background: rgba(120,220,200,.22); box-shadow: inset 0 0 0 1px rgba(145,235,215,.22); }
.meter-fill { position: absolute; top: 0; bottom: 0; left: 0; width: 0; border-radius: inherit; transition: width 80ms linear; }
.meter-fill.steer { left: 50%; background: #47dbb2; }
.meter-fill.steer-left { transform: translateX(-100%); background: #66e0cf; }
.meter-fill.steer-right { transform: none; background: #66e0cf; }
.meter-center { position: absolute; top: 0; bottom: 0; left: calc(50% - 1px); width: 2px; background: rgba(245,250,247,.6); }
.meter-fill.brake-fill { background: #ff986e; }
.meter-fill.throttle-fill { background: #42d8aa; }
.pads { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; margin-top: auto; }
.pad { position: relative; height: 58px; display: flex; align-items: center; justify-content: center; box-sizing: border-box; border: 1px solid rgba(221,246,243,.38); border-radius: 14px; background: rgba(5,20,26,.64); color: white; font-size: 19px; font-weight: 700; user-select: none; }
.pad .control-label { position: absolute; left: 0; bottom: calc(100% + 4px); }
.brake { color: #ffc3ab; font-size: 10px; letter-spacing: .8px; }
.throttle { background: rgba(28,142,122,.78); border-color: rgba(145,255,229,.65); font-size: 12px; letter-spacing: 1px; }
.pad.hovered { background: #284e56; border-color: #8ee7d9; }
.pad.throttle.hovered { background: #238f77; }
.pad.brake.hovered { background: #613b33; border-color: #ffc3ab; }
.pad.pressed, .pad.throttle.pressed { background: #a0f5e3; border-color: #d5fff6; color: #092b26; }
.pad.brake.pressed { background: #ffc3ab; border-color: #ffe8df; color: #442017; }
.hint { align-self: center; margin-top: 8px; font-size: 8px; letter-spacing: 1px; text-align: center; }
.screen.landscape { padding-top: calc(8px + var(--solite-safe-area-inset-top)); }
.landscape .pad { height: 48px; }
.landscape .header { min-height: 24px; }
.landscape .dashboard { margin-top: 4px; padding: 7px 13px; }
.landscape .speed { font-size: 29px; }
.landscape .meters { margin-bottom: 8px; }
.landscape .meter { padding: 6px 8px; }
.landscape .meter-track { height: 6px; }
.landscape .hint { margin-top: 5px; }
@media (max-height: 430px) {
    .screen, .screen.landscape { padding-bottom: calc(var(--solite-bottom-occlusion) + 10px); padding-left: calc(10px + var(--solite-safe-area-inset-left)); padding-right: calc(10px + var(--solite-safe-area-inset-right)); }
    .pad { height: 42px; }
    .dashboard { margin-top: 2px; }
    .meters { margin-bottom: 6px; }
    .meter { padding: 5px 6px; }
    .meter-header { margin-bottom: 4px; }
    .hint { display: none; }
}
"#;

#[derive(Debug, Clone)]
pub struct MobileDemoState {
    viewport: FullscreenViewport,
    car: crate::game::CarState,
}

impl MobileDemoState {
    pub fn from_physical_size(width: u32, height: u32, scale_factor: f64) -> Self {
        Self {
            viewport: FullscreenViewport::from_physical_size(width, height, scale_factor),
            car: crate::game::CarState {
                speed: 8.0,
                ..Default::default()
            },
        }
    }

    pub fn viewport(&self) -> &FullscreenViewport {
        &self.viewport
    }

    pub fn viewport_mut(&mut self) -> &mut FullscreenViewport {
        &mut self.viewport
    }

    pub fn car(&self) -> crate::game::CarState {
        self.car
    }

    pub fn car_mut(&mut self) -> &mut crate::game::CarState {
        &mut self.car
    }

    pub fn sync_state(&self, state: &StateHandle) {
        write_viewport_state(state, self.viewport.environment(), self.car);
    }
}

pub fn write_viewport_state(
    state: &StateHandle,
    environment: ViewportEnvironment,
    car: crate::game::CarState,
) {
    state.set("car", car.telemetry_json("mobile"));
    state.set(
        "viewport",
        json!({
            "width": environment.logical_width,
            "height": environment.logical_height,
            "scale": environment.scale_factor,
            "orientation": match environment.orientation {
                solite::ViewportOrientation::Portrait => "portrait",
                solite::ViewportOrientation::Landscape => "landscape",
            },
            "colorScheme": match environment.color_scheme {
                ViewportColorScheme::Light => "light",
                ViewportColorScheme::Dark => "dark",
            },
            "keyboardInset": environment.keyboard_inset,
            "textScale": environment.text_scale_factor,
            "safeArea": {
                "top": environment.safe_area.top,
                "right": environment.safe_area.right,
                "bottom": environment.safe_area.bottom,
                "left": environment.safe_area.left,
            },
        }),
    );
}

#[derive(Debug, Clone, Copy)]
struct PendingPlatformValues {
    physical_size: Option<(u32, u32)>,
    scale_factor: f64,
    safe_area_physical: Insets,
    keyboard_inset_physical: f32,
    color_scheme: ViewportColorScheme,
    text_scale_factor: f32,
}

impl Default for PendingPlatformValues {
    fn default() -> Self {
        Self {
            physical_size: None,
            scale_factor: 1.0,
            safe_area_physical: Insets::ZERO,
            keyboard_inset_physical: 0.0,
            color_scheme: ViewportColorScheme::Light,
            text_scale_factor: 1.0,
        }
    }
}

static PENDING_PLATFORM_VALUES: OnceLock<Mutex<PendingPlatformValues>> = OnceLock::new();

fn pending_platform_values() -> &'static Mutex<PendingPlatformValues> {
    PENDING_PLATFORM_VALUES.get_or_init(|| Mutex::new(PendingPlatformValues::default()))
}

/// Pull pending native values into a fullscreen viewport.
///
/// Android/iOS host callbacks update the process-wide pending values below.
/// The render loop calls this once per frame before
/// `Instance::sync_fullscreen_viewport`.
pub fn apply_pending_platform_values(viewport: &mut FullscreenViewport) -> bool {
    let values = *pending_platform_values()
        .lock()
        .expect("platform viewport state lock poisoned");
    // Keep winit's surface size until a native host supplies its own.
    let mut changed = values.physical_size.is_some_and(|(width, height)| {
        viewport.set_physical_surface(width, height, values.scale_factor)
    });
    changed |= viewport.set_safe_area_physical(values.safe_area_physical);
    changed |= viewport.set_keyboard_inset_physical(values.keyboard_inset_physical);
    changed |= viewport.set_color_scheme(values.color_scheme);
    changed |= viewport.set_text_scale_factor(values.text_scale_factor);
    changed
}

#[unsafe(no_mangle)]
pub extern "C" fn solite_mobile_set_surface(width: u32, height: u32, scale_factor: f64) {
    let mut values = pending_platform_values()
        .lock()
        .expect("platform viewport state lock poisoned");
    values.physical_size = Some((width.max(1), height.max(1)));
    values.scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        values.scale_factor
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn solite_mobile_set_safe_area(top: f32, right: f32, bottom: f32, left: f32) {
    pending_platform_values()
        .lock()
        .expect("platform viewport state lock poisoned")
        .safe_area_physical = Insets::new(top, right, bottom, left);
}

#[unsafe(no_mangle)]
pub extern "C" fn solite_mobile_set_keyboard_inset(bottom: f32) {
    pending_platform_values()
        .lock()
        .expect("platform viewport state lock poisoned")
        .keyboard_inset_physical = if bottom.is_finite() {
        bottom.max(0.0)
    } else {
        0.0
    };
}

fn set_pending_dark_mode(enabled: bool) {
    pending_platform_values()
        .lock()
        .expect("platform viewport state lock poisoned")
        .color_scheme = if enabled {
        ViewportColorScheme::Dark
    } else {
        ViewportColorScheme::Light
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn solite_mobile_set_dark_mode(enabled: u8) {
    set_pending_dark_mode(enabled != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn solite_mobile_set_text_scale(scale_factor: f32) {
    pending_platform_values()
        .lock()
        .expect("platform viewport state lock poisoned")
        .text_scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
}

#[cfg(target_os = "android")]
mod android_jni {
    use super::*;
    use std::ffi::c_void;

    use jni::{
        EnvUnowned,
        errors::ThrowRuntimeExAndDefault,
        objects::{JObject, JString},
    };

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileAccessibilityAttach<
        'a,
    >(
        mut env: EnvUnowned<'a>,
        _this: JObject<'a>,
        view: JObject<'a>,
    ) -> i64 {
        use super::mobile_accessibility::{Activate, AndroidAccessibility, QueueAction};
        env.with_env(|env| -> jni::errors::Result<i64> {
            let adapter =
                accesskit_android::InjectingAdapter::new(env, &view, Activate, QueueAction);
            Ok(Box::into_raw(Box::new(AndroidAccessibility {
                adapter,
                revision: 0,
            })) as i64)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileAccessibilityUpdate(
        _env: *mut c_void,
        _this: *mut c_void,
        handle: i64,
    ) {
        let handle =
            unsafe { &mut *(handle as *mut super::mobile_accessibility::AndroidAccessibility) };
        super::mobile_accessibility::update(&mut handle.revision, |tree| {
            handle.adapter.update_if_active(|| tree);
        });
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileAccessibilityDetach(
        _env: *mut c_void,
        _this: *mut c_void,
        handle: i64,
    ) {
        drop(unsafe {
            Box::from_raw(handle as *mut super::mobile_accessibility::AndroidAccessibility)
        });
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileImeEdit<
        'a,
    >(
        mut env: EnvUnowned<'a>,
        _this: JObject<'a>,
        session: i64,
        message: JString<'a>,
    ) {
        env.with_env(|env| -> jni::errors::Result<()> {
            super::native_keyboard::push_edit(session as u64, message.try_to_string(env)?);
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileImeSnapshot<
        'a,
    >(
        mut env: EnvUnowned<'a>,
        _this: JObject<'a>,
    ) -> JString<'a> {
        env.with_env(|env| JString::from_str(env, super::native_keyboard::snapshot()))
            .resolve::<ThrowRuntimeExAndDefault>()
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileKeyboardFrame(
        _env: *mut c_void,
        _this: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        visible: u8,
        docked: u8,
        phase: i32,
        transition: i64,
        sequence: i64,
    ) {
        super::native_keyboard::solite_mobile_keyboard_frame(
            x,
            y,
            width,
            height,
            visible,
            docked,
            phase as u8,
            transition as u64,
            sequence as u64,
        );
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileSetSurface(
        _env: *mut c_void,
        _this: *mut c_void,
        width: i32,
        height: i32,
        scale_factor: f64,
    ) {
        solite_mobile_set_surface(width.max(1) as u32, height.max(1) as u32, scale_factor);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileSetSafeArea(
        _env: *mut c_void,
        _this: *mut c_void,
        top: f32,
        right: f32,
        bottom: f32,
        left: f32,
    ) {
        solite_mobile_set_safe_area(top, right, bottom, left);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileSetKeyboardInset(
        _env: *mut c_void,
        _this: *mut c_void,
        bottom: f32,
    ) {
        solite_mobile_set_keyboard_inset(bottom);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileSetDarkMode(
        _env: *mut c_void,
        _this: *mut c_void,
        enabled: u8,
    ) {
        set_pending_dark_mode(enabled != 0);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_solite_mobilefullscreen_SoliteActivity_soliteMobileSetTextScale(
        _env: *mut c_void,
        _this: *mut c_void,
        scale_factor: f32,
    ) {
        solite_mobile_set_text_scale(scale_factor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solite::gpu::GpuContext;
    use solite::{Instance, InstanceConfig, TouchEvent, TouchPhase};

    #[test]
    fn pending_values_feed_fullscreen_viewport() {
        solite_mobile_set_surface(1170, 2532, 3.0);
        solite_mobile_set_safe_area(141.0, 0.0, 102.0, 0.0);
        solite_mobile_set_keyboard_inset(903.0);
        solite_mobile_set_dark_mode(1);
        solite_mobile_set_text_scale(1.25);

        let mut viewport = FullscreenViewport::from_physical_size(1, 1, 1.0);
        assert!(apply_pending_platform_values(&mut viewport));

        let env = viewport.environment();
        assert_eq!(env.logical_width, 390);
        assert_eq!(env.logical_height, 844);
        assert_eq!(env.safe_area, Insets::new(47.0, 0.0, 34.0, 0.0));
        assert_eq!(env.keyboard_inset, 301.0);
        assert_eq!(env.color_scheme, ViewportColorScheme::Dark);
        assert_eq!(env.text_scale_factor, 1.25);
    }

    #[test]
    fn two_fingers_hold_independent_solite_controls() {
        let gpu = pollster::block_on(GpuContext::headless()).expect("headless GPU");
        let mut demo = MobileDemoState::from_physical_size(390, 844, 1.0);
        let env = demo.viewport().environment();
        let (mut instance, _) = Instance::new(
            InstanceConfig {
                width: env.logical_width,
                height: env.logical_height,
                scale_factor: env.scale_factor,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![STYLE_SOURCE.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
            },
            COMPONENT_SOURCE,
        )
        .expect("create mobile demo UI");
        write_viewport_state(&instance.state(), env, demo.car());
        instance.sync_fullscreen_viewport(demo.viewport_mut());
        instance.tick();
        let _ = instance.render();
        // These centers match the first and last controls in the 390px
        // portrait layout; the CSS root explicitly fills the viewport.
        let (x0, y0) = (58.0, 789.0);
        let (x1, y1) = (332.0, 789.0);
        assert!(instance.hit_test(x0, y0).unwrap().is_some());
        assert!(instance.hit_test(x1, y1).unwrap().is_some());
        instance
            .dispatch_touch(TouchEvent {
                id: 11,
                phase: TouchPhase::Started,
                x: x0,
                y: y0,
            })
            .unwrap();
        instance
            .dispatch_touch(TouchEvent {
                id: 12,
                phase: TouchPhase::Started,
                x: x1,
                y: y1,
            })
            .unwrap();
        let pressed = instance.state().get("padPressed").unwrap();
        assert_eq!(pressed, json!([true, false, false, true]));
        instance
            .dispatch_touch(TouchEvent {
                id: 11,
                phase: TouchPhase::Ended,
                x: x0,
                y: y0,
            })
            .unwrap();
        assert_eq!(
            instance.state().get("padPressed").unwrap(),
            json!([false, false, false, true])
        );
        instance
            .dispatch_touch(TouchEvent {
                id: 12,
                phase: TouchPhase::Ended,
                x: x1,
                y: y1,
            })
            .unwrap();
        assert_eq!(
            instance.state().get("padPressed").unwrap(),
            json!([false, false, false, false])
        );
    }
}
