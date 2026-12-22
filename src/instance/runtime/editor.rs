//! Bridge the committed value to Blitz's Parley editor. All host offsets
//! refer to committed UTF-8 text. The masked projection stays inside Solite.
use super::*;
use crate::instance::InstanceCore;
use crate::{Clipboard, SurfaceRect, TextInputEvent, TextInputPurpose, TextInputState};

impl InstanceCore {
    pub fn set_clipboard(&mut self, clipboard: Option<Arc<dyn Clipboard>>) {
        self.clipboard = clipboard;
    }

    pub fn text_input_state(&mut self) -> Result<Option<TextInputState>, InputError> {
        if self.focused_node_id.is_none() && self.js.focus_request.get().is_none() {
            return Ok(None);
        }
        self.prepare_input();
        let Some(id) = self.focused_node_id else {
            return Ok(None);
        };
        let inputs = self.js.inputs.borrow();
        let Some(input) = inputs
            .get(&id)
            .filter(|s| s.is_text_like() && !s.disabled() && !s.readonly())
        else {
            return Ok(None);
        };
        let doc = self.doc.borrow();
        let Some(node) = doc.get_node(id) else {
            return Ok(None);
        };
        let kind = node
            .element_data()
            .and_then(|e| e.attr(LocalName::from("type")));
        let purpose = if input.is_password() {
            TextInputPurpose::Password
        } else if input.editing.multiline {
            TextInputPurpose::Multiline
        } else {
            match kind {
                Some("number") => TextInputPurpose::Number,
                Some("search") => TextInputPurpose::Search,
                Some("email") => TextInputPurpose::Email,
                Some("url") => TextInputPurpose::Url,
                Some("tel") => TextInputPurpose::Tel,
                _ => TextInputPurpose::Text,
            }
        };
        let Some(caret) = Self::editor_caret(&doc, id) else {
            return Ok(None);
        };
        let hint = |name| node.attr(LocalName::from(name)).map(str::to_owned);
        let (surrounding_text, anchor, focus) = if input.is_password() {
            (String::new(), 0, 0)
        } else {
            (
                input.value().to_owned(),
                input.anchor_byte(),
                input.caret_byte_index(),
            )
        };
        Ok(Some(TextInputState {
            caret,
            session: self.text_input_session,
            activation: self.text_input_activation,
            multiline: input.editing.multiline,
            input_mode: hint("inputmode"),
            enter_key_hint: hint("enterkeyhint"),
            purpose,
            surrounding_text,
            anchor,
            focus,
            composing: input.editing.preedit.is_some(),
        }))
    }

    pub(super) fn editor_caret(doc: &BaseDocument, id: NodeId) -> Option<SurfaceRect> {
        let node = doc.get_node(id)?;
        let pos = node.absolute_position(0., 0.);
        let viewport = doc.viewport_scroll();
        let layout = node.final_layout();
        let mut caret = SurfaceRect::new(
            pos.x - viewport.x as f32 + layout.padding.left + layout.border.left,
            pos.y - viewport.y as f32 + layout.padding.top + layout.border.top,
            1.5,
            layout.content_box_height().max(1.),
        );
        if let Some(editor) = node
            .element_data()
            .and_then(|e| e.text_input_data())
            .map(|d| &d.editor)
            && let Some(cursor) = editor.cursor_geometry(1.5)
        {
            let scale = doc.viewport().scale();
            caret.x += cursor.x0 as f32 / scale;
            caret.y += cursor.y0 as f32 / scale + node.text_input_v_centering_offset() as f32;
            caret.height = ((cursor.y1 - cursor.y0) as f32 / scale).max(1.);
        }
        Some(caret)
    }

    /// Deliver a native edit only to the field that owned the IME session.
    pub fn dispatch_text_input_for_session(
        &mut self,
        session: u64,
        event: TextInputEvent,
    ) -> Result<InputResult, InputError> {
        let result = self.prepare_input();
        if session != self.text_input_session {
            return Ok(result);
        }
        self.apply_text_input(event, result)
    }

    pub fn dispatch_text_input(
        &mut self,
        event: TextInputEvent,
    ) -> Result<InputResult, InputError> {
        let result = self.prepare_input();
        self.apply_text_input(event, result)
    }

    fn apply_text_input(
        &mut self,
        event: TextInputEvent,
        mut result: InputResult,
    ) -> Result<InputResult, InputError> {
        result.consumed = self.pointers.modal.is_some();
        let Some(id) = self.focused_node_id else {
            return Ok(result);
        };
        let mut submit = false;
        let mut selection_only = false;
        let changed = {
            let mut inputs = self.js.inputs.borrow_mut();
            let Some(input) = inputs
                .get_mut(&id)
                .filter(|s| s.is_text_like() && !s.disabled() && !s.readonly())
            else {
                return Ok(result);
            };
            result.consumed = true;
            match event {
                TextInputEvent::Preedit { text, cursor } => {
                    let cursor = cursor
                        .filter(|&(a, b)| text.is_char_boundary(a) && text.is_char_boundary(b));
                    input.editing.preedit = (!text.is_empty()).then_some((text, cursor));
                    false
                }
                TextInputEvent::Cancel => {
                    input.editing.preedit = None;
                    false
                }
                TextInputEvent::SetSelection { anchor, focus } => {
                    selection_only = input.editing.preedit.is_none();
                    input.editing.preedit = None;
                    input.set_byte_selection(anchor, focus);
                    false
                }
                TextInputEvent::DeleteSurrounding { before, after } => {
                    input.editing.preedit = None;
                    input.delete_surrounding(before, after)
                }
                TextInputEvent::Commit(text) => {
                    input.editing.preedit = None;
                    if text.is_empty() {
                        input.edit(false, |s| s.delete_selection())
                    } else {
                        input.replace_text(&text, false)
                    }
                }
                TextInputEvent::ReplaceRange { start, end, text } => {
                    if start > end
                        || !input.value().is_char_boundary(start)
                        || !input.value().is_char_boundary(end)
                    {
                        return Ok(result);
                    }
                    input.editing.preedit = None;
                    input.set_byte_selection(start, end);
                    input.replace_text(&text, false)
                }
                TextInputEvent::Submit => {
                    input.editing.preedit = None;
                    submit = !input.editing.multiline;
                    !submit && input.replace_text("\n", false)
                }
            }
        };
        if selection_only && !self.keyboard_frame().visible {
            self.sync_input_render_text();
            self.reveal_editor_cursor();
            self.refresh_scroll();
        } else {
            self.invalidate_layout();
        }
        result.needs_paint = true;
        if changed {
            self.refresh_input_text(id);
            result = result.merge(self.emit_editor_input(id).into());
        } else if submit {
            result = result.merge(self.js.dispatch_event(id, "submit", 0., 0.).into());
        }
        Ok(result)
    }

    pub(super) fn emit_editor_input(&self, id: NodeId) -> TickResult {
        let snapshot = self.js.inputs.borrow().get(&id).map(|s| {
            (
                s.value().to_owned(),
                s.checked(),
                s.selection_start(),
                s.selection_end(),
            )
        });
        if let Some((value, checked, start, end)) = snapshot {
            self.js
                .dispatch_input_event(id, &value, checked, start, end)
        } else {
            TickResult::default()
        }
    }

    /// Ask the shaped layout to move in visual order, including bidi runs
    /// and wrapped lines. Copy only the selection back to the committed buffer.
    pub(super) fn visual_key(&mut self, id: NodeId, event: &KeyboardEvent) -> bool {
        if event.alt_key || event.ctrl_key || event.meta_key {
            return false;
        }
        let key = event.key.as_str();
        let multiline = {
            let inputs = self.js.inputs.borrow();
            let Some(input) = inputs.get(&id).filter(|s| {
                s.is_text_like()
                    && !s.is_password()
                    && !s.disabled()
                    && !s.value().is_empty()
                    && s.editing.preedit.is_none()
            }) else {
                return false;
            };
            input.editing.multiline
        };
        if !(matches!(key, "ArrowLeft" | "ArrowRight" | "Home" | "End")
            || (multiline && matches!(key, "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown")))
        {
            return false;
        }
        let mut selection = None;
        let mut doc = self.doc.borrow_mut();
        let height = doc
            .get_node(id)
            .map_or(0., |n| n.final_layout().content_box_height())
            * self.scale_factor as f32;
        doc.with_text_input(id, |mut driver| {
            let repeats = if matches!(key, "PageUp" | "PageDown") {
                let line = driver
                    .editor()
                    .cursor_geometry(1.)
                    .map_or(16., |r| (r.y1 - r.y0) as f32);
                (height / line.max(1.)).floor().clamp(1., 4096.) as usize
            } else {
                1
            };
            for _ in 0..repeats {
                match (key, event.shift_key) {
                    ("ArrowLeft", false) => driver.move_left(),
                    ("ArrowRight", false) => driver.move_right(),
                    ("Home", false) => driver.move_to_line_start(),
                    ("End", false) => driver.move_to_line_end(),
                    ("ArrowUp" | "PageUp", false) => driver.move_up(),
                    ("ArrowDown" | "PageDown", false) => driver.move_down(),
                    ("ArrowLeft", true) => driver.select_left(),
                    ("ArrowRight", true) => driver.select_right(),
                    ("Home", true) => driver.select_to_line_start(),
                    ("End", true) => driver.select_to_line_end(),
                    ("ArrowUp" | "PageUp", true) => driver.select_up(),
                    ("ArrowDown" | "PageDown", true) => driver.select_down(),
                    _ => return,
                }
            }
            let current = driver.editor();
            selection = Some((current.selection_anchor(), current.selection_focus()));
        });
        if let Some((anchor, focus)) = selection {
            self.js
                .inputs
                .borrow_mut()
                .get_mut(&id)
                .unwrap()
                .set_byte_selection(anchor, focus);
            return true;
        }
        false
    }
}

#[derive(Default)]
pub(in crate::instance) struct EditorGesture {
    last: Option<(web_time::Instant, PointerKind, f32, f32, u8)>,
    pub(super) touch: bool,
}

impl InstanceCore {
    pub(super) fn touch_handles(&self, selections: &[InputSelection]) -> Vec<InputCaret> {
        let Some(first) = selections.first().filter(|_| self.editor_gesture.touch) else {
            return vec![];
        };
        let last = selections.last().unwrap();
        let color = peniko::Color::from_rgb8(64, 144, 230);
        [
            (first.x, first.y + first.height),
            (last.x + last.width, last.y + last.height),
        ]
        .into_iter()
        .map(|(x, y)| InputCaret {
            x: x - 4.,
            y: y - 2.,
            width: 8.,
            height: 9.,
            color,
        })
        .collect()
    }

    pub(super) fn touch_handle_at(&self, event: PointerEvent) -> Option<usize> {
        if event.kind != PointerKind::Touch
            || event.phase != PointerPhase::Down
            || !self.editor_gesture.touch
        {
            return None;
        }
        self.touch_handles(&self.collect_input_selections())
            .iter()
            .position(|c| {
                (event.x - c.x - c.width / 2.).abs() < 11.
                    && (event.y - c.y - c.height / 2.).abs() < 12.
            })
    }

    pub(super) fn start_editor_drag(
        &mut self,
        id: NodeId,
        event: PointerEvent,
        handle: Option<usize>,
    ) -> bool {
        if self.focused_node_id != Some(id)
            || !self
                .js
                .inputs
                .borrow()
                .get(&id)
                .is_some_and(|s| s.is_text_like() && !s.disabled())
        {
            return false;
        }
        self.editor_gesture.touch = event.kind == PointerKind::Touch;
        if let Some(edge) = handle {
            let mut inputs = self.js.inputs.borrow_mut();
            let input = inputs.get_mut(&id).unwrap();
            let (start, end) = (input.selection_start(), input.selection_end());
            if edge == 0 {
                input.set_selection(end, start);
            } else {
                input.set_selection(start, end);
            }
            self.editor_gesture.last = None;
            return true;
        }
        let now = web_time::Instant::now();
        let clicks = self
            .editor_gesture
            .last
            .filter(|&(time, kind, x, y, count)| {
                kind == event.kind
                    && count < 3
                    && now.duration_since(time).as_millis() < 450
                    && (event.x - x).hypot(event.y - y) < 6.
            })
            .map_or(1, |(_, _, _, _, n)| n + 1);
        self.editor_gesture.last = Some((now, event.kind, event.x, event.y, clicks));
        self.position_editor_selection(id, event, clicks);
        true
    }

    pub(super) fn position_editor_selection(
        &mut self,
        id: NodeId,
        event: PointerEvent,
        clicks: u8,
    ) {
        if self.focused_node_id != Some(id) {
            return;
        }
        let mut doc = self.doc.borrow_mut();
        let Some(node) = doc.get_node(id) else { return };
        let origin = node.absolute_position(0., 0.);
        let layout = node.final_layout();
        let scroll = doc.viewport_scroll();
        let scale = self.scale_factor as f32;
        let x = (event.x + scroll.x as f32 - origin.x - layout.padding.left - layout.border.left)
            * scale;
        let y = (event.y + scroll.y as f32
            - origin.y
            - layout.padding.top
            - layout.border.top
            - node.text_input_v_centering_offset() as f32)
            * scale;
        let mut range = None;
        doc.with_text_input(id, |mut driver| {
            match clicks {
                0 => driver.extend_selection_to_point(x, y),
                2 => driver.select_word_at_point(x, y),
                3 => driver.select_hard_line_at_point(x, y),
                _ => driver.move_to_point(x, y),
            }
            let selection = driver.editor();
            range = Some((selection.selection_anchor(), selection.selection_focus()));
        });
        drop(doc);
        let mut inputs = self.js.inputs.borrow_mut();
        if let Some((anchor, focus)) = range
            && let Some(input) = inputs.get_mut(&id)
        {
            input.editing.preedit = None;
            if input.is_password() {
                input.set_selection(anchor / '•'.len_utf8(), focus / '•'.len_utf8());
            } else {
                input.set_byte_selection(anchor, focus);
            }
            drop(inputs);
            self.invalidate_layout();
        }
    }
}

#[cfg(feature = "a11y")]
fn run_id(id: NodeId) -> accesskit::NodeId {
    // Reserve the upper half for generated runs. Blitz IDs are slab indices.
    accesskit::NodeId((1u64 << 63) | id.as_u64())
}

#[cfg(feature = "a11y")]
pub(super) fn accessible_run(
    id: NodeId,
    node: &mut A11yNode,
    input: &crate::input::InputState,
) -> Option<(accesskit::NodeId, A11yNode)> {
    if !input.is_text_like() {
        return None;
    }
    node.clear_children();
    if input.is_password() {
        return None;
    }
    let run_id = run_id(id);
    let mut run = A11yNode::new(Role::TextRun);
    run.set_value(input.value());
    if let Some(bounds) = node.bounds() {
        run.set_bounds(bounds);
    }
    run.set_character_lengths(
        input
            .value()
            .chars()
            .map(|c| c.len_utf8() as u8)
            .collect::<Vec<_>>(),
    );
    node.push_child(run_id);
    let position = |character_index| accesskit::TextPosition {
        node: run_id,
        character_index,
    };
    node.set_text_selection(accesskit::TextSelection {
        anchor: position(input.anchor()),
        focus: position(input.caret()),
    });
    node.add_action(Action::SetTextSelection);
    if !input.readonly() {
        node.add_action(Action::ReplaceSelectedText);
    }
    Some((run_id, run))
}

#[cfg(feature = "a11y")]
impl InstanceCore {
    pub(super) fn accessible_edit(&mut self, id: NodeId, request: &ActionRequest) -> TickResult {
        let edited = {
            let mut inputs = self.js.inputs.borrow_mut();
            let Some(input) = inputs
                .get_mut(&id)
                .filter(|s| s.is_text_like() && !s.disabled() && !s.is_password())
            else {
                return TickResult::default();
            };
            match (&request.action, &request.data) {
                (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection)))
                    if selection.anchor.node == run_id(id)
                        && selection.focus.node == run_id(id) =>
                {
                    input.editing.preedit = None;
                    let byte = |pos: accesskit::TextPosition| {
                        char_index_to_byte_index(input.value(), pos.character_index)
                    };
                    input.set_byte_selection(byte(selection.anchor), byte(selection.focus));
                    false
                }
                (Action::ReplaceSelectedText, Some(ActionData::Value(text)))
                    if !input.readonly() =>
                {
                    input.editing.preedit = None;
                    if text.is_empty() {
                        input.edit(false, |s| s.delete_selection())
                    } else {
                        input.replace_text(text, false)
                    }
                }
                _ => return TickResult::default(),
            }
        };
        self.invalidate_layout();
        let mut result = TickResult::default();
        if edited {
            self.refresh_input_text(id);
            result = self.emit_editor_input(id);
        }
        result.needs_paint = true;
        result
    }
}
