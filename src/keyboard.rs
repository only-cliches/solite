//! Surface-local software keyboard geometry reported by the host.

use crate::{SurfaceRect, ViewportEnvironment};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyboardPhase {
    #[default]
    Idle,
    Opening,
    Closing,
    Interactive,
}

/// Features enabled by the native host and verified on its platform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardCapabilities {
    pub native_accessory: bool,
    pub overlay_above_keyboard: bool,
    pub interactive_dismissal: bool,
}

/// A sample from the native keyboard. Coordinates are logical pixels relative
/// to the drawable surface. The host increments `transition` on a new
/// transition and `sample` for each update within it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyboardFrame {
    pub occlusion: Option<SurfaceRect>,
    pub visible: bool,
    pub docked: bool,
    pub phase: KeyboardPhase,
    pub transition: u64,
    pub sample: u64,
    pub capabilities: KeyboardCapabilities,
}

impl KeyboardFrame {
    pub(crate) fn order(self) -> (u64, u64) {
        (self.transition, self.sample)
    }

    pub(crate) fn normalized(mut self, viewport: ViewportEnvironment) -> Self {
        self.occlusion = self.occlusion.filter(|_| self.visible).and_then(|rect| {
            if ![rect.x, rect.y, rect.width, rect.height]
                .iter()
                .all(|v| v.is_finite())
                || rect.width <= 0.
                || rect.height <= 0.
            {
                return None;
            }
            let (w, h) = (
                viewport.logical_width as f32,
                viewport.logical_height as f32,
            );
            let left = rect.x.clamp(0., w);
            let top = rect.y.clamp(0., h);
            let right = (rect.x + rect.width).clamp(0., w);
            let bottom = (rect.y + rect.height).clamp(0., h);
            (right > left && bottom > top)
                .then(|| SurfaceRect::new(left, top, right - left, bottom - top))
        });
        self.visible = self.occlusion.is_some();
        self.docked &= self
            .occlusion
            .is_some_and(|rect| rect.y + rect.height >= viewport.logical_height as f32 - 0.5);
        self
    }

    pub(crate) fn bottom_inset(self) -> f32 {
        self.occlusion
            .filter(|_| self.docked)
            .map_or(0., |rect| rect.height)
    }
}
