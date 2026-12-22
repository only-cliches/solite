/// Button pressed during a mouse event.
use blitz_dom::NodeId;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Mouse event forwarded from the host into [`crate::Instance::dispatch_mouse`].
#[derive(Debug, Clone, Copy)]
pub enum MouseEvent {
    Move {
        x: f32,
        y: f32,
    },
    Down {
        x: f32,
        y: f32,
        button: MouseButton,
    },
    Up {
        x: f32,
        y: f32,
        button: MouseButton,
    },
    Wheel {
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
    },
}

/// Lifecycle phase of a touch point, mirroring `winit::event::TouchPhase` and
/// the browser `TouchEvent` model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    /// Finger first contacted the surface.
    Started,
    /// Finger moved while in contact.
    Moved,
    /// Finger lifted off cleanly.
    Ended,
    /// Gesture was interrupted (e.g. palm rejection, window focus loss).
    Cancelled,
}

/// A single touch point forwarded from the host into
/// [`crate::Instance::dispatch_touch`]. Each finger has its own gesture and capture.
#[derive(Debug, Clone, Copy)]
pub struct TouchEvent {
    /// Stable identifier for this finger across its `Started`→`Ended` life.
    pub id: u64,
    /// Lifecycle phase.
    pub phase: TouchPhase,
    /// Position in window-local (client) pixels, same space as
    /// [`MouseEvent`] coordinates.
    pub x: f32,
    pub y: f32,
}

/// An event received from the UI. Use [`Self::decode`] with your event enum.
#[derive(Debug, Clone)]
pub struct Event {
    pub(crate) name: String,
    pub(crate) payload: serde_json::Value,
}

/// A UI-to-host enum using `#[serde(tag = "name", content = "payload")]`.
pub trait FromUiEvent: serde::de::DeserializeOwned {}

/// A host-to-UI enum using `#[serde(tag = "name", content = "payload")]`.
pub trait ToUiEvent: serde::Serialize {}

impl Event {
    /// Decode a queued event against the application's UI event contract.
    pub fn decode<E: FromUiEvent>(&self) -> Result<E, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "name": self.name,
            "payload": self.payload,
        }))
    }
}

/// A host event could not be serialized to the event wire format.
#[derive(Debug)]
pub enum HostEventError {
    Serialize(serde_json::Error),
    InvalidEnvelope(serde_json::Error),
}

impl std::fmt::Display for HostEventError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Serialize(error) => write!(f, "could not serialize host event: {error}"),
            Self::InvalidEnvelope(error) => write!(f, "invalid host event envelope: {error}"),
        }
    }
}

impl std::error::Error for HostEventError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Serialize(error) | Self::InvalidEnvelope(error) => Some(error),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HostEventEnvelope {
    pub name: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

impl HostEventEnvelope {
    pub(crate) fn encode(event: &impl ToUiEvent) -> Result<Self, HostEventError> {
        let value = serde_json::to_value(event).map_err(HostEventError::Serialize)?;
        serde_json::from_value(value).map_err(HostEventError::InvalidEnvelope)
    }
}

#[cfg(test)]
mod typed_event_tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(tag = "name", content = "payload", rename_all = "camelCase")]
    enum Ui {
        Pause,
        SetVolume { percent: u8 },
    }
    impl FromUiEvent for Ui {}

    #[test]
    fn typed_event_decoding_checks_the_name_and_payload() {
        let event = |name: &str, payload| Event {
            name: name.into(),
            payload,
        };
        assert_eq!(
            event("pause", json!(null)).decode::<Ui>().unwrap(),
            Ui::Pause
        );
        assert_eq!(
            event("setVolume", json!({"percent": 75}))
                .decode::<Ui>()
                .unwrap(),
            Ui::SetVolume { percent: 75 },
        );
        assert!(event("unknown", json!(null)).decode::<Ui>().is_err());
        assert!(
            event("setVolume", json!({"percent": "75"}))
                .decode::<Ui>()
                .is_err()
        );
        assert!(event("setVolume", json!(null)).decode::<Ui>().is_err());
    }

    #[test]
    fn typed_host_events_distinguish_bad_envelopes_and_serialization_errors() {
        #[derive(serde::Serialize)]
        struct MissingName {
            payload: u8,
        }
        impl ToUiEvent for MissingName {}

        struct Unserializable;
        impl serde::Serialize for Unserializable {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("serialization failed"))
            }
        }
        impl ToUiEvent for Unserializable {}

        assert!(matches!(
            HostEventEnvelope::encode(&MissingName { payload: 1 }),
            Err(HostEventError::InvalidEnvelope(_))
        ));
        assert!(matches!(
            HostEventEnvelope::encode(&Unserializable),
            Err(HostEventError::Serialize(_))
        ));
    }
}

/// Keyboard event data forwarded from host into [`crate::Instance::dispatch_key`].
#[derive(Debug, Clone)]
pub struct KeyboardEvent {
    /// Human-readable key value (eg. `"a"`, `"Enter"`, `"Backspace"`).
    pub key: String,
    /// Physical key code (`"KeyA"`, `"Enter"`, etc.).
    pub code: String,
    /// Numeric virtual key code compatibility field.
    pub key_code: u32,
    /// Whether this key event is auto-repeated.
    pub repeat: bool,
    /// Modifier snapshot.
    pub shift_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub meta_key: bool,
}

/// A single input dispatch. Consumption is independent of repainting.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputResult {
    pub consumed: bool,
    pub needs_paint: bool,
    pub jobs_pending: bool,
}

impl From<crate::TickResult> for InputResult {
    fn from(tick: crate::TickResult) -> Self {
        Self {
            consumed: false,
            needs_paint: tick.needs_paint,
            jobs_pending: tick.jobs_pending,
        }
    }
}

impl InputResult {
    pub fn merge(self, other: Self) -> Self {
        Self {
            consumed: self.consumed || other.consumed,
            needs_paint: self.needs_paint || other.needs_paint,
            jobs_pending: self.jobs_pending || other.jobs_pending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    Paused,
    Stopped,
    Reentrant,
}

impl std::fmt::Display for InputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Paused => "Solite input is paused",
            Self::Stopped => "Solite worker stopped",
            Self::Reentrant => "cannot dispatch synchronously from the Solite worker",
        })
    }
}
impl std::error::Error for InputError {}

/// Stable for the lifetime of a pointer. Reserve u64::MAX for the mouse.
pub type PointerId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Mouse,
    Touch,
    Pen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// Button mask. Left, right and middle use bits 0, 1 and 2 respectively.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerButtons(pub u16);

/// Pointer location in logical client pixels.
#[derive(Debug, Clone, Copy)]
pub struct PointerEvent {
    pub id: PointerId,
    pub kind: PointerKind,
    pub phase: PointerPhase,
    pub x: f32,
    pub y: f32,
    pub button: Option<MouseButton>,
    pub buttons: PointerButtons,
    pub pressure: Option<f32>,
}

impl PointerEvent {
    pub const MOUSE_ID: PointerId = u64::MAX;

    /// Retain contact identity and button state while mapping to a UI surface.
    pub fn at(mut self, point: [f32; 2]) -> Self {
        [self.x, self.y] = point;
        self
    }

    /// Convert a mouse button or motion event. Route wheel events separately.
    pub(crate) fn mouse(x: f32, y: f32, event: MouseEvent) -> Self {
        let (phase, button, buttons) = match event {
            MouseEvent::Down { button, .. } => (
                PointerPhase::Down,
                Some(button),
                match button {
                    MouseButton::Left => 1,
                    MouseButton::Right => 2,
                    MouseButton::Middle => 4,
                },
            ),
            MouseEvent::Up { button, .. } => (PointerPhase::Up, Some(button), 0),
            MouseEvent::Move { .. } => (PointerPhase::Move, None, 0),
            MouseEvent::Wheel { .. } => panic!("use dispatch_wheel for scroll events"),
        };
        Self {
            id: Self::MOUSE_ID,
            kind: PointerKind::Mouse,
            phase,
            x,
            y,
            button,
            buttons: PointerButtons(buttons),
            pressure: None,
        }
    }
}

impl From<TouchEvent> for PointerEvent {
    fn from(event: TouchEvent) -> Self {
        let phase = match event.phase {
            TouchPhase::Started => PointerPhase::Down,
            TouchPhase::Moved => PointerPhase::Move,
            TouchPhase::Ended => PointerPhase::Up,
            TouchPhase::Cancelled => PointerPhase::Cancel,
        };
        Self {
            id: event.id,
            kind: PointerKind::Touch,
            phase,
            x: event.x,
            y: event.y,
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(MouseButton::Left),
            buttons: PointerButtons(u16::from(matches!(
                phase,
                PointerPhase::Down | PointerPhase::Move
            ))),
            pressure: None,
        }
    }
}

/// A hit-test result scoped to the instance and lifetime of the element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ElementHandle {
    pub(crate) instance: u64,
    pub(crate) node: NodeId,
    pub(crate) generation: u64,
}

impl ElementHandle {
    pub fn node_id(self) -> NodeId {
        self.node
    }
}

/// A logical navigation action, independent of the host input device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NavigationAction {
    Up,
    Down,
    Left,
    Right,
    Next,
    Previous,
    Submit,
    Cancel,
}
