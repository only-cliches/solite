use super::*;
use crate::input::InputState;
use crate::instance::InstanceCore;
use crate::{SurfaceRect, TextContextMenu, TextEditAction};

const ACTIONS: [(TextEditAction, &str); 4] = [
    (TextEditAction::Cut, "Cut"),
    (TextEditAction::Copy, "Copy"),
    (TextEditAction::Paste, "Paste"),
    (TextEditAction::SelectAll, "Select All"),
];

impl TextEditAction {
    fn enabled(self, input: &InputState) -> bool {
        if !input.is_text_like() || input.disabled() || input.editing.preedit.is_some() {
            return false;
        }
        match self {
            Self::Cut => !input.readonly() && !input.is_password() && input.has_selection(),
            Self::Copy => !input.is_password() && input.has_selection(),
            Self::Paste => !input.readonly(),
            Self::SelectAll => !input.value().is_empty(),
        }
    }
}

pub(in crate::instance) struct EditorMenu {
    pub(super) owner: ElementHandle,
    root: usize,
    rows: [usize; ACTIONS.len()],
    enabled: [bool; ACTIONS.len()],
    bounds: SurfaceRect,
    active: Option<usize>,
    pressed: Option<(PointerId, usize)>,
}

impl EditorMenu {
    pub(super) fn contains(&self, x: f32, y: f32) -> bool {
        self.bounds.contains(x, y)
    }

    pub(super) fn pressed_by(&self, id: PointerId) -> bool {
        self.pressed.is_some_and(|(pointer, _)| pointer == id)
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.contains(x, y) {
            return None;
        }
        let row = ((y - self.bounds.y) / (self.bounds.height / ACTIONS.len() as f32)) as usize;
        self.enabled
            .get(row)
            .copied()
            .unwrap_or(false)
            .then_some(row)
    }
}

impl InstanceCore {
    /// Ask the host to draw its native text menus instead of drawing them in Solite.
    pub fn set_host_text_context_menu(&mut self, enabled: bool) {
        self.close_editor_menu();
        self.host_text_context_menu = enabled;
    }

    /// Take the latest right-click menu request for display on the host UI thread.
    pub fn take_text_context_menu(&mut self) -> Result<Option<TextContextMenu>, InputError> {
        Ok(self.text_context_menu_request.take())
    }

    /// Apply a command picked from a host menu to its original, still-focused field.
    pub fn activate_text_context_menu(
        &mut self,
        menu: TextContextMenu,
        action: TextEditAction,
    ) -> Result<InputResult, InputError> {
        let mut result = self.prepare_input();
        let id = menu.owner.node;
        if self.focused_node_id == Some(id)
            && self.is_element_valid(menu.owner)
            && !crate::focus::is_hidden_in_document(&self.doc.borrow(), id)
            && menu.items().contains(&(action, true))
        {
            result = result.merge(self.run_editor_menu_action(id, action));
        }
        Ok(result)
    }

    pub(super) fn apply_editor_shortcut(
        &self,
        id: usize,
        event: &KeyboardEvent,
    ) -> Option<(bool, bool)> {
        if event.alt_key || !(event.ctrl_key || event.meta_key) {
            return None;
        }
        let action = match event.key.as_str() {
            "x" | "X" => TextEditAction::Cut,
            "c" | "C" => TextEditAction::Copy,
            "v" | "V" => TextEditAction::Paste,
            "a" | "A" => TextEditAction::SelectAll,
            _ => return None,
        };
        Some(self.apply_editor_action(id, action))
    }

    fn apply_editor_action(&self, id: usize, action: TextEditAction) -> (bool, bool) {
        let mut inputs = self.js.inputs.borrow_mut();
        let Some(input) = inputs.get_mut(&id).filter(|input| action.enabled(input)) else {
            return (false, false);
        };
        input.end_typing();
        if matches!(action, TextEditAction::SelectAll) {
            return (input.select_all(), false);
        }
        let shell = self.doc.borrow().shell_provider.clone();
        let changed = match action {
            TextEditAction::Cut | TextEditAction::Copy => {
                let Some(text) = input.selected_text() else {
                    return (false, false);
                };
                let copied = if let Some(clipboard) = &self.clipboard {
                    clipboard.write_text(&text);
                    true
                } else {
                    shell.set_clipboard_text(text).is_ok()
                };
                copied
                    && matches!(action, TextEditAction::Cut)
                    && input.edit(false, |s| s.delete_selection())
            }
            TextEditAction::Paste => {
                let text = match &self.clipboard {
                    Some(clipboard) => clipboard.read_text(),
                    None => shell.get_clipboard_text().ok(),
                };
                text.is_some_and(|text| input.replace_text(&text, false))
            }
            TextEditAction::SelectAll => unreachable!(),
        };
        (changed, changed)
    }

    pub(super) fn open_editor_menu(
        &mut self,
        owner: ElementHandle,
        event: PointerEvent,
    ) -> InputResult {
        let id = owner.node;
        if !self
            .js
            .inputs
            .borrow()
            .get(&id)
            .is_some_and(|s| s.is_text_like() && !s.disabled())
            || crate::focus::is_hidden_in_document(&self.doc.borrow(), id)
        {
            return InputResult::default();
        }

        let mut result: InputResult = self.set_focused_node(Some(id), event.x, event.y).into();
        if !self.is_element_valid(owner) {
            return result;
        }
        if self
            .js
            .inputs
            .borrow()
            .get(&id)
            .is_some_and(|s| !s.has_selection() && s.editing.preedit.is_none())
        {
            self.position_editor_selection(id, event, 1);
        }
        let Some(enabled) = self
            .js
            .inputs
            .borrow()
            .get(&id)
            .map(|s| ACTIONS.map(|(action, _)| action.enabled(s)))
        else {
            return result;
        };

        if self.host_text_context_menu {
            self.text_context_menu_request = Some(TextContextMenu {
                position: [event.x, event.y],
                owner,
                items: std::array::from_fn(|index| (ACTIONS[index].0, enabled[index])),
            });
            result.consumed = true;
            result.needs_paint |= self.needs_paint;
            return result;
        }

        let width = (self.width as f32).min(150.);
        let row_height = (self.height as f32 / ACTIONS.len() as f32).min(30.);
        let height = row_height * ACTIONS.len() as f32;
        let x = event.x.clamp(0., (self.width as f32 - width).max(0.));
        let y = if event.y + height > self.height as f32 {
            event.y - height
        } else {
            event.y
        }
        .clamp(0., (self.height as f32 - height).max(0.));

        self.close_editor_menu();
        let mut doc = self.doc.borrow_mut();
        let tag = || QualName::new(None, ns!(html), LocalName::from("div"));
        let root = doc.mutate().create_element(tag(), vec![]);
        doc.mutate().set_attribute(root, attr_qual("style"), &format!(
            "position:fixed;z-index:2147483647;pointer-events:none;box-sizing:border-box;display:block;\
             left:{x}px;top:{y}px;width:{width}px;height:{height}px;padding:0;margin:0;\
             background:#20252e;color:#f1f4fa;border-radius:6px;overflow:hidden;\
             box-shadow:0 2px 8px #0008;font:14px sans-serif;text-align:left;"
        ));
        let rows = std::array::from_fn(|row| {
            let node = doc.mutate().create_element(tag(), vec![]);
            let color = if enabled[row] { "#f1f4fa" } else { "#9299a7" };
            doc.mutate().set_attribute(node, attr_qual("style"), &format!(
                "box-sizing:border-box;display:block;height:{row_height}px;line-height:{row_height}px;\
                 padding:0 12px;margin:0;color:{color};white-space:nowrap;"
            ));
            let text = doc.create_text_node(ACTIONS[row].1);
            doc.mutate().append_children(node, &[text]);
            node
        });
        doc.mutate().append_children(root, &rows);
        doc.mutate().append_children(self.container_id, &[root]);
        self.editor_menu = Some(EditorMenu {
            owner,
            root,
            rows,
            enabled,
            bounds: SurfaceRect::new(x, y, width, height),
            active: None,
            pressed: None,
        });
        self.needs_paint = true;
        result.needs_paint = true;
        result.consumed = true;
        result
    }

    pub(super) fn close_editor_menu(&mut self) -> bool {
        self.text_context_menu_request = None;
        let Some(menu) = self.editor_menu.take() else {
            return false;
        };
        self.doc
            .borrow_mut()
            .mutate()
            .remove_and_drop_node(menu.root);
        self.needs_paint = true;
        true
    }

    pub(super) fn prune_editor_menu(&mut self) {
        if let Some(menu) = &self.editor_menu
            && (!self.is_element_valid(menu.owner)
                || crate::focus::is_hidden_in_document(&self.doc.borrow(), menu.owner.node)
                || self
                    .js
                    .inputs
                    .borrow()
                    .get(&menu.owner.node)
                    .is_none_or(|s| s.disabled() || !s.is_text_like()))
        {
            self.close_editor_menu();
        }
    }

    fn highlight_editor_menu(&mut self, row: Option<usize>) {
        let menu = self.editor_menu.as_mut().unwrap();
        if menu.active == row {
            return;
        }
        let mut doc = self.doc.borrow_mut();
        if let Some(old) = menu.active {
            doc.mutate()
                .remove_style_property(menu.rows[old], "background-color");
        }
        if let Some(index) = row {
            doc.mutate()
                .set_style_property(menu.rows[index], "background-color", "#365880");
        }
        menu.active = row;
        self.needs_paint = true;
    }

    fn activate_editor_menu(&mut self, row: Option<usize>) -> InputResult {
        let owner = self.editor_menu.as_ref().unwrap().owner;
        self.close_editor_menu();
        let mut result = InputResult {
            consumed: true,
            needs_paint: true,
            ..Default::default()
        };
        if let Some(row) = row {
            result = result.merge(self.run_editor_menu_action(owner.node, ACTIONS[row].0));
        }
        result
    }

    fn run_editor_menu_action(&mut self, id: usize, action: TextEditAction) -> InputResult {
        let (edited, emits_input) = self.apply_editor_action(id, action);
        if edited {
            self.refresh_input_text(id);
            self.needs_paint = true;
        }
        let mut result = InputResult {
            consumed: true,
            needs_paint: edited,
            ..Default::default()
        };
        if emits_input {
            result = result.merge(self.emit_editor_input(id).into());
        }
        result
    }

    pub(super) fn editor_menu_pointer(&mut self, event: PointerEvent) -> Option<InputResult> {
        let menu = self.editor_menu.as_mut()?;
        let inside = menu.contains(event.x, event.y);
        let row = menu.row_at(event.x, event.y);
        if !inside && !menu.pressed_by(event.id) {
            if event.phase == PointerPhase::Down {
                self.close_editor_menu();
            } else if event.phase == PointerPhase::Move {
                self.highlight_editor_menu(None);
            }
            return None;
        }
        match event.phase {
            PointerPhase::Down if event.button == Some(MouseButton::Left) => {
                menu.pressed = row.map(|index| (event.id, index));
            }
            PointerPhase::Move => self.highlight_editor_menu(row),
            PointerPhase::Up if menu.pressed_by(event.id) => {
                let action = row.filter(|&index| menu.pressed == Some((event.id, index)));
                return Some(self.activate_editor_menu(action));
            }
            PointerPhase::Cancel if menu.pressed_by(event.id) => {
                return Some(self.activate_editor_menu(None));
            }
            _ => {}
        }
        Some(InputResult {
            consumed: true,
            needs_paint: self.needs_paint,
            ..Default::default()
        })
    }

    pub(super) fn editor_menu_key(&mut self, event: &KeyboardEvent) -> Option<InputResult> {
        let menu = self.editor_menu.as_ref()?;
        match event.key.as_str() {
            "Escape" => return Some(self.activate_editor_menu(None)),
            "Enter" | " " | "Space" => return Some(self.activate_editor_menu(menu.active)),
            "ArrowUp" | "ArrowDown" => {
                let forward = event.key == "ArrowDown";
                let len = ACTIONS.len();
                let base = menu.active.unwrap_or(if forward { len - 1 } else { 0 });
                let next = (1..=len)
                    .map(|step| {
                        if forward {
                            (base + step) % len
                        } else {
                            (base + len - step) % len
                        }
                    })
                    .find(|&index| menu.enabled[index]);
                self.highlight_editor_menu(next);
            }
            _ => {
                self.close_editor_menu();
                return None;
            }
        }
        Some(InputResult {
            consumed: true,
            needs_paint: self.needs_paint,
            ..Default::default()
        })
    }
}
