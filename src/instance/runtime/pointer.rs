//! Per-contact routing. A pointer can be pressed on one node, hover another,
//! and be captured by an ancestor. Keep these identities independent.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::instance::InstanceCore;

pub(in crate::instance) struct PointerRegistry {
    instance: u64,
    published: Vec<NodeId>,
    contacts: HashMap<PointerId, PointerState>,
    pub(super) modal: Option<NodeId>,
}

impl Default for PointerRegistry {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            published: Vec::new(),
            instance: NEXT.fetch_add(1, Ordering::Relaxed),
            contacts: HashMap::new(),
            modal: None,
        }
    }
}

impl PointerRegistry {
    pub(super) fn is_user_scrolling(&self) -> bool {
        self.contacts.values().any(|pointer| {
            pointer.scrollbar_drag.is_some()
                || pointer.motion.as_ref().is_some_and(|motion| {
                    motion.panned() && matches!(motion.mode, GestureMode::Pan { .. })
                })
        })
    }
}

#[derive(Default)]
pub(super) struct PointerState {
    last: Option<PointerEvent>,
    hover: Option<ElementHandle>,
    capture: Option<ElementHandle>,
    pressed: Option<ElementHandle>,
    activation: Option<ElementHandle>,
    button: Option<MouseButton>,
    selecting: Option<NodeId>,
    motion: Option<ActiveTouch>,
    pub(super) scrollbar_drag: Option<ScrollbarDrag>,
    pub(super) range_drag_id: Option<NodeId>,
}

impl PointerState {
    fn captured(&self) -> bool {
        self.capture.is_some() || self.scrollbar_drag.is_some() || self.range_drag_id.is_some()
    }
}

impl InstanceCore {
    pub(super) fn publish_interactions(&mut self) {
        let ids: Vec<_> = self
            .focused_node_id
            .into_iter()
            .chain(self.pointers.contacts.values().filter_map(|p| {
                p.capture
                    .map(|h| h.node)
                    .or(p.range_drag_id)
                    .or_else(|| p.pressed.map(|h| h.node))
            }))
            .collect();
        if ids != self.pointers.published {
            self.js.set_interaction_nodes(&ids);
            self.pointers.published = ids;
        }
    }

    pub(super) fn prepare_input(&mut self) -> InputResult {
        let result = self.tick();
        if self.needs_layout {
            self.resolve_layout();
        }
        result.into()
    }

    pub(super) fn element_handle(&self, node: NodeId) -> ElementHandle {
        ElementHandle {
            instance: self.pointers.instance,
            node,
            generation: self.js.node_generation(node),
        }
    }

    pub fn is_element_valid(&self, handle: ElementHandle) -> bool {
        if self.element_handle(handle.node) != handle {
            return false;
        }
        let doc = self.doc.borrow();
        let mut id = Some(handle.node);
        while let Some(node) = id {
            if node == self.container_id {
                return true;
            }
            id = doc.get_node(node).and_then(|n| n.parent);
        }
        false
    }

    /// Resolve pending state and return the deepest mounted hit, in logical pixels.
    pub fn hit_test(&mut self, x: f32, y: f32) -> Result<Option<ElementHandle>, InputError> {
        self.prepare_input();
        Ok(self.pointer_hit(x, y))
    }

    pub(super) fn pointer_hit(&self, x: f32, y: f32) -> Option<ElementHandle> {
        if !(0.0..self.width as f32).contains(&x) || !(0.0..self.height as f32).contains(&y) {
            return None;
        }
        if let Some(menu) = &self.editor_menu
            && menu.contains(x, y)
        {
            return Some(menu.owner);
        }
        let hit = self.hit_node_id(x, y)?;
        if self
            .pointers
            .modal
            .is_some_and(|modal| !crate::focus::is_within(&self.doc.borrow(), hit, modal))
        {
            return None;
        }
        let handle = self.element_handle(hit);
        self.is_element_valid(handle).then_some(handle)
    }

    fn activation_target(&self, hit: ElementHandle, name: &str) -> Option<ElementHandle> {
        let doc = self.doc.borrow();
        if disabled_control_at(&doc, hit.node) {
            return None;
        }
        let mut id = Some(hit.node);
        while let Some(index) = id {
            let node = doc.get_node(index)?;
            if node.element_data().is_some_and(|e| {
                matches!(
                    &*e.name.local,
                    "button" | "input" | "select" | "textarea" | "option"
                ) || (&*e.name.local == "a" && e.attr(LocalName::from("href")).is_some())
            }) || self
                .js
                .handlers
                .borrow()
                .contains_key(&(index, name.into()))
                || self
                    .js
                    .handlers
                    .borrow()
                    .contains_key(&(index, format!("{name}:capture")))
                || self.popup_option_for_hit(index).is_some()
            {
                return Some(self.element_handle(index));
            }
            id = node.parent;
        }
        None
    }

    pub fn has_pointer_capture(&self, id: PointerId) -> bool {
        self.editor_menu
            .as_ref()
            .is_some_and(|menu| menu.pressed_by(id))
            || self
                .pointers
                .contacts
                .get(&id)
                .is_some_and(|p| p.captured())
    }

    fn emit_pointer(
        &mut self,
        target: ElementHandle,
        name: &str,
        event: PointerEvent,
        capture: Option<ElementHandle>,
        result: &mut InputResult,
    ) -> crate::js::PointerResponse {
        let reply =
            self.js
                .dispatch_pointer_event(target.node, name, event, capture.map(|c| c.node));
        if reply.result.needs_paint {
            self.invalidate_layout();
        }
        *result = result.merge(reply.result.into());
        result.consumed |= reply.consumed;
        reply
    }

    fn change_capture(
        &mut self,
        state: &mut PointerState,
        next: Option<ElementHandle>,
        event: PointerEvent,
        result: &mut InputResult,
    ) {
        if state.capture == next {
            return;
        }
        if let Some(old) = state.capture.take() {
            self.emit_pointer(old, "lostpointercapture", event, None, result);
        }
        if let Some(new) = next.filter(|h| self.is_element_valid(*h)) {
            state.capture = Some(new);
            result.consumed = true;
            self.emit_pointer(new, "gotpointercapture", event, Some(new), result);
        }
    }

    fn change_hover(
        &mut self,
        state: &mut PointerState,
        next: Option<ElementHandle>,
        event: PointerEvent,
        result: &mut InputResult,
    ) {
        if state.hover == next {
            return;
        }
        let path = |target: Option<ElementHandle>| {
            let mut ancestors = Vec::new();
            let mut current = target.filter(|h| self.is_element_valid(*h));
            let doc = self.doc.borrow();
            while let Some(node) = current {
                ancestors.push(node);
                current = doc
                    .get_node(node.node)
                    .and_then(|n| n.parent)
                    .map(|id| self.element_handle(id));
            }
            ancestors
        };
        let mut old_path = path(state.hover);
        let mut new_path = path(next);
        while !old_path.is_empty() && old_path.last() == new_path.last() {
            old_path.pop();
            new_path.pop();
        }
        if let Some(old) = state.hover.take().filter(|h| self.is_element_valid(*h)) {
            self.emit_pointer(old, "pointerout", event, None, result);
            for node in old_path {
                self.emit_pointer(node, "pointerleave", event, None, result);
            }
        }
        if let Some(new) = next {
            self.emit_pointer(new, "pointerover", event, None, result);
            for node in new_path.into_iter().rev() {
                self.emit_pointer(node, "pointerenter", event, None, result);
            }
        }
        state.hover = next;
    }

    fn cancel_contact(&mut self, mut state: PointerState) -> InputResult {
        let mut result = InputResult::default();
        let Some(mut event) = state.last else {
            return result;
        };
        event.phase = PointerPhase::Cancel;
        event.buttons = PointerButtons::default();
        if let Some(target) = state.capture.or(state.pressed) {
            result.consumed = state.captured() || state.activation.is_some();
            self.emit_pointer(target, "pointercancel", event, state.capture, &mut result);
        }
        self.change_capture(&mut state, None, event, &mut result);
        self.change_hover(&mut state, None, event, &mut result);
        if state
            .pressed
            .is_some_and(|h| Some(h.node) == self.active_node_id)
        {
            result.needs_paint |= self.set_active_to_node(None);
        }
        if result.needs_paint {
            self.invalidate_layout();
        }
        result
    }

    pub(super) fn prune_detached_pointers(&mut self) {
        let stale: Vec<_> = self
            .pointers
            .contacts
            .iter()
            .filter_map(|(&id, p)| {
                [p.capture, p.pressed]
                    .into_iter()
                    .flatten()
                    .any(|h| !self.is_element_valid(h))
                    .then_some(id)
            })
            .collect();
        for id in stale {
            if let Some(state) = self.pointers.contacts.remove(&id) {
                self.cancel_contact(state);
            }
        }
    }

    pub fn cancel_pointers(&mut self) -> Result<InputResult, InputError> {
        let mut result = InputResult::default();
        result.needs_paint |= self.close_editor_menu();
        for (_, state) in std::mem::take(&mut self.pointers.contacts) {
            result = result.merge(self.cancel_contact(state));
        }
        self.momentum = None;
        result.needs_paint |= self.set_active_to_node(None);
        result.needs_paint |= self.set_hover_to_node(-1., -1., None);
        if result.needs_paint {
            self.invalidate_layout();
        }
        Ok(result)
    }

    pub fn dispatch_mouse(
        &mut self,
        x: f32,
        y: f32,
        event: MouseEvent,
    ) -> Result<InputResult, InputError> {
        if let MouseEvent::Wheel {
            delta_x, delta_y, ..
        } = event
        {
            return self.dispatch_wheel(x, y, delta_x, delta_y);
        }
        self.dispatch_pointer(PointerEvent::mouse(x, y, event))
    }

    pub fn dispatch_touch(&mut self, event: TouchEvent) -> Result<InputResult, InputError> {
        self.dispatch_pointer(event.into())
    }

    pub fn dispatch_pointer(&mut self, event: PointerEvent) -> Result<InputResult, InputError> {
        let previous = self.prepare_input();
        Ok(previous.merge(self.dispatch_prepared_pointer(event)?))
    }

    fn dispatch_prepared_pointer(
        &mut self,
        mut event: PointerEvent,
    ) -> Result<InputResult, InputError> {
        use PointerPhase::*;
        let mut result = InputResult::default();
        if let Some(menu_input) = self.editor_menu_pointer(event) {
            return Ok(result.merge(menu_input));
        }
        // Input preparation already resolved earlier work. Only new event
        // effects should dirty that geometry again.
        let mut state = self.pointers.contacts.remove(&event.id).unwrap_or_default();
        if event.id == PointerEvent::MOUSE_ID
            && event.phase == Move
            && let Some(last) = state.last
        {
            event.buttons = last.buttons;
        }
        let (x, y) = (event.x, event.y);
        if event.phase == Cancel {
            state.last = Some(event);
            return Ok(result.merge(self.cancel_contact(state)));
        }
        if event.kind == PointerKind::Touch && event.phase != Down && state.motion.is_none() {
            return Ok(result);
        }
        if event.phase == Down && state.pressed.is_some() {
            result = result.merge(self.cancel_contact(state));
            state = PointerState::default();
        }
        state.last = Some(event);
        let handle = self.touch_handle_at(event);
        let hit = handle
            .and(self.focused_node_id)
            .map(|id| self.element_handle(id))
            .or_else(|| self.pointer_hit(x, y));
        if self.pointers.modal.is_some() {
            result.consumed = true;
            if hit.is_none() && !state.captured() {
                return Ok(result.merge(self.cancel_contact(state)));
            }
        }
        let target = state.capture.or(hit);
        self.change_hover(&mut state, target, event, &mut result);
        let button = event.button.or(state.button).unwrap_or(MouseButton::Left);
        let name = match button {
            MouseButton::Left => "click",
            MouseButton::Right => "contextmenu",
            MouseButton::Middle => "auxclick",
        };
        let activation = hit.and_then(|h| self.activation_target(h, name));
        let now = web_time::Instant::now();
        if event.phase == Down {
            self.set_keyboard_mode(false);
            self.momentum = None;
            let (doc_x, doc_y) = self.document_coords_for_client(x, y);
            let overlay = scrollbar::hit_scrollbar(&self.scrollbars, doc_x, doc_y).is_some()
                || crate::spinner::hit_spinner(&self.spinners, doc_x, doc_y, 0.).is_some();
            result.consumed |= overlay;
            state.pressed = hit;
            state.button = Some(button);
            state.activation = activation.filter(|_| !overlay);
            state.motion = Some(ActiveTouch::new(self.classify_touch_start(x, y), x, y, now));
        }
        result.consumed |= state.captured() || state.activation.is_some() || activation.is_some();
        let mut prevented = false;
        if let Some(target) = target.filter(|h| self.is_element_valid(*h)) {
            let name = match event.phase {
                Down => "pointerdown",
                Move => "pointermove",
                Up => "pointerup",
                Cancel => unreachable!(),
            };
            let reply = self.emit_pointer(target, name, event, state.capture, &mut result);
            prevented = reply.default_prevented;
            if let Some(next) = reply.capture
                && state.pressed.is_some()
                && event.phase != Up
            {
                self.change_capture(
                    &mut state,
                    next.map(|i| self.element_handle(i)),
                    event,
                    &mut result,
                );
            }
            if !prevented && self.is_element_valid(target) {
                let mouse = match event.phase {
                    Down => "mousedown",
                    Move => "mousemove",
                    Up => "mouseup",
                    Cancel => unreachable!(),
                };
                prevented |= self
                    .emit_pointer(target, mouse, event, state.capture, &mut result)
                    .default_prevented;
            }
        }
        if prevented {
            state.activation = None;
        }
        let mut pan = false;
        if let Some(motion) = state.motion.as_mut() {
            if event.phase == Move || event.phase == Up {
                let was_panning = motion.panned();
                let (dx, dy) = motion.record_move(x, y, now);
                if motion.panned() {
                    state.activation = None;
                    if event.kind == PointerKind::Touch
                        && state.capture.is_none()
                        && !prevented
                        && let GestureMode::Pan { node_id } = motion.mode
                    {
                        pan = true;
                        if !was_panning
                            && self.keyboard_frame().visible
                            && self
                                .keyboard_policy(node_id, "data-solite-keyboard-dismiss")
                                .as_deref()
                                == Some("on-drag")
                        {
                            result = result.merge(self.set_focused_node(None, x, y).into());
                        }
                        if event.phase == Up {
                            self.momentum =
                                Momentum::from_velocity(node_id, motion.velocity(), now);
                        } else {
                            let mut scrolled = false;
                            let tick =
                                self.scroll_from(node_id, (x, y), (dx, dy), &mut scrolled, false);
                            result = result.merge(tick.into());
                            result.consumed |= scrolled;
                        }
                        if result.needs_paint {
                            self.invalidate_layout();
                        }
                    }
                }
            }
        }
        if (!prevented && !pan && hit.is_none_or(|h| self.is_element_valid(h))) || event.phase == Up
        {
            let mouse = match event.phase {
                Down => MouseEvent::Down { x, y, button },
                Up => MouseEvent::Up { x, y, button },
                Move => MouseEvent::Move { x, y },
                Cancel => unreachable!(),
            };
            if handle.is_none() {
                result = result.merge(self.mouse_default(x, y, mouse, &mut state).into());
            }
            if event.phase == Down
                && button == MouseButton::Left
                && !state.captured()
                && let Some(editor) = state.activation
                && self.start_editor_drag(editor.node, event, handle)
            {
                state.selecting = Some(editor.node);
                self.change_capture(&mut state, Some(editor), event, &mut result);
            } else if event.phase == Move
                && let Some(editor) = state.selecting
            {
                self.position_editor_selection(editor, event, 0);
            }
            result.consumed |= state.captured();
        }
        if event.phase == Up {
            if let Some(id) = state.activation.filter(|id| {
                state.button == Some(button)
                    && Some(*id) == activation
                    && self.is_element_valid(*id)
            }) {
                let reply = self.emit_pointer(hit.unwrap_or(id), name, event, None, &mut result);
                if !reply.default_prevented && self.is_element_valid(id) {
                    match button {
                        MouseButton::Left => {
                            result = result.merge(self.activate_control(id.node).into());
                        }
                        MouseButton::Right => {
                            result = result.merge(self.open_editor_menu(id, event));
                        }
                        MouseButton::Middle => {}
                    }
                }
            }
            self.change_capture(&mut state, None, event, &mut result);
            state.motion = None;
            state.activation = None;
            state.pressed = None;
            state.button = None;
            state.selecting = None;
            if event.kind == PointerKind::Touch {
                self.change_hover(&mut state, None, event, &mut result);
            }
        }
        if state.hover.is_some()
            || state.pressed.is_some()
            || state.captured()
            || state.motion.is_some()
        {
            self.pointers.contacts.insert(event.id, state);
        }
        self.prune_detached_pointers();
        if result.needs_paint {
            self.invalidate_layout();
        }
        result.needs_paint = self.needs_paint;
        Ok(result)
    }
}

impl Drop for InstanceCore {
    fn drop(&mut self) {
        if !std::thread::panicking() && !self.pointers.contacts.is_empty() {
            let _ = self.cancel_pointers();
        }
    }
}
