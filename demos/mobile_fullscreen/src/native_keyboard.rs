//! UI-thread adapter mailbox. Geometry can coalesce, while edit operations
//! retain order and carry the focused editor's session ID.

use std::collections::VecDeque;
#[cfg(target_os = "ios")]
use std::ffi::{CStr, c_char};
use std::sync::Mutex;

use serde_json::{Value, json};
use solite::{
    Instance, KeyboardFrame, KeyboardPhase, NavigationAction, SurfaceRect, TextInputEvent,
};

#[derive(Default)]
struct Mailbox {
    latest: Option<KeyboardFrame>,
    edits: VecDeque<(u64, String)>,
    submitted_edits: u64,
    consumed_edits: u64,
    editor: String,
    forward_native: bool,
}

static MAILBOX: Mutex<Mailbox> = Mutex::new(Mailbox {
    latest: None,
    edits: VecDeque::new(),
    submitted_edits: 0,
    consumed_edits: 0,
    editor: String::new(),
    forward_native: false,
});

pub(crate) fn sample(frame: KeyboardFrame) {
    let mut state = MAILBOX.lock().unwrap();
    if state.latest.is_none_or(|previous| {
        (frame.transition, frame.sample) > (previous.transition, previous.sample)
    }) {
        state.latest = Some(frame);
    }
}

pub(crate) fn active() -> bool {
    MAILBOX.lock().unwrap().forward_native
}

pub(crate) fn reset() {
    *MAILBOX.lock().unwrap() = Mailbox::default();
}

pub(crate) fn drain(instance: &mut Instance) {
    let (frame, edits, submitted_edits) = {
        let mut state = MAILBOX.lock().unwrap();
        (
            state.latest.take(),
            std::mem::take(&mut state.edits),
            state.submitted_edits,
        )
    };
    if let Some(frame) = frame {
        let _ = instance.set_keyboard_frame(frame);
    }
    for (session, edit) in edits {
        let Ok(edit) = serde_json::from_str::<Value>(&edit) else {
            continue;
        };
        let position = |key| edit[key].as_u64().and_then(|n| usize::try_from(n).ok());
        let text = || edit["text"].as_str().unwrap_or_default().to_owned();
        let event = match edit["kind"].as_str() {
            Some("preedit") => TextInputEvent::Preedit {
                text: text(),
                cursor: position("a").zip(position("b")),
            },
            Some("commit") => TextInputEvent::Commit(text()),
            Some("replace") => {
                let Some((start, end)) = position("a").zip(position("b")) else {
                    continue;
                };
                TextInputEvent::ReplaceRange {
                    start,
                    end,
                    text: text(),
                }
            }
            Some("selection") => {
                let Some((anchor, focus)) = position("a").zip(position("b")) else {
                    continue;
                };
                TextInputEvent::SetSelection { anchor, focus }
            }
            Some("delete") => TextInputEvent::DeleteSurrounding {
                before: position("a").unwrap_or(0),
                after: position("b").unwrap_or(0),
            },
            Some("cancel") => TextInputEvent::Cancel,
            Some("submit") => TextInputEvent::Submit,
            Some("previous" | "next" | "done") => {
                if instance
                    .text_input_state()
                    .ok()
                    .flatten()
                    .is_some_and(|editor| editor.session == session)
                {
                    let _ = match edit["kind"].as_str() {
                        Some("previous") => {
                            instance.dispatch_navigation(NavigationAction::Previous)
                        }
                        Some("next") => instance.dispatch_navigation(NavigationAction::Next),
                        _ => instance.blur(),
                    };
                }
                continue;
            }
            _ => continue,
        };
        let _ = instance.dispatch_text_input_for_session(session, event);
    }
    MAILBOX.lock().unwrap().consumed_edits = submitted_edits;
}

pub(crate) fn update_editor(instance: &Instance) {
    let editor = instance.text_input_state().ok().flatten();
    let mut state = MAILBOX.lock().unwrap();
    let snapshot = editor.as_ref().map_or(Value::Null, |editor| json!({
        "session": editor.session, "text": editor.surrounding_text, "anchor": editor.anchor,
        "focus": editor.focus, "purpose": editor.purpose, "multiline": editor.multiline,
        "inputMode": editor.input_mode, "enterKeyHint": editor.enter_key_hint, "request": editor.activation,
        "caret": [editor.caret.x, editor.caret.y, editor.caret.width, editor.caret.height],
        "consumedEdits": state.consumed_edits
    }));
    state.editor = snapshot.to_string();
    state.forward_native = editor.is_some();
}

pub(crate) fn push_edit(session: u64, edit: String) -> u64 {
    let mut state = MAILBOX.lock().unwrap();
    state.edits.push_back((session, edit));
    state.submitted_edits += 1;
    state.submitted_edits
}

pub(crate) fn snapshot() -> String {
    MAILBOX.lock().unwrap().editor.clone()
}

#[unsafe(no_mangle)]
pub extern "C" fn solite_mobile_keyboard_frame(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    visible: u8,
    docked: u8,
    phase: u8,
    transition: u64,
    sequence: u64,
) {
    sample(KeyboardFrame {
        occlusion: (visible != 0).then(|| SurfaceRect::new(x, y, width, height)),
        visible: visible != 0,
        docked: docked != 0,
        phase: match phase {
            1 => KeyboardPhase::Opening,
            2 => KeyboardPhase::Closing,
            3 => KeyboardPhase::Interactive,
            _ => KeyboardPhase::Idle,
        },
        transition,
        sample: sequence,
        capabilities: solite::KeyboardCapabilities {
            native_accessory: true,
            ..Default::default()
        },
    });
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn solite_mobile_ime_edit(session: u64, json: *const c_char) -> u64 {
    if !json.is_null() {
        if let Ok(text) = unsafe { CStr::from_ptr(json) }.to_str() {
            return push_edit(session, text.to_owned());
        }
    }
    0
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn solite_mobile_ime_snapshot(out: *mut u8, capacity: usize) -> usize {
    let snapshot = snapshot();
    if !out.is_null() && capacity >= snapshot.len() {
        unsafe { std::ptr::copy_nonoverlapping(snapshot.as_ptr(), out, snapshot.len()) };
    }
    snapshot.len()
}
