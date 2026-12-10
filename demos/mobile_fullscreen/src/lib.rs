//! Shared core for the Android and iOS fullscreen viewport demos.
//!
//! The native shell owns the real window/surface. This crate demonstrates the
//! Solite-side contract: collect platform viewport values, normalize physical
//! pixels into logical CSS pixels, and expose a `ViewportEnvironment` that can
//! be applied with `Instance::sync_fullscreen_viewport`.

use serde_json::json;
use solite::{FullscreenViewport, Insets, StateHandle, ViewportColorScheme, ViewportEnvironment};
use std::sync::{Mutex, OnceLock};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(any(target_os = "android", target_os = "ios", test))]
#[allow(dead_code)]
mod mobile_winit;

pub const COMPONENT_SOURCE: &str = r#"
import { createEffect } from "solite-runtime";

function App() {
  const root = __sol_createElement("div");
  __sol_setProperty(root, "className", "screen");

  const title = __sol_createElement("h1");
  __sol_setProperty(title, "className", "title");
  __sol_insertNode(title, __sol_createTextNode("Solite mobile viewport"), null);
  __sol_insertNode(root, title, null);

  const panel = __sol_createElement("div");
  __sol_setProperty(panel, "className", "panel");
  const viewportText = __sol_createTextNode("");
  __sol_insertNode(panel, viewportText, null);
  __sol_insertNode(root, panel, null);

  const safe = __sol_createElement("div");
  __sol_setProperty(safe, "className", "safe");
  const safeText = __sol_createTextNode("");
  __sol_insertNode(safe, safeText, null);
  __sol_insertNode(root, safe, null);

  const button = __sol_createElement("button");
  __sol_setProperty(button, "className", "button");
  __sol_insertNode(button, __sol_createTextNode("Tap surface"), null);
  __sol_setProperty(button, "onClick", () => sendEvent("tap", "{}"));
  __sol_insertNode(root, button, null);

  const footer = __sol_createElement("div");
  __sol_setProperty(footer, "className", "footer");
  const footerText = __sol_createTextNode("");
  __sol_insertNode(footer, footerText, null);
  __sol_insertNode(root, footer, null);

  createEffect(() => {
    const viewport = globalThis.state.viewport || {};
    const safeArea = viewport.safeArea || {};
    __sol_setText(
      viewportText,
      `${viewport.width || 0}x${viewport.height || 0} @${viewport.scale || 1} ` +
        `${viewport.orientation || "portrait"} ${viewport.colorScheme || "light"}`
    );
    __sol_setText(
      safeText,
      `safe ${safeArea.top || 0}/${safeArea.right || 0}/${safeArea.bottom || 0}/${safeArea.left || 0} ` +
        `keyboard ${viewport.keyboardInset || 0} text ${viewport.textScale || 1}`
    );
    __sol_setText(footerText, `tap events ${globalThis.state.tapCount || 0}`);
  });

  return root;
}

export default App;
"#;

pub const STYLE_SOURCE: &str = r#"
.screen {
    width: 100%;
    height: 100%;
    box-sizing: border-box;
    padding:
        calc(24px + var(--solite-safe-area-inset-top))
        calc(18px + var(--solite-safe-area-inset-right))
        calc(18px + var(--solite-safe-area-inset-bottom) + var(--solite-keyboard-inset-bottom))
        calc(18px + var(--solite-safe-area-inset-left));
    background: #10161a;
    color: #f5faf7;
    font-family: system-ui, sans-serif;
}

[data-solite-color-scheme="light"] .screen {
    background: #edf5f2;
    color: #0b1518;
}

.title {
    margin: 0 0 16px;
    font-size: 26px;
    font-weight: 700;
}

.panel,
.safe,
.footer {
    margin: 10px 0;
    padding: 12px;
    border: 1px solid rgba(127, 180, 169, 0.7);
    border-radius: 6px;
    font-size: 15px;
}

.button {
    width: 100%;
    height: 52px;
    margin: 18px 0 8px;
    border: 0;
    border-radius: 6px;
    background: #2a8c76;
    color: white;
    font-size: 17px;
    font-weight: 700;
}
"#;

#[derive(Debug, Clone)]
pub struct MobileDemoState {
    viewport: FullscreenViewport,
    tap_count: u32,
}

impl MobileDemoState {
    pub fn from_physical_size(width: u32, height: u32, scale_factor: f64) -> Self {
        Self {
            viewport: FullscreenViewport::from_physical_size(width, height, scale_factor),
            tap_count: 0,
        }
    }

    pub fn viewport(&self) -> &FullscreenViewport {
        &self.viewport
    }

    pub fn viewport_mut(&mut self) -> &mut FullscreenViewport {
        &mut self.viewport
    }

    pub fn tap_count(&self) -> u32 {
        self.tap_count
    }

    pub fn record_tap(&mut self) {
        self.tap_count = self.tap_count.saturating_add(1);
    }

    pub fn sync_state(&self, state: &StateHandle) {
        write_viewport_state(state, self.viewport.environment(), self.tap_count);
    }
}

pub fn write_viewport_state(state: &StateHandle, environment: ViewportEnvironment, tap_count: u32) {
    state.set("tapCount", json!(tap_count));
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
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
    safe_area_physical: Insets,
    keyboard_inset_physical: f32,
    color_scheme: ViewportColorScheme,
    text_scale_factor: f32,
}

impl Default for PendingPlatformValues {
    fn default() -> Self {
        Self {
            physical_width: 1,
            physical_height: 1,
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
    let mut changed = viewport.set_physical_surface(
        values.physical_width,
        values.physical_height,
        values.scale_factor,
    );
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
    values.physical_width = width.max(1);
    values.physical_height = height.max(1);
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
}
