use super::*;
use crate::focus::{is_hidden_in_document, is_within};
use crate::instance::InstanceCore;
use crate::navigation;
use style::invalidation::element::restyle_hints::RestyleHint;

#[derive(Default)]
pub(in crate::instance) struct FocusState {
    initialized: bool,
    keyboard: bool,
    // Keep the opener of every active dialog, so nested dismissals restore
    // focus even when several dialogs disappear during a single update.
    dialogs: Vec<(ElementHandle, Option<ElementHandle>)>,
}

impl FocusState {
    pub(super) fn apply_visibility(&self, doc: &mut BaseDocument, id: NodeId) {
        doc.snapshot_node_and(id, ElementState::FOCUSRING, |node| {
            node.element_state_mut()
                .set(ElementState::FOCUSRING, self.keyboard);
            node.set_restyle_hint(RestyleHint::restyle_subtree());
        });
    }
}

impl InstanceCore {
    fn eligible_for_focus(&self, id: NodeId) -> bool {
        let doc = self.doc.borrow();
        !is_hidden_in_document(&doc, id)
            && !disabled_control_at(&doc, id)
            && self
                .pointers
                .modal
                .is_none_or(|modal| is_within(&doc, id, modal))
    }

    pub(super) fn control_order(&self) -> Vec<NodeId> {
        let doc = self.doc.borrow();
        let mut order = crate::focus::collect_tab_order(&doc, &self.js.inputs, &self.js.selects);
        if let Some(modal) = self.pointers.modal {
            order.retain(|&id| is_within(&doc, id, modal));
        }
        order
    }

    pub(super) fn set_keyboard_mode(&mut self, keyboard: bool) {
        if self.focus.keyboard != keyboard {
            self.focus.keyboard = keyboard;
            if let Some(id) = self.focused_node_id {
                self.focus.apply_visibility(&mut self.doc.borrow_mut(), id);
                self.invalidate_layout();
            }
        }
    }

    // Called after CSS resolution. A hidden or detached control can no longer
    // receive input, including during the first dispatch after a state patch.
    pub(super) fn reconcile_focus(&mut self) -> bool {
        let modal = self.pointers.modal.map(|id| self.element_handle(id));
        let previous = self.focus.dialogs.last().map(|&(id, _)| id);
        let changed = previous != modal;
        let initial = !std::mem::replace(&mut self.focus.initialized, true);
        let old = self.focused_node_id;
        let request = self.js.focus_request.take();
        if request.is_none()
            && !changed
            && !initial
            && old.is_none_or(|id| self.eligible_for_focus(id))
        {
            return false;
        }

        let mut restore = None;
        if changed {
            while let Some(&(current, opener)) = self.focus.dialogs.last() {
                if Some(current) == modal
                    || (modal.is_some()
                        && self.is_element_valid(current)
                        && !is_hidden_in_document(&self.doc.borrow(), current.node))
                {
                    break;
                }
                restore = opener;
                self.focus.dialogs.pop();
            }
            if let Some(current) = modal
                && self.focus.dialogs.last().map(|d| d.0) != Some(current)
            {
                let opener = restore
                    .take()
                    .or_else(|| old.map(|id| self.element_handle(id)));
                self.focus.dialogs.push((current, opener));
            }
        }
        let order = self.control_order();
        let next = match request {
            Some((id, true)) if self.eligible_for_focus(id) => Some(id),
            Some((id, false)) if old == Some(id) => None,
            _ if !changed && !initial && old.is_some_and(|id| self.eligible_for_focus(id)) => old,
            _ => restore
                .filter(|h| self.is_element_valid(*h) && self.eligible_for_focus(h.node))
                .map(|h| h.node)
                .or_else(|| navigation::initial(&self.doc.borrow(), &order))
                .or_else(|| modal.and_then(|_| order.first().copied())),
        };
        if old == next {
            return false;
        }
        self.set_focused_node(next, 0., 0.);
        if let Some(id) = next {
            navigation::reveal(&mut self.doc.borrow_mut(), id);
        }
        true
    }

    pub(super) fn navigate_to(&mut self, id: NodeId) -> InputResult {
        self.set_keyboard_mode(true);
        let tick = self.set_focused_node(Some(id), 0., 0.);
        navigation::reveal(&mut self.doc.borrow_mut(), id);
        self.invalidate_layout();
        InputResult {
            consumed: true,
            needs_paint: true,
            jobs_pending: tick.jobs_pending,
        }
    }

    /// Focus a mounted element. Stale, disabled, hidden and out-of-scope
    /// targets are ignored.
    pub fn focus(&mut self, handle: ElementHandle) -> Result<InputResult, InputError> {
        let result = self.prepare_input();
        if self.is_element_valid(handle) && self.eligible_for_focus(handle.node) {
            return Ok(result.merge(self.navigate_to(handle.node)));
        }
        Ok(result)
    }

    pub fn focus_by_id(&mut self, id: &str) -> Result<InputResult, InputError> {
        let result = self.prepare_input();
        let mut target = None;
        self.doc.borrow().visit(|node_id, node| {
            if target.is_none()
                && node
                    .element_data()
                    .is_some_and(|e| e.attr(LocalName::from("id")) == Some(id))
            {
                target = Some(node_id);
            }
        });
        if let Some(id) = target.filter(|&id| self.eligible_for_focus(id)) {
            return Ok(result.merge(self.navigate_to(id)));
        }
        Ok(result)
    }

    pub fn focused_element(&mut self) -> Result<Option<ElementHandle>, InputError> {
        self.prepare_input();
        Ok(self.focused_node_id.map(|id| self.element_handle(id)))
    }

    /// Dispatch one logical controller action. Controls that edit a value
    /// take precedence over spatial focus movement.
    pub fn dispatch_navigation(
        &mut self,
        action: NavigationAction,
    ) -> Result<InputResult, InputError> {
        let mut result = self.navigate(action)?;
        // Dialog handlers may open another scope or remove the focused node.
        // Complete the focus transition before reporting consumption.
        if self.needs_layout {
            self.resolve_layout();
            result.needs_paint = true;
        }
        Ok(result)
    }

    pub(super) fn route_navigation_handler(
        &mut self,
        id: NodeId,
        action: NavigationAction,
        result: &mut InputResult,
    ) -> bool {
        use NavigationAction::*;
        let (tick, consumed) = self.js.dispatch_navigation_event(
            id,
            match action {
                Up => "up",
                Down => "down",
                Left => "left",
                Right => "right",
                Next => "next",
                Previous => "previous",
                Submit => "submit",
                Cancel => "cancel",
            },
        );
        if tick.needs_paint || consumed {
            self.invalidate_layout();
        }
        *result = result.merge(tick.into());
        if consumed {
            result.consumed = true;
            result.needs_paint = true;
            self.resolve_layout();
        }
        consumed
    }

    fn navigate(&mut self, action: NavigationAction) -> Result<InputResult, InputError> {
        use NavigationAction::*;
        let mut result = self.prepare_input();
        self.set_keyboard_mode(true);
        result.needs_paint |= self.needs_paint;
        result.consumed = self.pointers.modal.is_some();
        if let Some(id) = self.focused_node_id {
            let select = self.js.selects.borrow().get(&id).map(|s| s.is_open());
            let key = if select == Some(true) {
                match action {
                    Up => Some("ArrowUp"),
                    Down => Some("ArrowDown"),
                    Submit => Some("Enter"),
                    Cancel => Some("Escape"),
                    _ => None,
                }
            } else if select.is_some() && action == Submit {
                Some("Enter")
            } else {
                let inputs = self.js.inputs.borrow();
                let state = inputs.get(&id);
                match action {
                    Left | Right
                        if state
                            .is_some_and(|s| s.is_range() || s.is_text_like() || s.is_radio()) =>
                    {
                        Some(if action == Left {
                            "ArrowLeft"
                        } else {
                            "ArrowRight"
                        })
                    }
                    Up | Down if state.is_some_and(|s| s.is_number() || s.editing.multiline) => {
                        Some(if action == Up { "ArrowUp" } else { "ArrowDown" })
                    }
                    Submit if state.is_some() || is_button_node(&self.doc.borrow(), id) => {
                        Some("Enter")
                    }
                    _ => None,
                }
            };
            if let Some(key) = key {
                let tick = self.dispatch_key(
                    "keydown",
                    KeyboardEvent {
                        key: key.into(),
                        code: key.into(),
                        key_code: 0,
                        repeat: false,
                        ctrl_key: false,
                        shift_key: false,
                        alt_key: false,
                        meta_key: false,
                    },
                );
                result.consumed = true;
                result.needs_paint |= self.needs_paint;
                return Ok(result.merge(tick.into()));
            }
            if self.route_navigation_handler(id, action, &mut result) {
                return Ok(result);
            }
        }
        if matches!(action, Submit | Cancel) {
            let name = if action == Submit { "click" } else { "cancel" };
            let target = self.focused_node_id.or(self.pointers.modal).filter(|&id| {
                self.js
                    .find_handler_up(&self.doc.borrow(), id, name)
                    .is_some()
            });
            if let Some(id) = target {
                let tick = self.js.dispatch_event(id, name, 0., 0.);
                if tick.needs_paint {
                    self.invalidate_layout();
                }
                result.consumed = true;
                result = result.merge(tick.into());
            }
            return Ok(result);
        }
        let order = self.control_order();
        let next = if self.focused_node_id.is_some_and(|id| order.contains(&id)) {
            navigation::choose(&self.doc.borrow(), &order, self.focused_node_id, action)
        } else if action == Previous {
            order.last().copied()
        } else {
            order.first().copied()
        };
        if let Some(next) = next {
            result = result.merge(self.navigate_to(next));
        }
        Ok(result)
    }
}
