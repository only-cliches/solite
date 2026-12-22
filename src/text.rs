//! Host text services. Offsets refer to UTF-8 bytes in committed text, except
//! for preedit cursors, which are relative to the marked string.
use crate::{ElementHandle, SurfaceRect};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputEvent {
    /// Replace the current marked text. A missing cursor hides the caret.
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    /// Replace the current selection (or marked text) and finish composition.
    Commit(String),
    /// Replace an explicit range of committed UTF-8 bytes, e.g. autocorrection.
    ReplaceRange {
        start: usize,
        end: usize,
        text: String,
    },
    SetSelection {
        anchor: usize,
        focus: usize,
    },
    Cancel,
    /// Delete the selection and the given byte counts on either side of it.
    DeleteSurrounding {
        before: usize,
        after: usize,
    },
    Submit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TextInputPurpose {
    Text,
    Multiline,
    Password,
    Search,
    Email,
    Number,
    Url,
    Tel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextInputState {
    /// Instance-local logical pixels.
    pub caret: SurfaceRect,
    /// Changes on every logical focus handoff.
    pub session: u64,
    /// Increments when a user taps the already focused editor.
    pub activation: u64,
    pub multiline: bool,
    pub input_mode: Option<String>,
    pub enter_key_hint: Option<String>,
    pub purpose: TextInputPurpose,
    /// Empty for password fields. Selection offsets are also redacted.
    pub surrounding_text: String,
    pub anchor: usize,
    pub focus: usize,
    pub composing: bool,
}

/// Synchronous clipboard supplied by the host. On threaded instances the
/// worker invokes these methods during dispatch. A host requiring a main
/// thread clipboard can cache a snapshot before dispatch and enqueue writes.
pub trait Clipboard: Send + Sync {
    fn read_text(&self) -> Option<String>;
    fn write_text(&self, text: &str);

    /// Report whether clipboard ownership was acquired before cutting text.
    fn try_write_text(&self, text: &str) -> bool {
        self.write_text(text);
        true
    }
}

/// Commands shared by keyboard shortcuts and text-field context menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEditAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// A request to show a host-rendered context menu for a text field.
#[derive(Clone, Debug)]
pub struct TextContextMenu {
    /// The position of the secondary click in instance-local logical pixels.
    pub position: [f32; 2],
    pub(crate) owner: ElementHandle,
    pub(crate) items: [(TextEditAction, bool); 4],
}

impl TextContextMenu {
    /// The menu commands paired with their enabled states.
    pub fn items(&self) -> &[(TextEditAction, bool)] {
        &self.items
    }
}
