//! Browser text input bridge for a WASM Solite instance.
use crate::{InputError, InputResult, Instance, KeyboardEvent, TextInputEvent};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, prelude::*};

#[wasm_bindgen(module = "/platform/web/text_input.js")]
extern "C" {
    type BrowserAdapter;
    #[wasm_bindgen(js_name = attachTextInput)]
    fn attach(canvas: &web_sys::Element, callback: &js_sys::Function) -> BrowserAdapter;
    #[wasm_bindgen(method, js_name = update)]
    fn update(this: &BrowserAdapter, state: &JsValue);
    #[wasm_bindgen(method, js_name = geometry)]
    fn geometry(this: &BrowserAdapter) -> JsValue;
    #[wasm_bindgen(method, js_name = dispose)]
    fn dispose(this: &BrowserAdapter);
}

pub struct WebKeyboard {
    adapter: BrowserAdapter,
    events: Rc<RefCell<Vec<serde_json::Value>>>,
    _callback: Closure<dyn FnMut(JsValue)>,
    occlusion: Option<Option<crate::SurfaceRect>>,
}

impl WebKeyboard {
    pub fn new(canvas: &web_sys::Element) -> Self {
        Self::with_wake(canvas, || {})
    }

    /// Create an adapter that wakes an idle host when browser input or viewport geometry changes.
    pub fn with_wake(canvas: &web_sys::Element, wake: impl Fn() + 'static) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let queue = events.clone();
        let callback = Closure::new(move |value: JsValue| {
            if let Ok(json) = js_sys::JSON::stringify(&value)
                && let Some(json) = json.as_string()
                && let Ok(value) = serde_json::from_str(&json)
            {
                queue.borrow_mut().push(value);
                wake();
            }
        });
        let adapter = attach(canvas, callback.as_ref().unchecked_ref());
        Self {
            adapter,
            events,
            _callback: callback,
            occlusion: None,
        }
    }

    /// Drain browser edits, then synchronize focus. Call after pointer input and on each frame.
    pub fn sync(&mut self, instance: &mut Instance) -> Result<InputResult, InputError> {
        let mut result = InputResult::default();
        for value in self.events.borrow_mut().drain(..) {
            let Some(session) = value["session"].as_u64() else {
                continue;
            };
            let Some(state) = instance.text_input_state()? else {
                continue;
            };
            if state.session != session {
                continue;
            }
            let text = value["text"].as_str().unwrap_or_default().to_owned();
            let event = match value["kind"].as_str().unwrap_or_default() {
                "preedit" => Some(TextInputEvent::Preedit {
                    cursor: Some((text.len(), text.len())),
                    text,
                }),
                "commit" => Some(TextInputEvent::Commit(text)),
                "submit" => Some(TextInputEvent::Submit),
                "cancel" => Some(TextInputEvent::Cancel),
                "replace" => Some(TextInputEvent::ReplaceRange {
                    start: value["start"].as_u64().unwrap_or(0) as usize,
                    end: value["end"].as_u64().unwrap_or(0) as usize,
                    text,
                }),
                "selection" => {
                    let anchor = value["anchor"].as_u64().unwrap_or(0) as usize;
                    let focus = value["focus"].as_u64().unwrap_or(0) as usize;
                    Some(TextInputEvent::SetSelection { anchor, focus })
                }
                "backspace" | "delete" => {
                    let key = if value["kind"] == "backspace" {
                        "Backspace"
                    } else {
                        "Delete"
                    };
                    result = result.merge(instance.dispatch_key_down(KeyboardEvent {
                        key: key.into(),
                        code: key.into(),
                        key_code: if key == "Delete" { 46 } else { 8 },
                        repeat: false,
                        shift_key: false,
                        ctrl_key: false,
                        alt_key: false,
                        meta_key: false,
                    })?);
                    None
                }
                _ => None,
            };
            if let Some(event) = event {
                result = result.merge(instance.dispatch_text_input_for_session(session, event)?);
            }
        }
        let state = instance.text_input_state()?;
        let (width, height) = instance.size();
        let geometry = self.adapter.geometry();
        let number = |key: &str| {
            js_sys::Reflect::get(&geometry, &key.into())
                .ok()
                .and_then(|v| v.as_f64())
        };
        let occlusion = if geometry.is_null() || geometry.is_undefined() {
            None
        } else {
            match (number("x"), number("y"), number("width"), number("height")) {
                (Some(x), Some(y), Some(w), Some(h)) => Some(crate::SurfaceRect::new(
                    (x * width as f64) as f32,
                    (y * height as f64) as f32,
                    (w * width as f64) as f32,
                    (h * height as f64) as f32,
                )),
                _ => None,
            }
        };
        if self.occlusion != Some(occlusion) {
            let previous = instance.keyboard_frame();
            let (transition, sample) = if previous.sample == u64::MAX {
                (previous.transition.saturating_add(1), 0)
            } else {
                (previous.transition, previous.sample + 1)
            };
            if instance.set_keyboard_frame(crate::KeyboardFrame {
                occlusion,
                visible: occlusion.is_some(),
                docked: occlusion.is_some(),
                transition,
                sample,
                ..Default::default()
            }) {
                self.occlusion = Some(occlusion);
            }
            result.needs_paint = true;
        }

        let data = state.map(|s| serde_json::json!({
            "session": s.session, "activation": s.activation, "purpose": s.purpose,
            "inputMode": s.input_mode, "enterKeyHint": s.enter_key_hint, "multiline": s.multiline,
            "caret": {"x":s.caret.x,"y":s.caret.y}, "width":width, "height":height,
            "text": s.surrounding_text, "anchor": s.anchor, "focus": s.focus, "composing": s.composing
        }));
        let json = serde_json::to_string(&data).unwrap();
        self.adapter.update(&js_sys::JSON::parse(&json).unwrap());
        Ok(result)
    }
}
impl Drop for WebKeyboard {
    fn drop(&mut self) {
        self.adapter.dispose();
    }
}
