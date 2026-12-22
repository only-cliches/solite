#[cfg(feature = "bevy")]
pub mod bevy;
#[cfg(feature = "bevy-world")]
pub mod bevy_world;
#[cfg(all(feature = "capture", not(target_arch = "wasm32")))]
pub mod capture;
mod events;
mod focus;
mod fonts;
pub mod gamepad;
pub mod gpu;
mod img;
mod input;
mod instance;
mod js;
mod navigation;
mod net;
mod profile;
mod renderer;
#[cfg(all(not(target_os = "ios"), not(target_arch = "wasm32")))]
mod renderer_schedule;
mod scene;
mod scrollbar;
mod select;
mod spinner;
mod state;
mod synced;
mod text;
#[cfg(target_arch = "wasm32")]
pub mod web_keyboard;
mod touch;
pub use text::{
    Clipboard, TextContextMenu, TextEditAction, TextInputEvent, TextInputPurpose, TextInputState,
};
#[cfg(not(target_os = "ios"))]
mod vello_scene;
mod viewport;
#[cfg(feature = "winit")]
mod winit_integration;
#[cfg(not(target_arch = "wasm32"))]
pub mod workflow;
pub mod world;

// The JSX/TS compiler and AOT bundler live in the lightweight `solite-build`
// crate (so it can be a build-dependency without pulling in the renderer). Their
// public API is re-exported here, unchanged, for application code.
pub use blitz_dom::NodeId;
pub use cursor_icon::CursorIcon;
pub use events::*;
mod keyboard;
pub use fonts::FontFormat;
#[cfg(not(target_arch = "wasm32"))]
pub use instance::{FileWatch, RegisterFontError, RegisterImageError, SourceChangeSummary};
pub use instance::{Instance, InstanceConfig, InstanceError, StylesheetId};
pub use js::TickResult;
pub use js::VirtualSourceFile;
pub use keyboard::{KeyboardCapabilities, KeyboardFrame, KeyboardPhase};
pub use scene::{Scene, SceneSurface, SurfaceId, SurfaceRect};
pub use scrollbar::ScrollbarTheme;
#[cfg(feature = "jsx-compiler")]
pub use solite_build::bundle;
#[cfg(feature = "jsx-compiler")]
pub use solite_build::{
    CompileError, compile_component_file, compile_component_source, map_module_specifiers,
};
pub use state::StateHandle;
pub use synced::{SyncError, SyncMode, SyncSource, Synced};
pub use viewport::{
    FullscreenViewport, Insets, ViewportColorScheme, ViewportEnvironment, ViewportOrientation,
};

#[cfg(feature = "winit")]
pub mod winit {
    //! winit integration. Available when the `winit` feature is enabled.
    pub use crate::winit_integration::{
        WinitBridge, WinitEventTarget, WinitForward, WinitPollScheduler, WinitPrimaryButton,
        key_to_string,
    };

    /// Accessibility integration (the `a11y` feature). [`A11yAdapter`] bridges
    /// solite's accessibility tree to screen readers via `accesskit_winit`,
    /// which is re-exported here so hosts can name its `Event`/`WindowEvent`
    /// types without adding their own dependency.
    #[cfg(feature = "a11y")]
    pub use crate::winit_integration::A11yAdapter;
    #[cfg(feature = "a11y")]
    pub use accesskit_winit;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Verifies that the state handle works independently of a full Instance.
    #[test]
    fn state_handle_standalone() {
        let h = StateHandle::new(json!({"counter": 0}));
        h.set("counter", json!(7));
        assert_eq!(h.get("counter"), Some(json!(7)));

        let h2 = h.clone();
        h2.set("counter", json!(42));
        assert_eq!(h.get("counter"), Some(json!(42)));
    }

    /// Verifies that drain_patches is idempotent.
    #[test]
    fn state_patches_drained_once() {
        let h = StateHandle::new(json!({}));
        h.set("x", json!(1));
        let p = h.drain_patches();
        assert_eq!(p.len(), 1);
        assert!(h.drain_patches().is_empty());
    }
}
