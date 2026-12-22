use std::sync::Arc;

use blitz_dom::{BaseDocument, LocalName, Node, NodeId, QualName, UserAgentStylesheet, ns};
use blitz_traits::shell::Viewport;
use parley::{Affinity, Cursor, Selection};
use style_dom::ElementState;

use super::StylesheetId;
use crate::events::*;
mod editor;
pub(super) use editor::EditorGesture;
mod editor_menu;
pub(super) use editor_menu::EditorMenu;
mod navigation;
mod pointer;
use crate::img::ImgEvent;
use crate::js::TickResult;
use crate::renderer::{InputCaret, InputSelection};
use crate::scrollbar::{
    self, ScrollAxis, ScrollbarDrag, ScrollbarHit, ScrollbarTheme, collect_scrollbar_regions,
};
use crate::state::StateHandle;
use crate::touch::{ActiveTouch, GestureMode, Momentum, TOUCH_HIT_SLOP};
use crate::viewport::{FullscreenViewport, ViewportEnvironment};
#[cfg(feature = "a11y")]
use accesskit::{Action, ActionData, ActionRequest, Node as A11yNode, Role, Toggled, TreeUpdate};
pub(super) use navigation::FocusState;
pub(super) use pointer::PointerRegistry;
use pointer::PointerState;

#[allow(dead_code)] // Host-facing methods are implemented by the worker-backed handle.
impl super::InstanceCore {
    /// Register a typed value. Its initial snapshot is published on the next tick.
    pub fn register_synced<T: serde::Serialize + serde::de::DeserializeOwned>(
        &mut self,
        name: impl Into<String>,
        initial: T,
        mode: crate::SyncMode,
    ) -> Result<crate::Synced<T>, crate::SyncError> {
        self.synced
            .register(name.into(), initial, mode, self.wake.clone())
    }

    pub fn tick(&mut self) -> TickResult {
        let _span = crate::profile::span("tick");
        let published = self.js.publish_synced(&self.synced.begin_tick(), "rust");
        let mut result = self.js.tick(&self.state, 256);
        result.needs_paint |= published || self.js.focus_request.get().is_some();
        result.needs_paint |= self.doc.borrow().is_animating();

        // Advance the caret blink on the focused native input, if any. The
        // toggle is driven from inside tick() rather than from a separate
        // host timer so anyone calling `tick()` regularly (every ~50–500 ms)
        // gets blinking for free; hosts that want a tighter cadence can call
        // `tick()` more often.
        let blink_flipped = self.advance_input_blink();
        if blink_flipped {
            self.blink_only |= !self.needs_paint;
            self.needs_paint = true;
        }

        // Advance any in-flight touch fling. Runs from inside tick() for the
        // same reason as blink: hosts calling tick() each frame get momentum
        // scrolling for free, and `next_wake_deadline()` keeps the loop awake
        // while a fling is coasting.
        if self.advance_touch_momentum() {
            self.refresh_scroll();
        }

        // Apply queued resources before checking whether images can fire load.
        let fetch_events = self.net_provider.drain_events();
        if !fetch_events.is_empty() {
            self.doc.borrow_mut().handle_messages();
            result.needs_paint = true;
        }
        let img_events: Vec<ImgEvent> = {
            let mut watcher = self.js.img_watcher.borrow_mut();
            watcher.ingest_fetch_events(fetch_events);
            watcher.collect_pending(&self.doc.borrow())
        };
        for ev in img_events {
            let (node_id, name) = match ev {
                ImgEvent::Load { node_id } => (node_id, "load"),
                ImgEvent::Error { node_id } => (node_id, "error"),
            };
            let r = self.js.dispatch_image_event(node_id, name);
            if r.needs_paint {
                self.invalidate_layout();
                result.needs_paint = true;
            }
            if r.jobs_pending {
                result.jobs_pending = true;
            }
        }

        if !self.synced.is_empty() {
            let writes = self.js.take_synced_writes();
            let updates = self.synced.end_tick(writes);
            if self.js.publish_synced(&updates, "js") {
                result.needs_paint = true;
                result.jobs_pending |= self.js.synced_work_pending();
            }
        }

        self.prune_detached_pointers();
        self.prune_editor_menu();
        let needs_paint = result.needs_paint || self.needs_paint;
        if result.needs_paint {
            self.invalidate_layout();
        }
        TickResult {
            needs_paint,
            jobs_pending: result.jobs_pending,
        }
    }

    /// Flip caret visibility on the currently-focused input if its blink
    /// interval has elapsed. Returns true if anything changed.
    fn advance_input_blink(&mut self) -> bool {
        let Some(focused) = self.focused_node_id else {
            return false;
        };
        self.js
            .inputs
            .borrow_mut()
            .get_mut(&focused)
            .is_some_and(|state| state.tick_blink(web_time::Instant::now()))
    }

    /// Instance-local revision of resolved document and scroll geometry.
    /// A caret blink or scrollbar recolor alone leaves this value unchanged.
    pub fn document_revision(&self) -> u64 {
        self.document_revision
    }

    pub(super) fn invalidate_layout(&mut self) {
        self.blink_only = false;
        self.needs_layout = true;
        self.needs_paint = true;
    }

    pub(super) fn resolve_layout(&mut self) {
        self.blink_only = false;
        // Resolve subscribers in the same frame as scrolling. Bound feedback
        // when a callback continually changes its own measured size.
        for pass in 0..5 {
            self.resolve_layout_pass();
            self.prune_detached_pointers();
            self.publish_interactions();
            self.js.release_detached_rows();
            if pass == 4 || !self.js.notify_layout() {
                break;
            }
        }
        self.collect_controls();
        self.needs_layout = false;
    }

    fn resolve_layout_pass(&mut self) {
        let _span = crate::profile::span("layout");
        #[cfg(test)]
        {
            self.layout_passes += 1;
        }
        self.sync_input_render_text();
        self.doc
            .borrow_mut()
            .resolve_frame(blitz_traits::time::Timestamp::from_duration(
                self.animation_origin.elapsed(),
            ));

        self.pointers.modal = crate::focus::active_modal(&self.doc.borrow());
        if self.reconcile_focus() {
            // Focus callbacks and pseudo-classes can change layout.
            self.doc
                .borrow_mut()
                .resolve_frame(blitz_traits::time::Timestamp::from_duration(
                    self.animation_origin.elapsed(),
                ));
        }
        self.sync_input_render_text();
        self.reveal_editor_cursor();
        let keyboard = self.keyboard_frame();
        if keyboard.visible
            && !self.pointers.is_user_scrolling()
            && let Some(id) = self.focused_node_id
            && self
                .js
                .inputs
                .borrow()
                .get(&id)
                .is_some_and(|s| s.is_text_like())
        {
            let gap = self
                .keyboard_policy(id, "data-solite-keyboard-offset")
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|value| value.is_finite() && *value > 0.)
                .unwrap_or(0.);
            let mut doc = self.doc.borrow_mut();
            if let Some(caret) = Self::editor_caret(&doc, id) {
                crate::navigation::reveal_keyboard_caret(
                    &mut doc,
                    id,
                    caret,
                    keyboard,
                    self.viewport.safe_area,
                    gap,
                );
            }
        }
    }

    fn collect_controls(&mut self) {
        // Solite dispatches its own DOM events. Drop Blitz's queued notifications
        // so they do not accumulate during scrolling.
        let mut doc = self.doc.borrow_mut();
        while doc.pop_pending_event().is_some() {}
        drop(doc);
        self.document_revision = self.document_revision.wrapping_add(1);
        self.scrollbars = collect_scrollbar_regions(&self.doc.borrow());
        let number_input_ids: Vec<NodeId> = {
            let inputs = self.js.inputs.borrow();
            inputs
                .iter()
                .filter(|(_, s)| s.is_number())
                .map(|(&id, _)| id)
                .collect()
        };
        self.spinners =
            crate::spinner::collect_number_spinners(&self.doc.borrow(), &number_input_ids);
    }

    /// Resolve layout and paint the document into the output texture.
    ///
    /// Returns an owned GPU [`wgpu::TextureView`] backing the paint.
    pub fn render(&mut self) -> wgpu::TextureView {
        // An explicit render without a pending update still refreshes the document
        // (synchronous hosts can drive animation and layout this way).
        if self.needs_layout || !self.needs_paint || self.doc.borrow().is_animating() {
            self.resolve_layout();
        }
        self.paint_resolved_layout()
    }

    pub(super) fn paint_resolved_layout(&mut self) -> wgpu::TextureView {
        let _span = crate::profile::span("paint");
        let input_selections = self.collect_input_selections();
        let mut input_carets = self.collect_input_carets();
        input_carets.extend(self.touch_handles(&input_selections));

        // Paint into the wgpu texture, layering scrollbars and spinners on top.
        {
            let mut doc = self.doc.borrow_mut();
            let masked_focus = self.mask_blitz_text_input_focus_for_paint(&mut doc);
            self.painter.paint(
                &mut doc,
                &self.scrollbars,
                &input_selections,
                &input_carets,
                &self.spinners,
                self.scrollbar_theme,
                self.scale_factor,
                std::mem::take(&mut self.blink_only),
                &self.texture,
                #[cfg(not(target_os = "ios"))]
                &self.texture_view,
            );
            self.restore_blitz_text_input_focus_after_paint(&mut doc, masked_focus);
        }
        self.needs_paint = false;

        self.texture_view.clone()
    }

    /// Paint and prepare a texture draw at the given physical pixel rectangle.
    pub fn render_draw(&mut self, x: u32, y: u32, width: u32, height: u32) -> crate::gpu::BlitDraw {
        crate::gpu::BlitDraw {
            view: self.render(),
            x,
            y,
            width,
            height,
        }
    }

    /// Access the instance output texture backing the last paint.
    pub fn texture(&self) -> Arc<wgpu::Texture> {
        Arc::clone(&self.texture)
    }

    /// Render and read the output texture back into tightly-packed RGBA8 bytes
    /// at the texture's physical dimensions. This pays a GPU→CPU readback, so
    /// it is meant for capture / headless use, not the per-frame hot path.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_pixels(&mut self) -> Vec<u8> {
        let _ = self.render();
        self.read_painted_pixels()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn read_painted_pixels(&self) -> Vec<u8> {
        let width = self.texture.width();
        let height = self.texture.height();
        let queue = self.painter.queue();

        let unpadded = (width * 4) as usize;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
        let padded = unpadded.div_ceil(align) * align;

        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("solite read_pixels"),
            size: (padded * height as usize) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map read_pixels buffer"));
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll read_pixels");
        let data = slice
            .get_mapped_range()
            .expect("read mapped texture buffer");
        let mut pixels = Vec::with_capacity(unpadded * height as usize);
        for row in 0..height as usize {
            let start = row * padded;
            pixels.extend_from_slice(&data[start..start + unpadded]);
        }
        pixels
    }

    /// Resize the output texture and viewport, preserving the current scale
    /// factor and mobile viewport environment.
    ///
    /// The next `render()` call will repaint at the new size.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.set_viewport_environment(self.viewport.with_logical_size(width, height));
    }

    /// Resize and update the device pixel ratio in one operation.
    ///
    /// Prefer [`set_viewport_environment`](Self::set_viewport_environment) for
    /// mobile hosts, because it also carries safe-area, keyboard, orientation,
    /// color-scheme, and text-scale state.
    pub fn resize_with_scale_factor(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.set_viewport_environment(
            self.viewport
                .with_logical_size(width, height)
                .with_scale_factor(scale_factor),
        );
    }

    /// Apply a complete viewport environment from the host.
    ///
    /// This is the mobile-facing viewport contract. It updates the logical
    /// surface size, physical texture size, Blitz viewport, root CSS variables,
    /// and root data attributes together.
    pub fn set_viewport_environment(&mut self, environment: ViewportEnvironment) {
        let mut environment = environment.normalized();
        if let Some(frame) = self.keyboard_frame {
            environment.keyboard_inset = frame.normalized(environment).bottom_inset();
        }
        if environment == self.viewport {
            return;
        }
        self.close_editor_menu();

        let physical_size = environment.physical_size();
        let texture_size = (self.texture.width(), self.texture.height());
        let physical_size_changed = physical_size != texture_size;
        let blitz_viewport_changed = physical_size_changed
            || environment.scale_factor != self.viewport.scale_factor
            || environment.color_scheme != self.viewport.color_scheme;
        self.width = environment.logical_width;
        self.height = environment.logical_height;
        self.scale_factor = environment.scale_factor;
        if environment.keyboard_inset < self.viewport.keyboard_inset {
            // Drop any extra scroll range used to avoid the virtual keyboard.
            self.doc.borrow_mut().scroll_viewport_by(0., 0.);
        }
        self.viewport = environment;

        let (phys_w, phys_h) = physical_size;

        if physical_size_changed {
            let (texture, texture_view) =
                super::constructor::create_output_texture(&self.device, phys_w, phys_h);
            self.texture = Arc::new(texture);
            self.texture_view = texture_view;
            self.painter.resize(phys_w, phys_h);
        }

        if blitz_viewport_changed {
            let viewport = Viewport {
                window_size: (phys_w, phys_h),
                hidpi_scale: environment.scale_factor as f32,
                zoom: 1.0,
                color_scheme: environment.color_scheme.to_blitz(),
            };
            self.doc.borrow_mut().set_viewport(viewport);
        }

        self.apply_viewport_environment_styles();
        self.js.publish_keyboard_frame(self.keyboard_frame());
        self.invalidate_layout();
    }

    /// Apply a fullscreen platform viewport if it changed since last sync.
    ///
    /// Native fullscreen hosts can keep one [`FullscreenViewport`] next to the
    /// platform window/surface, update it from OS callbacks, and call this from
    /// the render loop or event handler. Returns `true` when a new environment
    /// was applied and the instance needs repaint.
    pub fn sync_fullscreen_viewport(&mut self, viewport: &mut FullscreenViewport) -> bool {
        let Some(environment) = viewport.take_changed_environment() else {
            return false;
        };
        self.set_viewport_environment(environment);
        true
    }

    /// Current host viewport environment.
    pub fn viewport_environment(&self) -> ViewportEnvironment {
        self.viewport
    }

    /// Replace the keyboard sample. Older and duplicate samples are ignored.
    pub fn set_keyboard_frame(&mut self, frame: crate::KeyboardFrame) -> bool {
        if self
            .keyboard_frame
            .is_some_and(|current| frame.order() <= current.order())
        {
            return false;
        }
        let previous = self.keyboard_frame();
        self.keyboard_frame = Some(frame);
        let current = self.keyboard_frame();
        let inset_changed = self.viewport.keyboard_inset != current.bottom_inset();
        if inset_changed {
            self.set_viewport_environment(self.viewport);
        } else if previous
            != (crate::KeyboardFrame {
                sample: previous.sample,
                ..current
            })
        {
            if previous.visible != current.visible {
                self.doc.borrow_mut().mutate().set_attribute(
                    self.container_id,
                    attr_qual("data-solite-keyboard-visible"),
                    if current.visible { "true" } else { "false" },
                );
            }
            self.js.publish_keyboard_frame(current);
            self.invalidate_layout();
        }
        true
    }

    /// Reset when a native editor or surface is detached.
    pub fn clear_keyboard_frame(&mut self) {
        if self.keyboard_frame.take().is_some() {
            if self.viewport.keyboard_inset > 0. {
                self.set_viewport_environment(self.viewport.with_keyboard_inset(0.));
            } else {
                self.apply_viewport_environment_styles();
                self.js.publish_keyboard_frame(self.keyboard_frame());
            }
            self.invalidate_layout();
        }
    }

    pub fn keyboard_frame(&self) -> crate::KeyboardFrame {
        self.keyboard_frame.map_or_else(
            || {
                let height = self.viewport.keyboard_inset.min(self.height as f32);
                crate::KeyboardFrame {
                    occlusion: (height > 0.).then(|| {
                        crate::SurfaceRect::new(
                            0.,
                            self.height as f32 - height,
                            self.width as f32,
                            height,
                        )
                    }),
                    visible: height > 0.,
                    docked: height > 0.,
                    ..Default::default()
                }
            },
            |frame| frame.normalized(self.viewport),
        )
    }

    fn apply_viewport_environment_styles(&mut self) {
        let mut doc = self.doc.borrow_mut();
        let mut mutate = doc.mutate();
        for (name, value) in self.viewport.css_variables() {
            mutate.set_style_property(self.container_id, name, &value);
        }
        for (name, value) in self.viewport.data_attributes() {
            let value = if name == "data-solite-keyboard-visible" && self.keyboard_frame().visible {
                "true"
            } else {
                value
            };
            mutate.set_attribute(self.container_id, attr_qual(name), value);
        }
        if self.document_scroll {
            mutate.set_style_property(
                self.container_id,
                "height",
                &format!("{}px", self.viewport.logical_height),
            );
            mutate.set_style_property(self.container_id, "overflow-y", "auto");
        }
    }

    fn document_coords_for_client(&self, x: f32, y: f32) -> (f32, f32) {
        if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
            return (x, y);
        }

        let scroll = self.doc.borrow().viewport_scroll();
        (x + scroll.x as f32, y + scroll.y as f32)
    }

    fn keyboard_policy(&self, target: NodeId, name: &str) -> Option<String> {
        let doc = self.doc.borrow();
        let mut current = Some(target);
        let name = LocalName::from(name);
        while let Some(node) = current.and_then(|id| doc.get_node(id)) {
            if let Some(policy) = node.attr(name.clone()) {
                return Some(policy.to_owned());
            }
            current = node.parent;
        }
        None
    }

    fn hit_node_id(&self, x: f32, y: f32) -> Option<NodeId> {
        let (document_x, document_y) = self.document_coords_for_client(x, y);
        // Select popups participate in Solite's overlay hit order and can
        // extend beyond the bounds of the select itself.
        if let Some(id) = self.hit_popup_node(document_x, document_y) {
            return Some(id);
        }
        self.doc.borrow().element_from_point(x, y)
    }

    /// Look for a hit against any open `<select>` popup overlay, using each
    /// popup option's resolved absolute position. Returns the deepest matching
    /// option node id, falling back to the popup root if the point is inside
    /// the popup background but not over any option.
    fn hit_popup_node(&self, document_x: f32, document_y: f32) -> Option<NodeId> {
        let doc = self.doc.borrow();
        let selects = self.js.selects.borrow();
        for (_, state) in selects.iter() {
            let Some(popup_id) = state.popup_root_id else {
                continue;
            };
            let Some(popup_node) = doc.get_node(popup_id) else {
                continue;
            };
            let abs = popup_node.absolute_position(0.0, 0.0);
            let size = popup_node.final_layout().size;
            if document_x < abs.x
                || document_x > abs.x + size.width
                || document_y < abs.y
                || document_y > abs.y + size.height
            {
                continue;
            }
            for opt_id in state.option_node_ids.iter().flatten().copied() {
                let Some(opt_node) = doc.get_node(opt_id) else {
                    continue;
                };
                let opt_abs = opt_node.absolute_position(0.0, 0.0);
                let opt_size = opt_node.final_layout().size;
                if document_x >= opt_abs.x
                    && document_x <= opt_abs.x + opt_size.width
                    && document_y >= opt_abs.y
                    && document_y <= opt_abs.y + opt_size.height
                {
                    return Some(opt_id);
                }
            }
            return Some(popup_id);
        }
        None
    }

    /// Read the current scroll offset of a node along one axis.
    fn node_scroll(&self, node_id: NodeId, axis: ScrollAxis) -> f32 {
        self.doc
            .borrow()
            .get_node(node_id)
            .map(|node| match axis {
                ScrollAxis::Vertical => node.scroll_offset().y as f32,
                ScrollAxis::Horizontal => node.scroll_offset().x as f32,
            })
            .unwrap_or(0.0)
    }

    /// Move a node's scroll offset along one axis to an absolute target value.
    ///
    /// Note: `BaseDocument::scroll_node_by` uses an inverted sign convention
    /// (positive delta scrolls *back* toward the start), so we negate `delta`.
    fn set_node_scroll(&mut self, node_id: NodeId, axis: ScrollAxis, target: f32) {
        let current = self.node_scroll(node_id, axis);
        let delta = (target - current) as f64;
        if delta == 0.0 {
            return;
        }
        let (dx, dy) = match axis {
            ScrollAxis::Vertical => (0.0, -delta),
            ScrollAxis::Horizontal => (-delta, 0.0),
        };
        self.doc.borrow_mut().scroll_node_by(node_id, dx, dy);
    }

    fn set_active_to_node(&mut self, new_active_id: Option<NodeId>) -> bool {
        if new_active_id == self.active_node_id {
            return false;
        }
        let old_active_id = self.active_node_id;
        let mut doc = self.doc.borrow_mut();
        let old_path = existing_node_layout_ancestors(&doc, old_active_id);
        let new_path = existing_node_layout_ancestors(&doc, new_active_id);
        let same_count = old_path
            .iter()
            .zip(&new_path)
            .take_while(|(o, n)| o == n)
            .count();
        for &id in old_path.iter().skip(same_count) {
            doc.snapshot_node_and(id, ElementState::ACTIVE, |node| node.unactive());
        }
        for &id in new_path.iter().skip(same_count) {
            doc.snapshot_node_and(id, ElementState::ACTIVE, |node| node.active());
        }
        drop(doc);
        self.active_node_id = new_active_id;
        true
    }

    /// Apply hover snapshot + state updates by deferring to Blitz's canonical
    /// `BaseDocument::set_hover_to`. This also updates the document's own
    /// `hover_node_id` — selector matching for `:hover` reads it, and any
    /// rolled-our-own snapshot path that doesn't update it leaves invalidation
    /// in a state where the pseudo-class flip never reaches subsequent
    /// restyles.
    ///
    /// Solite also tracks the target of its JavaScript hover events, including
    /// its select popup overlay.
    fn set_hover_to_node(&mut self, x: f32, y: f32, new_id: Option<NodeId>) -> bool {
        let changed = self.doc.borrow_mut().set_hover_to(x, y);
        let tracker_changed = new_id != self.hovered_node_id;
        self.hovered_node_id = new_id;
        changed || tracker_changed
    }

    /// The system cursor for the currently hovered element.
    pub fn cursor_icon(&mut self) -> Result<Option<crate::CursorIcon>, InputError> {
        if self.doc.borrow().get_hover_node_id().is_none() {
            return Ok(None);
        }
        if self.needs_layout {
            self.resolve_layout();
        }
        let doc = self.doc.borrow();
        let Some(node) = doc.get_hover_node_id().and_then(|id| doc.get_node(id)) else {
            return Ok(None);
        };
        if node.primary_styles().is_some_and(|style| {
            style.get_inherited_ui().cursor.keyword == style::values::computed::ui::CursorKind::None
        }) {
            return Ok(None);
        }
        Ok(doc.get_cursor())
    }

    // ── Mouse input ──────────────────────────────────────────────────────────

    fn mouse_default(
        &mut self,
        x: f32,
        y: f32,
        event: MouseEvent,
        pointer: &mut PointerState,
    ) -> TickResult {
        // ── Scrollbar interaction takes priority over document hit-testing.
        //
        // While the user is dragging a scrollbar thumb, every Move event
        // updates that node's scroll_offset directly. Up ends the drag.
        if let Some(drag) = pointer.scrollbar_drag {
            match event {
                MouseEvent::Move { x, y } => {
                    let pointer = match drag.axis {
                        ScrollAxis::Vertical => y,
                        ScrollAxis::Horizontal => x,
                    };
                    let target = drag.pointer_to_scroll(pointer);
                    self.set_node_scroll(drag.node_id, drag.axis, target);
                    self.invalidate_layout();
                    return TickResult {
                        needs_paint: true,
                        jobs_pending: false,
                    };
                }
                MouseEvent::Up { .. } => {
                    pointer.scrollbar_drag = None;
                    return TickResult::default();
                }
                _ => {}
            }
        }

        // Range drag takes priority: every Move updates the value, Up ends the drag.
        if let Some(drag_id) = pointer.range_drag_id {
            match event {
                MouseEvent::Move { x, y } => {
                    let (doc_x, _) = self.document_coords_for_client(x, y);
                    if let Some(result) = self.update_range_from_x(drag_id, doc_x) {
                        self.invalidate_layout();
                        return result;
                    }
                    return TickResult::default();
                }
                MouseEvent::Up { .. } => {
                    pointer.range_drag_id = None;
                    return TickResult::default();
                }
                _ => {}
            }
        }

        // MouseDown on a number-input spinner button: step value and fire event.
        if let MouseEvent::Down {
            button: MouseButton::Left,
            ..
        } = event
        {
            let (doc_x, doc_y) = self.document_coords_for_client(x, y);
            if let Some(hit) = crate::spinner::hit_spinner(&self.spinners, doc_x, doc_y, 0.0) {
                let (node_id, direction) = match hit {
                    crate::spinner::SpinnerHit::Up(id) => (id, 1i8),
                    crate::spinner::SpinnerHit::Down(id) => (id, -1i8),
                };
                let tick = self
                    .step_number_input(node_id, direction)
                    .unwrap_or_default();
                self.invalidate_layout();
                return TickResult {
                    needs_paint: true,
                    jobs_pending: tick.jobs_pending,
                };
            }
        }

        // MouseDown on a scrollbar thumb or track: start a drag or page-step.
        if let MouseEvent::Down {
            button: MouseButton::Left,
            ..
        } = event
        {
            let (doc_x, doc_y) = self.document_coords_for_client(x, y);
            match scrollbar::hit_scrollbar(&self.scrollbars, doc_x, doc_y) {
                Some(ScrollbarHit::Thumb(region)) => {
                    pointer.scrollbar_drag =
                        Some(ScrollbarDrag::from_thumb_hit(region, doc_x, doc_y));
                    return TickResult::default();
                }
                Some(ScrollbarHit::Track(region)) => {
                    // Page step: jump by ~80% of the visible track length
                    // along the scrollbar's axis.
                    let (pointer, thumb_start, track_length) = match region.axis {
                        ScrollAxis::Vertical => (doc_y, region.thumb.1, region.track.3),
                        ScrollAxis::Horizontal => (doc_x, region.thumb.0, region.track.2),
                    };
                    let direction = if pointer < thumb_start { -1.0 } else { 1.0 };
                    let step = (track_length * 0.8).max(20.0);
                    let current = self.node_scroll(region.node_id, region.axis);
                    let target = (current + direction * step).clamp(0.0, region.max_scroll);
                    self.set_node_scroll(region.node_id, region.axis, target);
                    self.invalidate_layout();
                    return TickResult {
                        needs_paint: true,
                        jobs_pending: false,
                    };
                }
                None => {}
            }
        }

        match event {
            MouseEvent::Move { x, y } => {
                let old_hover_id = self.hovered_node_id;
                let new_hover_id = self.hit_node_id(x, y);

                // While a popup is open, hovering over an option updates the
                // active-index highlight on that popup.
                if let Some(hover_id) = new_hover_id {
                    if let Some((sel_id, opt_idx)) = self.popup_option_for_hit(hover_id) {
                        let changed = {
                            let mut selects = self.js.selects.borrow_mut();
                            match selects.get_mut(&sel_id) {
                                Some(state) if state.active_index() != Some(opt_idx) => {
                                    state.set_active_index(Some(opt_idx));
                                    true
                                }
                                _ => false,
                            }
                        };
                        if changed {
                            self.sync_select_popup_highlights(sel_id);
                            self.invalidate_layout();
                        }
                    }
                }
                let hover_changed = self.set_hover_to_node(x, y, new_hover_id);

                // Browser parity: if the mouse moves off the actively-pressed
                // node while held, the :active state drops. (When it moves
                // back over before release, browsers re-engage :active; we
                // don't track that yet since we no longer know which button
                // is held — Down/Up are the source of truth here.)
                if let Some(active) = self.active_node_id
                    && new_hover_id != Some(active)
                    && self.set_active_to_node(None)
                {
                    self.invalidate_layout();
                }

                let mut result = TickResult::default();

                if old_hover_id != new_hover_id {
                    if let Some(old_id) = old_hover_id {
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_with_related(
                                old_id,
                                "mouseout",
                                x,
                                y,
                                old_id,
                                new_hover_id,
                            ),
                        );
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_at_with_target(
                                old_id,
                                "mouseleave",
                                x,
                                y,
                                old_id,
                                new_hover_id,
                            ),
                        );
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_at_with_target(
                                old_id,
                                "hoverleave",
                                x,
                                y,
                                old_id,
                                new_hover_id,
                            ),
                        );
                    }

                    if let Some(new_id) = new_hover_id {
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_with_related(
                                new_id,
                                "mouseover",
                                x,
                                y,
                                new_id,
                                old_hover_id,
                            ),
                        );
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_at_with_target(
                                new_id,
                                "mouseenter",
                                x,
                                y,
                                new_id,
                                old_hover_id,
                            ),
                        );
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_at_with_target(
                                new_id,
                                "hover",
                                x,
                                y,
                                new_id,
                                old_hover_id,
                            ),
                        );
                        result = combine_tick_result(
                            result,
                            self.js.dispatch_event_at_with_target(
                                new_id,
                                "hoverenter",
                                x,
                                y,
                                new_id,
                                old_hover_id,
                            ),
                        );
                    }
                }

                if hover_changed || result.needs_paint {
                    self.invalidate_layout();
                    result.needs_paint = true;
                }
                return result;
            }
            MouseEvent::Up { .. } => {
                if self.set_active_to_node(None) {
                    self.invalidate_layout();
                }
                return TickResult::default();
            }
            MouseEvent::Down {
                button: MouseButton::Left,
                ..
            } => {}
            _ => return TickResult::default(),
        }
        let hit_id = self.hit_node_id(x, y);

        if hit_id.is_some_and(|id| self.popup_option_for_hit(id).is_some()) {
            return TickResult::default();
        }
        // Click landed somewhere outside any open select+popup: close
        // those popups (a click on the select itself is dispatched via
        // handle_select_click below).
        let owning_select = hit_id.and_then(|id| self.select_owning_hit(id));
        let open_selects: Vec<NodeId> = self
            .js
            .selects
            .borrow()
            .iter()
            .filter(|(_, s)| s.is_open())
            .map(|(id, _)| *id)
            .collect();
        for select_id in open_selects {
            if Some(select_id) != owning_select {
                self.set_select_open(select_id, false);
            }
        }

        let old_focus = self.focused_node_id;
        let hit_id = self.hit_node_id(x, y);
        if hit_id.is_some_and(|id| disabled_control_at(&self.doc.borrow(), id)) {
            return TickResult::default();
        }
        let keep_editor_focus = self.keyboard_frame().visible
            && hit_id.is_some_and(|id| {
                let doc = self.doc.borrow();
                let policy = self.keyboard_policy(id, "data-solite-keyboard-taps");
                let editor_hit = std::iter::successors(Some(id), |id| doc.get_node(*id)?.parent)
                    .any(|id| {
                        self.js
                            .inputs
                            .borrow()
                            .get(&id)
                            .is_some_and(|input| input.is_text_like())
                    });
                !editor_hit
                    && match policy.as_deref() {
                        Some("always") => true,
                        Some("handled") => self.js.find_handler_up(&doc, id, "click").is_some(),
                        _ => false,
                    }
            });
        let focus_id = hit_id.map(|hit_id| {
            let doc = self.doc.borrow();
            // A composite row's focus handler must not steal focus from
            // an embedded editor, button, select, or other native control.
            let mut current = Some(hit_id);
            while let Some(id) = current {
                let Some(node) = doc.get_node(id) else { break };
                if node.element_data().is_some_and(|e| {
                    matches!(&*e.name.local, "input" | "textarea" | "select" | "button")
                }) {
                    return id;
                }
                current = node.parent;
            }
            self.js
                .find_handler_up(&doc, hit_id, "focus")
                .or_else(|| self.js.find_handler_up(&doc, hit_id, "keydown"))
                .unwrap_or(hit_id)
        });

        // :active pseudo-class flips on while the mouse button is held
        // over `hit_id`. Repaint is needed so any matching CSS rule
        // re-evaluates.
        if self.set_active_to_node(hit_id) {
            self.invalidate_layout();
        }

        let mut result = TickResult::default();

        match focus_id {
            _ if keep_editor_focus => {}
            Some(focus_id) => {
                if old_focus != Some(focus_id) {
                    result =
                        combine_tick_result(result, self.set_focused_node(Some(focus_id), x, y));
                }
            }
            None => {
                result = combine_tick_result(result, self.set_focused_node(None, x, y));
                if result.needs_paint {
                    self.invalidate_layout();
                }
                return result;
            }
        }

        let Some(hit_id) = hit_id else {
            return result;
        };

        if self
            .js
            .inputs
            .borrow()
            .get(&hit_id)
            .is_some_and(|s| s.is_range())
        {
            let (doc_x, _) = self.document_coords_for_client(x, y);
            if let Some(r) = self.update_range_from_x(hit_id, doc_x) {
                result = combine_tick_result(result, r);
            }
            pointer.range_drag_id = Some(hit_id);
            result.needs_paint = true;
        }
        if result.needs_paint {
            self.invalidate_layout();
        }
        result
    }

    fn activate_control(&mut self, id: NodeId) -> TickResult {
        if self.focused_node_id == Some(id)
            && self
                .js
                .inputs
                .borrow()
                .get(&id)
                .is_some_and(|state| state.is_text_like() && !state.disabled() && !state.readonly())
        {
            self.text_input_activation = self.text_input_activation.wrapping_add(1);
            self.invalidate_layout();
        }

        if let Some((sel_id, opt_idx)) = self.popup_option_for_hit(id) {
            let disabled = self
                .js
                .selects
                .borrow()
                .get(&sel_id)
                .and_then(|s| s.options.get(opt_idx).map(|o| s.disabled() || o.disabled))
                .unwrap_or(true);
            if !disabled {
                if let Some(state) = self.js.selects.borrow_mut().get_mut(&sel_id) {
                    state.set_selected_index(Some(opt_idx));
                }
                self.set_select_open(sel_id, false);
                self.refresh_select_text(sel_id);
                let select_snapshot = self
                    .js
                    .selects
                    .borrow()
                    .get(&sel_id)
                    .map(|s| (s.value().unwrap_or_default(), s.selected_index()));
                if let Some((value, selected_index)) = select_snapshot {
                    return self
                        .js
                        .dispatch_select_change_event(sel_id, &value, selected_index);
                }
                return TickResult::default();
            }
            return TickResult::default();
        }

        if self
            .js
            .inputs
            .borrow()
            .get(&id)
            .is_some_and(|s| s.is_checked_like())
        {
            return self.handle_checked_input_click(id);
        }
        if self.js.selects.borrow().contains_key(&id) {
            return self.handle_select_click(id);
        }
        TickResult::default()
    }

    /// Forward a wheel event to the document.
    ///
    /// The wheel delta is applied to the nearest scrollable node under `(x, y)`.
    /// If node scrolling bubbles to an ancestor or the viewport, those scroll
    /// offsets are updated as needed and `scroll` events are dispatched for the
    /// node where the offset changed.
    pub fn dispatch_wheel(
        &mut self,
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
    ) -> Result<InputResult, InputError> {
        let mut result = self.prepare_input();
        if self.close_editor_menu() {
            result.needs_paint = true;
            result.consumed = true;
            return Ok(result);
        }
        if self.pointers.modal.is_some() && self.pointer_hit(x, y).is_none() {
            result.consumed = true;
            return Ok(result);
        }
        let mut scrolled = false;
        let Some(start_id) = self.hit_node_id(x, y) else {
            return Ok(result);
        };
        let tick = self.scroll_from(start_id, (x, y), (delta_x, delta_y), &mut scrolled, true);
        result = result.merge(tick.into());
        result.consumed = scrolled || self.pointers.modal.is_some();
        Ok(result)
    }

    fn scroll_from(
        &mut self,
        start_id: NodeId,
        (x, y): (f32, f32),
        (delta_x, delta_y): (f32, f32),
        consumed: &mut bool,
        wheel: bool,
    ) -> TickResult {
        let mut before_offsets = Vec::new();
        let before_viewport = {
            let doc = self.doc.borrow();
            let mut node_id = Some(start_id);
            while let Some(id) = node_id {
                if let Some(node) = doc.get_node(id) {
                    before_offsets.push((id, node.scroll_offset().x, node.scroll_offset().y));
                }
                if id == doc.root_node().id {
                    break;
                }
                node_id = doc.get_node(id).and_then(|node| node.parent);
            }
            doc.viewport_scroll()
        };

        {
            let mut doc = self.doc.borrow_mut();
            doc.scroll_node_by(start_id, f64::from(delta_x), f64::from(delta_y));
        }

        let after_offsets = {
            let doc = self.doc.borrow();
            let mut values = Vec::with_capacity(before_offsets.len());
            for (node_id, _, _) in before_offsets.iter().copied() {
                if let Some(node) = doc.get_node(node_id) {
                    values.push((node_id, node.scroll_offset().x, node.scroll_offset().y));
                }
            }
            values
        };
        let after_viewport = self.doc.borrow().viewport_scroll();

        let mut changed_node = None;
        let mut changed_scroll = (0.0_f64, 0.0_f64);
        for ((node_id, before_x, before_y), (_, after_x, after_y)) in
            before_offsets.iter().zip(after_offsets.iter())
        {
            if before_x != after_x || before_y != after_y {
                changed_node = Some(*node_id);
                changed_scroll = (*after_x, *after_y);
                break;
            }
        }

        let viewport_changed = before_viewport != after_viewport;
        let has_scrolled = { changed_node.is_some() || viewport_changed };
        let target_scroll = after_offsets
            .iter()
            .find(|(node_id, _, _)| *node_id == start_id)
            .map(|(_, scroll_x, scroll_y)| (*scroll_x, *scroll_y))
            .or_else(|| viewport_changed.then_some((after_viewport.x, after_viewport.y)))
            .unwrap_or((0.0, 0.0));

        let mut result = TickResult::default();

        // Resolve the handler in its own statement so the `Ref` from
        // `doc.borrow()` is dropped *before* we re-enter JS — otherwise a
        // reactive effect triggered from the wheel handler that needs
        // `doc.borrow_mut()` (e.g. `__sol_setText`) would panic.
        let wheel_handler_id = if wheel {
            self.js
                .find_handler_up(&self.doc.borrow(), start_id, "wheel")
        } else {
            None
        };
        *consumed = has_scrolled || wheel_handler_id.is_some();
        if let Some(wheel_handler_id) = wheel_handler_id {
            result = combine_tick_result(
                result,
                self.js.dispatch_wheel_event(
                    wheel_handler_id,
                    "wheel",
                    x,
                    y,
                    delta_x,
                    delta_y,
                    start_id,
                    None,
                    target_scroll.0,
                    target_scroll.1,
                ),
            );
        }

        let should_dispatch_scroll = if let Some(node_id) = changed_node {
            Some((node_id, changed_scroll))
        } else if viewport_changed {
            Some((self.container_id, (after_viewport.x, after_viewport.y)))
        } else {
            None
        };

        if should_dispatch_scroll.is_none() && !result.needs_paint && !has_scrolled {
            return TickResult::default();
        }

        if let Some((scroll_node_id, (scroll_left, scroll_top))) = should_dispatch_scroll {
            result = combine_tick_result(
                result,
                self.js
                    .dispatch_scroll_event(scroll_node_id, x, y, scroll_left, scroll_top),
            );
        }

        if result.needs_paint {
            self.invalidate_layout();
        } else if has_scrolled {
            self.refresh_scroll();
            result.needs_paint = true;
        }

        result
    }

    fn refresh_scroll(&mut self) {
        self.blink_only = false;
        // A scroll observer may adjust the mounted rows or change other styles.
        if self.needs_layout || self.keyboard_frame().visible || self.js.notify_layout() {
            self.invalidate_layout();
        } else {
            self.collect_controls();
            self.needs_paint = true;
        }
    }

    // ── Touch input ────────────────────────────────────────────────────────

    /// Classify a touch-down without mutating anything. Decides whether the
    /// press should engage a control immediately ([`GestureMode::Control`]) or
    /// be treated as the possible start of a scroll ([`GestureMode::Pan`]).
    fn classify_touch_start(&self, x: f32, y: f32) -> GestureMode {
        let (doc_x, doc_y) = self.document_coords_for_client(x, y);

        // Overlay controls drawn on top of the document.
        if scrollbar::hit_scrollbar(&self.scrollbars, doc_x, doc_y).is_some() {
            return GestureMode::Control;
        }
        if crate::spinner::hit_spinner(&self.spinners, doc_x, doc_y, TOUCH_HIT_SLOP).is_some() {
            return GestureMode::Control;
        }

        let Some(hit_id) = self.hit_node_id(x, y) else {
            return GestureMode::Pan {
                node_id: self.container_id,
            };
        };

        // Native registered controls (inputs / selects) and open-popup options
        // are always tappable.
        if self.js.inputs.borrow().contains_key(&hit_id)
            || self.js.selects.borrow().contains_key(&hit_id)
            || self.popup_option_for_hit(hit_id).is_some()
        {
            return GestureMode::Control;
        }

        // Explicit capture takes precedence over panning in the dispatcher.
        // Allow scrolling by dragging a clickable row inside a scroll region.
        if self
            .scrollbars
            .iter()
            .any(|bar| crate::focus::is_within(&self.doc.borrow(), hit_id, bar.node_id))
        {
            return GestureMode::Pan { node_id: hit_id };
        }
        // Anything with an interactive handler in its ancestor chain.
        let interactive = {
            let doc = self.doc.borrow();
            self.js.find_handler_up(&doc, hit_id, "click").is_some()
                || self.js.find_handler_up(&doc, hit_id, "keydown").is_some()
                || self.js.find_handler_up(&doc, hit_id, "focus").is_some()
        };
        if interactive {
            return GestureMode::Control;
        }

        GestureMode::Pan { node_id: hit_id }
    }

    /// Integrate a coasting fling by one frame. Returns true if anything
    /// scrolled (so `tick` can mark a repaint). Drops the momentum once it
    /// decays below the stop threshold.
    fn advance_touch_momentum(&mut self) -> bool {
        let Some(mut momentum) = self.momentum.take() else {
            return false;
        };
        let now = web_time::Instant::now();
        let (dx, dy) = momentum.step(now);
        let scrolled = (dx != 0.0 || dy != 0.0)
            && self.doc.borrow_mut().scroll_node_by_has_changed(
                momentum.node_id,
                dx as f64,
                dy as f64,
            );
        if momentum.is_alive() {
            self.momentum = Some(momentum);
        }
        scrolled
    }

    // ── Keyboard input ─────────────────────────────────────────────────────

    pub fn dispatch_key_down(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        self.key_input("keydown", event)
    }

    pub fn dispatch_key_up(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        self.key_input("keyup", event)
    }

    fn key_input(&mut self, name: &str, event: KeyboardEvent) -> Result<InputResult, InputError> {
        let mut result = self.prepare_input();
        if name == "keydown" {
            self.set_keyboard_mode(true);
            result.needs_paint |= self.needs_paint;
            if let Some(menu_input) = self.editor_menu_key(&event) {
                return Ok(result.merge(menu_input));
            }
            result.needs_paint |= self.needs_paint;
        }
        let focused = self.focused_node_id;
        let handled = focused.is_some_and(|id| {
            let doc = self.doc.borrow();
            !disabled_control_at(&doc, id)
                && !crate::focus::is_hidden_in_document(&doc, id)
                && (self.js.inputs.borrow().contains_key(&id)
                    || self.js.selects.borrow().contains_key(&id)
                    || (is_button_node(&doc, id)
                        && matches!(event.key.as_str(), " " | "Space" | "Enter"))
                    || self.js.find_handler_up(&doc, id, name).is_some())
        });
        let tab = event.key == "Tab";
        if name == "keydown"
            && !event.ctrl_key
            && !event.alt_key
            && !event.meta_key
            && let Some(id) = focused
        {
            let action = match event.key.as_str() {
                "Tab" if event.shift_key => Some(NavigationAction::Previous),
                "Tab" => Some(NavigationAction::Next),
                "ArrowUp" => Some(NavigationAction::Up),
                "ArrowDown" => Some(NavigationAction::Down),
                "ArrowLeft" => Some(NavigationAction::Left),
                "ArrowRight" => Some(NavigationAction::Right),
                _ => None,
            };
            let native = self.js.inputs.borrow().contains_key(&id)
                || self.js.selects.borrow().contains_key(&id);
            if let Some(action) = action
                && (tab || !native)
                && self.route_navigation_handler(id, action, &mut result)
            {
                return Ok(result);
            }
        }
        let tick = self.dispatch_key(name, event);
        result = result.merge(tick.into());
        result.consumed =
            self.pointers.modal.is_some() || handled || (tab && self.focused_node_id.is_some());
        Ok(result)
    }

    /// Release keyboard focus without simulating a pointer press.
    pub fn blur(&mut self) -> Result<InputResult, InputError> {
        let mut result = self.prepare_input();
        result.consumed = self.focused_node_id.is_some();
        Ok(result.merge(self.set_focused_node(None, 0., 0.).into()))
    }

    fn set_focused_node(&mut self, next_focus: Option<NodeId>, x: f32, y: f32) -> TickResult {
        let old_focus = self.focused_node_id;
        if old_focus == next_focus {
            return TickResult::default();
        }

        static NEXT_TEXT_INPUT_SESSION: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        self.text_input_session =
            NEXT_TEXT_INPUT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.close_editor_menu();
        self.invalidate_layout();
        let mut result = TickResult {
            needs_paint: true,
            ..Default::default()
        };

        if let Some(previous) = old_focus {
            if self
                .js
                .selects
                .borrow()
                .get(&previous)
                .is_some_and(|state| state.is_open())
            {
                self.set_select_open(previous, false);
            }
            result = combine_tick_result(result, self.js.dispatch_event(previous, "blur", x, y));
            if let Some(input) = self.js.inputs.borrow_mut().get_mut(&previous) {
                input.editing.preedit = None;
                input.end_typing();
            }
            if self.js.inputs.borrow().contains_key(&previous) {
                self.refresh_input_text(previous);
                self.invalidate_layout();
            }
            self.doc.borrow_mut().clear_focus();
            self.focused_node_id = None;
        }

        let Some(focus_id) = next_focus else {
            if result.needs_paint {
                self.invalidate_layout();
            }
            return result;
        };

        self.focused_node_id = Some(focus_id);
        self.editor_gesture = Default::default();
        {
            let mut doc = self.doc.borrow_mut();
            doc.set_focus_to(focus_id);
            self.focus.apply_visibility(&mut doc, focus_id);
        }
        if self.js.inputs.borrow().contains_key(&focus_id) {
            if let Some(state) = self.js.inputs.borrow_mut().get_mut(&focus_id) {
                state.place_caret_at_end();
            }
            self.refresh_input_text(focus_id);
            self.invalidate_layout();
        }
        result = combine_tick_result(result, self.js.dispatch_event(focus_id, "focus", x, y));
        if result.needs_paint {
            self.invalidate_layout();
        }

        result
    }

    fn focus_adjacent_control(&mut self, backwards: bool) -> TickResult {
        let order = self.control_order();
        let next = if self.focused_node_id.is_some_and(|id| order.contains(&id)) {
            crate::navigation::choose(
                &self.doc.borrow(),
                &order,
                self.focused_node_id,
                if backwards {
                    NavigationAction::Previous
                } else {
                    NavigationAction::Next
                },
            )
        } else if backwards {
            order.last().copied()
        } else {
            order.first().copied()
        };
        let Some(next) = next else {
            return TickResult::default();
        };
        let result = self.navigate_to(next);
        TickResult {
            needs_paint: result.needs_paint,
            jobs_pending: result.jobs_pending,
        }
    }

    fn dispatch_key(&mut self, event_name: &str, event: KeyboardEvent) -> TickResult {
        if event_name == "keydown" && event.key == "Tab" {
            let mut result = TickResult::default();
            if let Some(focused_id) = self.focused_node_id {
                if self
                    .js
                    .selects
                    .borrow()
                    .get(&focused_id)
                    .is_some_and(|state| state.is_open())
                {
                    let (edited, emits_change) = self.apply_select_key(focused_id, &event);
                    if edited {
                        self.refresh_select_text(focused_id);
                    }
                    if emits_change {
                        let select_snapshot = self
                            .js
                            .selects
                            .borrow()
                            .get(&focused_id)
                            .map(|s| (s.value().unwrap_or_default(), s.selected_index()));
                        if let Some((value, selected_index)) = select_snapshot {
                            let change_result = self.js.dispatch_select_change_event(
                                focused_id,
                                &value,
                                selected_index,
                            );
                            result = combine_tick_result(result, change_result);
                        }
                    }
                }
            }

            return combine_tick_result(result, self.focus_adjacent_control(event.shift_key));
        }

        let Some(focused_id) = self.focused_node_id else {
            return TickResult::default();
        };
        {
            let doc = self.doc.borrow();
            if disabled_control_at(&doc, focused_id)
                || crate::focus::is_hidden_in_document(&doc, focused_id)
            {
                return TickResult::default();
            }
        }

        // If the focused node is a native `<input>`, the engine owns editing:
        // apply the keystroke to the InputState, refresh the visible text
        // node, and emit `input` after the user-defined handler so it sees
        // the updated value via `event.value` / `event.target.value`.
        // Caret-only edits (arrows/home/end etc.) refresh visual text but do
        // not dispatch `input` to match browser semantics.
        let (edited, emits_input_event, focus_target) = if event_name == "keydown"
            && self.js.inputs.borrow().contains_key(&focused_id)
        {
            if self
                .js
                .inputs
                .borrow()
                .get(&focused_id)
                .is_some_and(|state| state.is_radio())
                && matches!(
                    event.key.as_str(),
                    "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End"
                )
            {
                self.apply_radio_navigation_key(focused_id, &event)
            } else {
                let (edited, emits_input_event) = if self.visual_key(focused_id, &event) {
                    (true, false)
                } else {
                    self.apply_editor_shortcut(focused_id, &event)
                        .unwrap_or_else(|| apply_input_key(&self.js.inputs, focused_id, &event))
                };
                (edited, emits_input_event, None)
            }
        } else if event_name == "keydown" && self.js.selects.borrow().contains_key(&focused_id) {
            let (edited, emits_change) = self.apply_select_key(focused_id, &event);
            (edited, emits_change, None)
        } else {
            (false, false, None)
        };

        let mut result = self.js.dispatch_key_event(focused_id, event_name, &event);
        if event_name == "keydown"
            && event.key == "Enter"
            && self.js.inputs.borrow().get(&focused_id).is_some_and(|s| {
                s.is_text_like() && !s.editing.multiline && s.editing.preedit.is_none()
            })
        {
            result =
                combine_tick_result(result, self.js.dispatch_event(focused_id, "submit", 0., 0.));
        }

        // Button keyboard activation. Browsers fire `click` on:
        //   - `keydown` for Enter (Repeat included — long-press repeats the
        //     activation), AND
        //   - `keyup` for Space (the keydown shows :active visual state, the
        //     keyup fires the actual click).
        // Only the unmodified keys count; Ctrl/Alt/Meta+Enter is reserved
        // for the user's own shortcut handlers via `onKeyDown`.
        if is_button_node(&self.doc.borrow(), focused_id) {
            let no_mods = !event.ctrl_key && !event.alt_key && !event.meta_key;
            let activate = no_mods
                && match (event_name, event.key.as_str()) {
                    ("keydown", "Enter") => true,
                    ("keyup", " " | "Space") => true,
                    _ => false,
                };
            if activate {
                let click = self.js.dispatch_event_at(focused_id, "click", 0.0, 0.0);
                result = combine_tick_result(result, click);
            }
        }
        if result.needs_paint {
            self.invalidate_layout();
        }

        if let Some(next_focus) = focus_target {
            let focus_result = self.set_focused_node(Some(next_focus), 0.0, 0.0);
            result = combine_tick_result(result, focus_result);
        }

        if edited {
            let target_id = focus_target.unwrap_or(focused_id);
            self.refresh_input_text(target_id);
            self.refresh_select_text(target_id);
            self.invalidate_layout();
        }

        if emits_input_event {
            // Refresh visible text + emit input event for inputs.
            let target_id = focus_target.unwrap_or(focused_id);
            let snapshot = self.js.inputs.borrow().get(&target_id).map(|s| {
                (
                    s.value().to_string(),
                    s.checked(),
                    s.selection_start(),
                    s.selection_end(),
                )
            });
            if let Some((value, checked, selection_start, selection_end)) = snapshot {
                let input_result = self.js.dispatch_input_event(
                    target_id,
                    &value,
                    checked,
                    selection_start,
                    selection_end,
                );
                return combine_tick_result(result, input_result);
            }

            // Refresh visible text + emit change event for selects.
            let select_snapshot = self
                .js
                .selects
                .borrow()
                .get(&focus_target.unwrap_or(focused_id))
                .map(|s| (s.value().unwrap_or_default(), s.selected_index()));
            if let Some((value, selected_index)) = select_snapshot {
                let change_result = self.js.dispatch_select_change_event(
                    focus_target.unwrap_or(focused_id),
                    &value,
                    selected_index,
                );
                return combine_tick_result(result, change_result);
            }
        }

        result
    }

    /// Refresh the visible text child of an `<input>` from its InputState.
    /// The child text node is the first child of the input (seeded in
    /// `__sol_createElement` when the tag is "input").
    pub(super) fn refresh_input_text(&mut self, input_id: NodeId) {
        if self
            .js
            .inputs
            .borrow()
            .get(&input_id)
            .is_some_and(|state| state.is_range())
        {
            return;
        }

        let focused = self.focused_node_id == Some(input_id);
        let display = self
            .js
            .inputs
            .borrow()
            .get(&input_id)
            .map(|s| s.render(focused).0);
        let Some(text) = display else { return };
        let child = self
            .doc
            .borrow()
            .get_node(input_id)
            .and_then(|n| n.children.first().copied());
        if let Some(child_id) = child {
            self.doc
                .borrow_mut()
                .mutate()
                .set_node_text(child_id, &text);
        }
    }

    /// Refresh the visible text child of a `<select>` from its SelectState.
    /// The child text node is the first child of the select (seeded in
    /// `__sol_createElement` when the tag is "select").
    /// Also update the select element's value attribute for form submission.
    pub(super) fn refresh_select_text(&mut self, select_id: NodeId) {
        let display = self
            .js
            .selects
            .borrow()
            .get(&select_id)
            .map(|s| s.current_label());
        let Some(text) = display else { return };
        let child = self
            .doc
            .borrow()
            .get_node(select_id)
            .and_then(|n| n.children.first().copied());
        if let Some(child_id) = child {
            self.doc
                .borrow_mut()
                .mutate()
                .set_node_text(child_id, &text);
        }

        // Sync the value attribute for form submission
        let value = self
            .js
            .selects
            .borrow()
            .get(&select_id)
            .and_then(|s| s.selected_value().map(str::to_owned));
        self.doc.borrow_mut().mutate().set_attribute(
            select_id,
            blitz_dom::QualName::new(None, blitz_dom::ns!(), blitz_dom::LocalName::from("value")),
            value.as_deref().unwrap_or(""),
        );
    }

    // Blitz may clamp text offsets while resolving a frame, even when the
    // committed text, dimensions and selection are unchanged.
    fn reveal_editor_cursor(&self) {
        let Some(id) = self.focused_node_id else {
            return;
        };
        let mut doc = self.doc.borrow_mut();
        let Some(node) = doc.get_node_mut(id) else {
            return;
        };
        let Some(data) = node.element_data().and_then(|e| e.text_input_data()) else {
            return;
        };
        let Some(cursor) = data.editor.cursor_geometry(1.5) else {
            return;
        };
        let multiline = data.is_multiline;
        let scale = self.scale_factor;
        let width = node.final_layout().content_box_width().max(1.);
        let height = node.final_layout().content_box_height().max(1.);
        let reveal = |offset: f64, start: f64, end: f64, extent: f32| {
            let min = end / scale - extent as f64;
            let max = start / scale;
            offset.max(min).min(max).max(0.)
        };
        node.scroll_offset_mut().x = reveal(node.scroll_offset().x, cursor.x0, cursor.x1, width);
        if multiline {
            node.scroll_offset_mut().y =
                reveal(node.scroll_offset().y, cursor.y0, cursor.y1, height);
        }
    }

    fn sync_input_render_text(&self) {
        let _span = crate::profile::span("inputs");
        let focused_id = self.focused_node_id;
        let inputs = self.js.inputs.borrow();
        let mut doc = self.doc.borrow_mut();
        for (&input_id, state) in inputs.iter() {
            let focused = focused_id == Some(input_id);
            let Some(node) = doc.get_node(input_id) else {
                continue;
            };
            let data = node.element_data().and_then(|e| e.text_input_data());
            let placeholder = if let Some(data) = data {
                let scale = self.scale_factor as f32;
                let layout = node.final_layout();
                let width = layout.content_box_width().max(1.);
                let height = layout.content_box_height().max(1.);
                let multiline = state.editing.multiline;
                let mut projection = crate::input::Projection {
                    focused,
                    width,
                    height,
                    scale,
                    multiline,
                    selection: (
                        data.editor.selection_anchor(),
                        data.editor.selection_focus(),
                    ),
                    anchor: state.anchor(),
                    caret: state.caret(),
                    password: state.is_password(),
                    placeholder: state.value().is_empty() && state.placeholder().is_some(),
                };
                if state.projection.get() == Some(projection)
                    && state.editing.preedit.is_none()
                    && !data.editor.is_composing()
                    && data.editor.try_layout().is_some()
                    && state.matches_projection(data.editor.raw_text())
                {
                    continue;
                }
                let _sync = crate::profile::span("editor_sync");
                let (mut text, mut placeholder) = state.render(focused);
                let preedit = state.editing.preedit.as_ref().filter(|_| focused);
                if preedit.is_some() && placeholder {
                    text.clear();
                    placeholder = false;
                }
                let anchor = char_index_to_byte_index(&text, state.anchor());
                let focus = state.display_caret_byte_index();
                doc.with_text_input(input_id, |mut driver| {
                    if driver.editor().is_composing() {
                        driver.clear_compose();
                    }
                    if driver.editor().raw_text() != text {
                        driver.select_all();
                        driver.insert_or_replace_selection(&text);
                    }
                    driver.refresh_layout();
                    // Preserve Parley's affinity at wrapped-line boundaries.
                    let current = driver.editor();
                    if current.selection_anchor() != anchor || current.selection_focus() != focus {
                        driver.select_byte_range(anchor, focus);
                    }
                    if let Some((marked, range)) = preedit {
                        if state.is_password() {
                            let masked = "•".repeat(marked.chars().count());
                            let mask_index =
                                |index| marked[..index].chars().count() * '•'.len_utf8();
                            driver.set_compose(
                                &masked,
                                range.map(|(a, b)| (mask_index(a), mask_index(b))),
                            );
                        } else {
                            driver.set_compose(marked, *range);
                        }
                    }
                    projection.selection = (
                        driver.editor().selection_anchor(),
                        driver.editor().selection_focus(),
                    );
                });
                state.projection.set(Some(projection));
                if !focused && let Some(node) = doc.get_node_mut(input_id) {
                    *node.scroll_offset_mut() = blitz_dom::Point { x: 0.0, y: 0.0 };
                }
                placeholder
            } else {
                let (text, placeholder) = state.render(focused);
                if let Some(element) = doc
                    .get_node_mut(input_id)
                    .and_then(|node| node.element_data_mut())
                {
                    element.attrs.set(attr_qual("value"), &text);
                }
                placeholder
            };

            if let Some(element) = doc
                .get_node_mut(input_id)
                .and_then(|node| node.element_data_mut())
            {
                if placeholder {
                    element
                        .attrs
                        .set(attr_qual("data-ox-placeholder-active"), "true");
                } else {
                    element
                        .attrs
                        .remove(&attr_qual("data-ox-placeholder-active"));
                }
            }
        }
    }

    pub(super) fn collect_input_carets(&self) -> Vec<InputCaret> {
        let Some(input_id) = self.focused_node_id else {
            return Vec::new();
        };

        let inputs = self.js.inputs.borrow();
        let Some(state) = inputs.get(&input_id) else {
            return Vec::new();
        };
        if !state.blink_visible()
            || state
                .editing
                .preedit
                .as_ref()
                .is_some_and(|(_, range)| range.is_none())
        {
            return Vec::new();
        }

        let doc = self.doc.borrow();
        let Some(input_node) = doc.get_node(input_id) else {
            return Vec::new();
        };
        let Some(input_data) = input_node
            .element_data()
            .and_then(|element| element.text_input_data())
        else {
            return Vec::new();
        };
        let Some(cursor) = input_data.editor.cursor_geometry(1.5) else {
            return Vec::new();
        };

        let input_origin = input_node.absolute_position(
            input_node.scroll_offset().x as f32,
            input_node.scroll_offset().y as f32,
        );
        let viewport = doc.viewport_scroll();
        let layout = input_node.final_layout();
        let content_x =
            input_origin.x + layout.border.left + layout.padding.left - viewport.x as f32;
        let text_x = content_x - input_node.scroll_offset().x as f32;
        let content_y = input_origin.y + layout.border.top + layout.padding.top - viewport.y as f32;
        let text_y = content_y - input_node.scroll_offset().y as f32;
        let content_w = layout.content_box_width().max(0.0);
        let content_h = layout.content_box_height().max(1.0);
        // parley returns cursor geometry in physical pixels (set_scale(scale_factor)); divide
        // back to CSS pixels so that paint_input_carets' Affine::scale(scale) converts correctly.
        let sf = self.scale_factor as f32;
        let y_offset = input_node.text_input_v_centering_offset() as f32;
        let cursor_w = (cursor.x1 - cursor.x0).max(0.0) as f32 / sf;
        let cursor_h = (cursor.y1 - cursor.y0).max(0.0) as f32 / sf;

        let (x, y, caret_w, caret_h) = if cursor_h > 0.0 {
            (
                (text_x + cursor.x0 as f32 / sf).clamp(content_x, content_x + content_w),
                (text_y + y_offset + cursor.y0 as f32 / sf).clamp(content_y, content_y + content_h),
                cursor_w.max(1.0),
                cursor_h.max(1.0),
            )
        } else {
            let caret_w = cursor_w.max(1.5);
            let caret_h = (content_h * 0.7).max(1.0);
            let x = content_x + estimated_input_char_width(input_node) * state.caret() as f32;
            (
                x.clamp(content_x, content_x + content_w),
                content_y + ((content_h - caret_h).max(0.0) * 0.5),
                caret_w,
                caret_h,
            )
        };

        vec![InputCaret {
            x,
            y,
            width: caret_w,
            height: caret_h,
            color: input_caret_color(input_node),
        }]
    }

    pub(super) fn collect_input_selections(&self) -> Vec<InputSelection> {
        let Some(input_id) = self.focused_node_id else {
            return Vec::new();
        };

        let inputs = self.js.inputs.borrow();
        let Some(state) = inputs.get(&input_id) else {
            return Vec::new();
        };
        let (selection_start_chars, selection_end_chars) =
            (state.selection_start(), state.selection_end());
        if state.editing.preedit.is_some() || selection_start_chars == selection_end_chars {
            return Vec::new();
        }
        let selection_len = (selection_end_chars - selection_start_chars) as f32;
        if !state.is_text_like() {
            return Vec::new();
        }

        let doc = self.doc.borrow();
        let Some(input_node) = doc.get_node(input_id) else {
            return Vec::new();
        };
        let Some(input_data) = input_node
            .element_data()
            .and_then(|element| element.text_input_data())
        else {
            return Vec::new();
        };

        let layout = input_node.final_layout();
        let input_origin = input_node.absolute_position(
            input_node.scroll_offset().x as f32,
            input_node.scroll_offset().y as f32,
        );
        let viewport = doc.viewport_scroll();
        let content_x =
            input_origin.x + layout.border.left + layout.padding.left - viewport.x as f32;
        let text_x = content_x - input_node.scroll_offset().x as f32;
        let content_y = input_origin.y + layout.border.top + layout.padding.top - viewport.y as f32;
        let text_y = content_y - input_node.scroll_offset().y as f32;
        let content_w = layout.content_box_width().max(0.0);
        let content_h = layout.content_box_height().max(1.0);
        // parley geometry is in physical pixels; divide to CSS pixels for the paint scale pass.
        let sf = self.scale_factor as f32;
        let y_offset = input_node.text_input_v_centering_offset() as f32;

        let display_text = state.render(true).0;
        let selection_start = char_index_to_byte_index(&display_text, selection_start_chars);
        let selection_end = char_index_to_byte_index(&display_text, selection_end_chars);
        let Some(layout_data) = input_data.editor.try_layout() else {
            return vec![];
        };
        let anchor = Cursor::from_byte_index(layout_data, selection_start, Affinity::Downstream);
        let focus = Cursor::from_byte_index(layout_data, selection_end, Affinity::Downstream);
        let selection = Selection::new(anchor, focus);

        let mut selections = Vec::new();
        selection.geometry_with(layout_data, |rect, _line_idx| {
            let x0 = (text_x + rect.x0 as f32 / sf).clamp(content_x, content_x + content_w);
            let x1 = (text_x + rect.x1 as f32 / sf).clamp(content_x, content_x + content_w);
            let y0 =
                (text_y + y_offset + rect.y0 as f32 / sf).clamp(content_y, content_y + content_h);
            let y1 =
                (text_y + y_offset + rect.y1 as f32 / sf).clamp(content_y, content_y + content_h);
            let width = (x1 - x0).max(0.0);
            let height = (y1 - y0).max(0.0);
            if width <= 0.0 || height <= 0.0 {
                return;
            }
            selections.push(InputSelection {
                x: x0,
                y: y0,
                width,
                height,
            });
        });

        if selections.is_empty() && input_node.scroll_offset().x == 0. && !state.editing.multiline {
            let width = (estimated_input_char_width(input_node) * selection_len).max(1.0);
            let height = (content_h * 0.7).max(1.0);
            let y = content_y + ((content_h - height).max(0.0) * 0.5);
            selections.push(InputSelection {
                x: (content_x
                    + estimated_input_char_width(input_node) * selection_start_chars as f32)
                    .clamp(content_x, content_x + content_w),
                y,
                width,
                height,
            });
        }

        selections
    }

    fn mask_blitz_text_input_focus_for_paint(&self, doc: &mut BaseDocument) -> Option<NodeId> {
        let input_id = self.focused_node_id?;
        if !self.js.inputs.borrow().contains_key(&input_id) {
            return None;
        }
        if doc.get_focussed_node_id() != Some(input_id) {
            return None;
        }

        doc.get_node_mut(input_id)?
            .element_state_mut()
            .remove(ElementState::FOCUS);
        Some(input_id)
    }

    fn restore_blitz_text_input_focus_after_paint(
        &self,
        doc: &mut BaseDocument,
        input_id: Option<NodeId>,
    ) {
        let Some(input_id) = input_id else {
            return;
        };
        if let Some(node) = doc.get_node_mut(input_id) {
            node.element_state_mut().insert(ElementState::FOCUS);
        }
    }

    // ── State & events ────────────────────────────────────────────────────────

    /// A clone of the state handle. Can be sent to any thread; writes are
    /// applied on the next `tick()`.
    pub fn state(&self) -> StateHandle {
        self.state.clone()
    }

    /// Dispatch a typed event to listeners registered with `createEventBridge`.
    pub fn dispatch_host_event(
        &mut self,
        event: &impl ToUiEvent,
    ) -> Result<TickResult, HostEventError> {
        Ok(self.dispatch_event_envelope(HostEventEnvelope::encode(event)?))
    }

    pub(crate) fn dispatch_event_envelope(&mut self, event: HostEventEnvelope) -> TickResult {
        let result = self.js.dispatch_runtime_event(&event.name, &event.payload);
        if result.needs_paint {
            self.invalidate_layout();
        }
        result
    }

    /// Returns and clears the latest JS boundary error captured by the host bridge.
    pub fn take_send_event_error(&self) -> Option<String> {
        self.js.take_send_event_error()
    }

    /// If a focused native `<input>` is blinking, returns the deadline at
    /// which the host should wake up to advance the blink (so it can set
    /// `ControlFlow::WaitUntil(deadline)` and call `tick()`). `None` means
    /// nothing is blinking right now and the host can idle indefinitely.
    pub fn next_blink_deadline(&self) -> Option<web_time::Instant> {
        let focused = self.focused_node_id?;
        let map = self.js.inputs.borrow();
        let state = map.get(&focused)?;
        Some(state.next_blink_at())
    }

    /// Earliest instant the host should wake to keep animations running: the
    /// caret-blink deadline, or "right now" while a touch fling is coasting (so
    /// `tick()` keeps integrating momentum every frame). `None` means the host
    /// can idle until the next input event. Prefer this over
    /// [`next_blink_deadline`](Self::next_blink_deadline) in the event loop.
    pub fn next_wake_deadline(&self) -> Option<web_time::Instant> {
        let blink = self.next_blink_deadline();
        if self.momentum.is_some() {
            let now = web_time::Instant::now();
            return Some(blink.map_or(now, |b| b.min(now)));
        }
        blink
    }

    /// Build an enriched [`accesskit::TreeUpdate`] for the current document.
    ///
    /// Starts from blitz's structural tree (parent/child links + text runs)
    /// and layers on the semantics that live in solite rather than the DOM:
    /// live control state from the input/select registries (checked, value,
    /// slider min/max/now, disabled, read-only) plus DOM-derived ARIA
    /// (`aria-label`, `role=`, `<a href>`→link, …) and the actions each node
    /// supports so an assistive technology can drive it. The reported focus is
    /// solite's `focused_node_id`, the source of truth for focus.
    #[cfg(feature = "a11y")]
    pub fn accessibility_tree(&self) -> TreeUpdate {
        use accesskit::NodeId;

        let doc = self.doc.borrow();
        let mut update = doc.build_accessibility_tree();
        let inputs = self.js.inputs.borrow();
        let selects = self.js.selects.borrow();
        let mut ids = std::collections::HashMap::new();
        let mut labels = std::collections::HashMap::<_, Vec<_>>::new();
        doc.visit(|id, node| {
            if let Some(element) = node.element_data() {
                if let Some(dom_id) = element.attr(LocalName::from("id")) {
                    ids.entry(dom_id.to_owned()).or_insert(NodeId(id.as_u64()));
                }
                if &*element.name.local == "label"
                    && let Some(target) = element.attr(LocalName::from("for"))
                {
                    labels
                        .entry(target.to_owned())
                        .or_default()
                        .push(NodeId(id.as_u64()));
                }
            }
        });

        let mut runs = Vec::new();
        update.nodes.retain(|(node_id, _)| {
            // Replace any synthetic display text (including placeholder or
            // masked password text) with the committed accessible value.
            doc.get_node(blitz_dom::NodeId::from_u64(node_id.0))
                .and_then(|n| n.parent)
                .is_none_or(|parent| !inputs.get(&parent).is_some_and(|s| s.is_text_like()))
        });
        for (node_id, node) in update.nodes.iter_mut() {
            if node_id.0 == u64::MAX {
                continue;
            }
            let id = blitz_dom::NodeId::from_u64(node_id.0);
            let Some(dom_node) = doc.get_node(id) else {
                continue;
            };
            // Standalone DOM text supplies accessible names. Editable text runs
            // are synthesized separately below for selection and navigation.
            let text = dom_node.is_text_node();
            if text {
                node.set_role(Role::Label);
                if node.value().is_none_or(|text| text.trim().is_empty()) {
                    node.set_hidden();
                }
            }
            let bounds_id = if text {
                // shortcut: use the parent box until Blitz exposes text node fragment bounds.
                dom_node.parent.filter(|parent| {
                    doc.get_node(*parent)
                        .is_some_and(|node| node.element_data().is_some())
                })
            } else {
                dom_node.element_data().map(|_| id)
            };
            let rect = bounds_id.and_then(|id| doc.get_client_bounding_rect(id));
            if let Some(rect) = rect {
                let scale = self.scale_factor;
                node.set_bounds(accesskit::Rect::new(
                    rect.x * scale,
                    rect.y * scale,
                    (rect.x + rect.width) * scale,
                    (rect.y + rect.height) * scale,
                ));
            }
            if crate::focus::is_hidden_node(dom_node) {
                node.set_hidden();
            }
            if dom_node.is_scroll_container() && dom_node.try_layout_data().is_some() {
                node.set_clips_children();
                let (horizontal, vertical) = (
                    (dom_node.scroll_width() - dom_node.client_width()).max(0.0) as f64,
                    (dom_node.scroll_height() - dom_node.client_height()).max(0.0) as f64,
                );
                if (horizontal > 0.0 || vertical > 0.0) && node.role() == Role::GenericContainer {
                    node.set_role(Role::ScrollView);
                }
                let reversed = dom_node
                    .final_layout()
                    .scrollable_overflow_rect
                    .is_reversed();
                let offsets = dom_node.scroll_offset();
                if horizontal > 0.0 {
                    let (min, max) = if reversed.x {
                        (-horizontal, 0.0)
                    } else {
                        (0.0, horizontal)
                    };
                    node.set_scroll_x(offsets.x);
                    node.set_scroll_x_min(min);
                    node.set_scroll_x_max(max);
                    if offsets.x > min {
                        node.add_action(Action::ScrollLeft);
                    }
                    if offsets.x < max {
                        node.add_action(Action::ScrollRight);
                    }
                }
                if vertical > 0.0 {
                    let (min, max) = if reversed.y {
                        (-vertical, 0.0)
                    } else {
                        (0.0, vertical)
                    };
                    node.set_scroll_y(offsets.y);
                    node.set_scroll_y_min(min);
                    node.set_scroll_y_max(max);
                    if offsets.y > min {
                        node.add_action(Action::ScrollUp);
                    }
                    if offsets.y < max {
                        node.add_action(Action::ScrollDown);
                    }
                }
            }

            if let Some(element) = dom_node.element_data() {
                enrich_a11y_node_from_attrs(node, element);
                if &*element.name.local == "label" {
                    let mut value = String::new();
                    write_a11y_label_text(dom_node, &mut value);
                    if node.label().is_none() && !value.trim().is_empty() {
                        node.set_label(value.trim());
                    }
                }
                if inputs.contains_key(&id) || selects.contains_key(&id) {
                    // Synthetic display text is the control's value, never its name.
                    node.clear_labelled_by();
                    let mut names = element
                        .attr(LocalName::from("id"))
                        .and_then(|id| labels.get(id))
                        .cloned()
                        .unwrap_or_default();
                    let mut parent = dom_node.parent;
                    while let Some(ancestor) = parent.and_then(|id| doc.get_node(id)) {
                        if ancestor.element_data().is_some_and(|e| {
                            &*e.name.local == "label" && e.attr(LocalName::from("for")).is_none()
                        }) {
                            names.push(NodeId(ancestor.id.as_u64()));
                            break;
                        }
                        parent = ancestor.parent;
                    }
                    if node.label().is_none() && !names.is_empty() {
                        node.set_labelled_by(names);
                    }
                }
                if let Some(refs) = element.attr(LocalName::from("aria-labelledby")) {
                    let names: Vec<_> = refs
                        .split_ascii_whitespace()
                        .filter_map(|name| ids.get(name).copied())
                        .filter(|name| name != node_id)
                        .collect();
                    if !names.is_empty() {
                        node.clear_label();
                        node.set_labelled_by(names);
                    }
                }
            }

            // Registry-backed state takes priority over static attributes.
            if let Some(state) = inputs.get(&id) {
                enrich_input_a11y_node(node, state);
                runs.extend(editor::accessible_run(id, node, state));
            } else if let Some(state) = selects.get(&id) {
                node.set_role(Role::ComboBox);
                node.set_value(state.current_label());
                node.set_expanded(state.is_open());
                node.add_action(Action::Focus);
                node.add_action(Action::Click);
                node.add_action(if state.is_open() {
                    Action::Collapse
                } else {
                    Action::Expand
                });
                if state.disabled() {
                    node.set_disabled();
                }
            }

            if crate::focus::is_disabled_control(dom_node) {
                node.set_disabled();
            }
            if node.is_disabled() || node.is_hidden() {
                node.clear_actions();
            } else if self.focused_node_id == Some(id) {
                node.add_action(Action::Blur);
            }
        }

        update.nodes.extend(runs);
        update.focus = self
            .focused_node_id
            .filter(|&id| !a11y_target_unavailable(&doc, id))
            .map_or(NodeId(u64::MAX), |id| NodeId(id.as_u64()));
        update
    }

    /// Apply an assistive-technology action request (from `accesskit_winit`)
    /// onto the live document. Mirrors how the same interaction would arrive
    /// from a pointer/keyboard so JS handlers and registry state stay in sync.
    #[cfg(feature = "a11y")]
    pub fn perform_accessibility_action(&mut self, req: &ActionRequest) -> TickResult {
        if req.target_node.0 == u64::MAX {
            return TickResult::default();
        }
        let node_id = NodeId::from_u64(req.target_node.0);
        if req.target_tree != accesskit::TreeId::ROOT
            || a11y_target_unavailable(&self.doc.borrow(), node_id)
        {
            return TickResult::default();
        }
        let (cx, cy) = self.node_center_client(node_id).unwrap_or((0.0, 0.0));

        match req.action {
            Action::Focus => {
                let mut result = self.set_focused_node(Some(node_id), cx, cy);
                result.needs_paint |= self.needs_paint;
                result
            }
            Action::Blur if self.focused_node_id == Some(node_id) => {
                let mut result = self.set_focused_node(None, cx, cy);
                result.needs_paint |= self.needs_paint;
                result
            }
            Action::Increment => self.step_number_input(node_id, 1).unwrap_or_default(),
            Action::Decrement => self.step_number_input(node_id, -1).unwrap_or_default(),
            Action::SetTextSelection | Action::ReplaceSelectedText => {
                self.accessible_edit(node_id, req)
            }
            Action::SetValue => match &req.data {
                Some(ActionData::Value(value)) => self.set_input_value_via_a11y(node_id, value),
                Some(ActionData::NumericValue(value)) => {
                    self.set_input_value_via_a11y(node_id, &value.to_string())
                }
                _ => TickResult::default(),
            },
            Action::Click => self.activate_node_via_a11y(node_id, cx, cy),
            Action::ScrollUp | Action::ScrollDown | Action::ScrollLeft | Action::ScrollRight => {
                let size = self
                    .doc
                    .borrow()
                    .get_node(node_id)
                    .filter(|node| node.is_scroll_container() && node.try_layout_data().is_some())
                    .map(|node| (node.client_width(), node.client_height()));
                let Some((width, height)) = size else {
                    return TickResult::default();
                };
                let (dx, dy) = match req.action {
                    Action::ScrollUp => (0.0, height),
                    Action::ScrollDown => (0.0, -height),
                    Action::ScrollLeft => (width, 0.0),
                    _ => (-width, 0.0),
                };
                self.scroll_from(node_id, (cx, cy), (dx, dy), &mut false, false)
            }
            Action::Expand | Action::Collapse => {
                let open = req.action == Action::Expand;
                let tree_item = self.doc.borrow().get_node(node_id).is_some_and(|n| {
                    n.attr(LocalName::from("role")) == Some("treeitem")
                        && n.attr(LocalName::from("aria-expanded"))
                            .is_some_and(|s| aria_truthy(s) != open)
                });
                if tree_item {
                    let mut tick = self.set_focused_node(Some(node_id), cx, cy);
                    if let Ok(result) = self.dispatch_navigation(if open {
                        NavigationAction::Right
                    } else {
                        NavigationAction::Left
                    }) {
                        tick.needs_paint |= result.needs_paint;
                        tick.jobs_pending |= result.jobs_pending;
                    }
                    return tick;
                }
                let changed = self
                    .js
                    .selects
                    .borrow()
                    .get(&node_id)
                    .is_some_and(|s| !s.disabled() && s.is_open() != open);
                if changed {
                    self.set_select_open(node_id, open);
                }
                TickResult {
                    needs_paint: changed,
                    jobs_pending: false,
                }
            }
            _ => TickResult::default(),
        }
    }

    /// Center of a node's border box in client (window) pixels, used to aim
    /// synthesized pointer events from accessibility actions.
    #[cfg(feature = "a11y")]
    fn node_center_client(&self, node_id: NodeId) -> Option<(f32, f32)> {
        let doc = self.doc.borrow();
        let node = doc.get_node(node_id)?;
        let abs = node.absolute_position(0.0, 0.0);
        let size = node.final_layout().size;
        let scroll = doc.viewport_scroll();
        Some((
            abs.x + size.width / 2.0 - scroll.x as f32,
            abs.y + size.height / 2.0 - scroll.y as f32,
        ))
    }

    /// Activate the requested node without hit testing at its position.
    #[cfg(feature = "a11y")]
    fn activate_node_via_a11y(&mut self, node_id: NodeId, cx: f32, cy: f32) -> TickResult {
        if self
            .js
            .inputs
            .borrow()
            .get(&node_id)
            .is_some_and(|s| s.is_checked_like())
        {
            return self.handle_checked_input_click(node_id);
        }
        if self.js.selects.borrow().contains_key(&node_id) {
            return self.handle_select_click(node_id);
        }
        let editable = self
            .js
            .inputs
            .borrow()
            .get(&node_id)
            .is_some_and(|state| state.is_text_like() && !state.readonly());
        let mut result = TickResult::default();
        if editable {
            self.text_input_activation = self.text_input_activation.wrapping_add(1);
            self.invalidate_layout();
            result = self.set_focused_node(Some(node_id), cx, cy);
        }
        let result = combine_tick_result(result, self.js.dispatch_event(node_id, "click", cx, cy));
        if result.needs_paint {
            self.invalidate_layout();
        }
        result
    }

    /// Set a text/number/range input's value from an accessibility SetValue
    /// action and fire the matching `input` event.
    #[cfg(feature = "a11y")]
    fn set_input_value_via_a11y(&mut self, node_id: NodeId, value: &str) -> TickResult {
        {
            let mut inputs = self.js.inputs.borrow_mut();
            let Some(state) = inputs.get_mut(&node_id) else {
                return TickResult::default();
            };
            if state.disabled() || state.readonly() || state.is_checked_like() {
                return TickResult::default();
            }
            let changed = if state.is_numeric_like() && !(state.is_number() && value.is_empty()) {
                value
                    .parse::<f64>()
                    .ok()
                    .is_some_and(|value| state.set_numeric_value(value))
            } else if state.value() != value {
                state.set_value(value);
                true
            } else {
                false
            };
            if !changed {
                return TickResult::default();
            }
        }
        self.refresh_input_text(node_id);
        let snapshot = self.js.inputs.borrow().get(&node_id).map(|s| {
            (
                s.value().to_string(),
                s.checked(),
                s.selection_start(),
                s.selection_end(),
            )
        });
        let Some((value, checked, sel_start, sel_end)) = snapshot else {
            return TickResult::default();
        };
        self.invalidate_layout();
        let mut result = self
            .js
            .dispatch_input_event(node_id, &value, checked, sel_start, sel_end);
        result.needs_paint = true;
        result
    }

    /// A `Notify` handle that fires whenever an async source (e.g. a tokio task
    /// calling `StateHandle::set`) mutates state. The host can await this to
    /// know when to schedule a tick.
    pub fn wake_handle(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.wake)
    }

    // ── Stylesheets ──────────────────────────────────────────────────────────

    /// Register a stylesheet with the document.
    ///
    /// The returned [`StylesheetId`] can be passed to
    /// [`replace_stylesheet`](Self::replace_stylesheet) or
    /// [`remove_stylesheet`](Self::remove_stylesheet) to update or drop it.
    /// Marks the document as needing repaint.
    pub fn add_stylesheet(&mut self, css: &str) -> StylesheetId {
        let id = StylesheetId(self.next_stylesheet_id);
        self.next_stylesheet_id += 1;
        let sheet = UserAgentStylesheet::parse(css);
        self.doc
            .borrow_mut()
            .add_user_agent_stylesheet(sheet.clone());
        self.stylesheets.insert(id, sheet);
        self.invalidate_layout();
        id
    }

    /// Replace the contents of a previously-registered stylesheet.
    ///
    /// Returns `true` if the stylesheet was found and replaced, `false`
    /// otherwise. Marks the document as needing repaint on success.
    pub fn replace_stylesheet(&mut self, id: StylesheetId, css: &str) -> bool {
        let Some(old) = self.stylesheets.get_mut(&id) else {
            return false;
        };
        let mut doc = self.doc.borrow_mut();
        doc.remove_user_agent_stylesheet(old);
        *old = UserAgentStylesheet::parse(css);
        doc.add_user_agent_stylesheet(old.clone());
        drop(doc);
        self.invalidate_layout();
        true
    }

    /// Remove a previously-registered stylesheet.
    ///
    /// Returns `true` if the stylesheet was found and removed, `false`
    /// otherwise. Marks the document as needing repaint on success.
    pub fn remove_stylesheet(&mut self, id: StylesheetId) -> bool {
        let Some(old) = self.stylesheets.remove(&id) else {
            return false;
        };
        self.doc.borrow_mut().remove_user_agent_stylesheet(&old);
        self.invalidate_layout();
        true
    }

    /// Replace an existing stylesheet, or insert it when the id is not known.
    ///
    /// Returns the stylesheet id to use for subsequent updates.
    pub fn upsert_stylesheet(
        &mut self,
        stylesheet_id: Option<StylesheetId>,
        css: &str,
    ) -> StylesheetId {
        let id = match stylesheet_id {
            Some(id) => {
                if self.replace_stylesheet(id, css) {
                    id
                } else {
                    let _ = self.remove_stylesheet(id);
                    self.add_stylesheet(css)
                }
            }
            None => self.add_stylesheet(css),
        };

        id
    }

    /// Reload imported CSS module files that were registered by `import
    /// "./style.css"` without remounting the component tree.
    ///
    /// Returns `true` when at least one imported stylesheet was matched and
    /// replaced. Paths that are not currently imported are ignored.
    pub fn reload_imported_stylesheets(
        &mut self,
        paths: impl IntoIterator<Item = impl AsRef<std::path::Path>>,
    ) -> bool {
        let mut changed = false;
        for path in paths {
            match self.js.reload_imported_stylesheet(path.as_ref()) {
                Ok(true) => changed = true,
                Ok(false) => {}
                Err(err) => eprintln!(
                    "failed to reload imported stylesheet {}: {err}",
                    path.as_ref().display()
                ),
            }
        }
        if changed {
            self.invalidate_layout();
        }
        changed
    }

    // ── Native inputs ────────────────────────────────────────────────────────

    /// Returns the current value of the `<input>` registered at `node_id`,
    /// or `None` if no input is registered there. Useful for tests and for
    /// hosts that want to read the field directly without round-tripping
    /// through a JS handler.
    pub fn input_value(&self, node_id: NodeId) -> Option<String> {
        self.js.inputs.borrow().get(&node_id).map(|state| {
            if state.is_checked_like() {
                state.render(false).0
            } else {
                state.value().to_string()
            }
        })
    }

    /// Set the value of the `<input>` registered at `node_id`. Mirrors what
    /// `__sol_setAttr(node, "value", v)` does from JS — the caret moves to the
    /// end of the new text and the visible text is refreshed on next render.
    /// Returns false if no input is registered at `node_id`.
    pub fn set_input_value(&mut self, node_id: NodeId, value: impl Into<String>) -> bool {
        let mut map = self.js.inputs.borrow_mut();
        let Some(state) = map.get_mut(&node_id) else {
            return false;
        };
        state.set_value(value);
        drop(map);
        self.refresh_input_text(node_id);
        self.invalidate_layout();
        true
    }

    // ── Scrollbars ───────────────────────────────────────────────────────────

    /// Override scrollbar colours for every scroll container in this instance.
    ///
    /// Pass `Some(theme)` to use the host-supplied colours, or `None` to fall
    /// back to the default heuristic (the container's computed `color` tinted
    /// at a low alpha for the track and higher alpha for the thumb).
    ///
    /// Full CSS scrollbar theming (`scrollbar-color`, `::-webkit-scrollbar`)
    /// awaits a stylo build that exposes the property in servo mode.
    pub fn set_scrollbar_theme(&mut self, theme: Option<ScrollbarTheme>) {
        self.blink_only = false;
        self.scrollbar_theme = theme.map(|t| t.to_colors());
        self.needs_paint = true;
    }

    // ── Geometry ─────────────────────────────────────────────────────────────

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn container_id(&self) -> NodeId {
        self.container_id
    }

    /// Iterate registered `<select>` node ids. Useful for tests and host code
    /// that wants to drive popups programmatically.
    pub fn select_node_ids(&self) -> Vec<NodeId> {
        self.js.selects.borrow().keys().copied().collect()
    }

    /// Programmatically open or close a `<select>` dropdown. Used by tests
    /// and by host code that drives selects without a real pointer.
    pub fn set_select_dropdown_open(&mut self, select_id: NodeId, open: bool) {
        self.set_select_open(select_id, open);
    }
}

/// True when `node_id` is a `<button>` element. Used by keyboard
/// activation to decide whether `Enter`/`Space` should fire `click`.
fn is_button_node(doc: &BaseDocument, node_id: NodeId) -> bool {
    doc.get_node(node_id)
        .and_then(|n| n.element_data())
        .is_some_and(|e| &*e.name.local == "button")
}

fn disabled_control_at(doc: &BaseDocument, mut node_id: NodeId) -> bool {
    while let Some(node) = doc.get_node(node_id) {
        if crate::focus::is_disabled_control(node) {
            return true;
        }
        let Some(parent) = node.parent else {
            break;
        };
        node_id = parent;
    }
    false
}

fn existing_node_layout_ancestors(doc: &BaseDocument, node_id: Option<NodeId>) -> Vec<NodeId> {
    let mut path = Vec::new();
    let mut current = node_id;
    while let Some(node) = current.and_then(|id| doc.get_node(id)) {
        path.push(node.id);
        current = node.layout_parent.get();
    }
    path.reverse();
    path
}

fn attr_qual(name: &str) -> QualName {
    QualName::new(None, ns!(), LocalName::from(name))
}

pub(super) fn estimated_input_char_width(node: &Node) -> f32 {
    node.primary_styles()
        .map(|styles| styles.get_font().font_size.clone().used_size().px() * 0.6)
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(8.0)
}

pub(super) fn char_index_to_byte_index(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

fn input_caret_color(node: &Node) -> peniko::Color {
    let Some(styles) = node.primary_styles() else {
        return peniko::Color::BLACK;
    };
    let srgb = styles
        .get_inherited_text()
        .color
        .to_color_space(style::color::ColorSpace::Srgb);
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    peniko::Color::from_rgba8(
        to_u8(srgb.components.0),
        to_u8(srgb.components.1),
        to_u8(srgb.components.2),
        255,
    )
}

/// Apply a single keystroke to the `InputState` registered for `input_id`.
/// Returns `(changed, emits_input_event)` where:
/// - `changed`: caret or value changed and rendered text should update.
/// - `emits_input_event`: value changed and an `"input"` event should dispatch.
fn apply_input_key(
    inputs: &crate::input::InputRegistry,
    input_id: NodeId,
    event: &KeyboardEvent,
) -> (bool, bool) {
    let mut map = inputs.borrow_mut();
    let Some(state) = map.get_mut(&input_id) else {
        return (false, false);
    };
    if state.disabled() {
        return (false, false);
    }

    let has_modifier = event.ctrl_key || event.meta_key || event.alt_key;
    let with_shift = event.shift_key;

    if state.is_checked_like() {
        return match event.key.as_str() {
            // Browser checkboxes/radios toggle on Space/Enter.
            " " | "Space" | "Enter" => {
                if has_modifier || state.readonly() {
                    return (false, false);
                }

                if state.is_radio() {
                    if state.checked() {
                        return (false, false);
                    }

                    let group_name = state.name().map(str::to_owned);
                    state.set_checked(true);

                    if let Some(group_name) = group_name {
                        for (other_id, other_state) in map.iter_mut() {
                            if *other_id == input_id {
                                continue;
                            }
                            if other_state.kind() != crate::input::InputType::Radio {
                                continue;
                            }
                            if other_state.name() == Some(group_name.as_str()) {
                                other_state.set_checked(false);
                            }
                        }
                    }

                    (true, true)
                } else {
                    let edited = state.toggle_checked();
                    (edited, edited)
                }
            }
            _ => (false, false),
        };
    }

    if state.is_number() {
        match event.key.as_str() {
            "ArrowUp" => {
                let edited = state.step_number(1);
                return (edited, edited);
            }
            "ArrowDown" => {
                let edited = state.step_number(-1);
                return (edited, edited);
            }
            _ => {}
        }
    }

    if state.is_range() {
        return match event.key.as_str() {
            "ArrowLeft" | "ArrowDown" => {
                let edited = state.step_number(-1);
                (edited, edited)
            }
            "ArrowRight" | "ArrowUp" => {
                let edited = state.step_number(1);
                (edited, edited)
            }
            "PageDown" => {
                let edited = state.step_number(-10);
                (edited, edited)
            }
            "PageUp" => {
                let edited = state.step_number(10);
                (edited, edited)
            }
            "Home" => {
                let edited = state.move_range_to_extreme(false);
                (edited, edited)
            }
            "End" => {
                let edited = state.move_range_to_extreme(true);
                (edited, edited)
            }
            _ => (false, false),
        };
    }

    let key = event.key.as_str();
    if state.editing.preedit.is_some() {
        if key == "Escape" {
            state.editing.preedit = None;
            return (true, false);
        }
        return (false, false);
    }
    let shortcut = (event.ctrl_key || event.meta_key) && !event.alt_key;
    let typed = !has_modifier
        && (key == "Space" || (key.chars().count() == 1 && !key.chars().any(char::is_control)));
    if !typed {
        state.end_typing();
    }
    let edited = match key {
        "z" | "Z" if shortcut => state.undo(with_shift),
        "y" | "Y" if shortcut => state.undo(true),
        "ArrowLeft" if shortcut => return (state.move_word_left_extending(with_shift), false),
        "ArrowRight" if shortcut => return (state.move_word_right_extending(with_shift), false),
        "Backspace" if shortcut => state.edit(false, |s| s.delete_word_left()),
        "Delete" if shortcut => state.edit(false, |s| s.delete_word_right()),
        "Backspace" => state.edit(false, |s| s.backspace()),
        "Delete" => state.edit(false, |s| s.delete_forward()),
        "ArrowLeft" => return (state.move_left_extending(with_shift), false),
        "ArrowRight" => return (state.move_right_extending(with_shift), false),
        "Home" => return (state.move_home_extending(with_shift), false),
        "End" => return (state.move_end_extending(with_shift), false),
        "Enter" if state.editing.multiline => state.replace_text("\n", false),
        "Space" if typed => state.replace_text(" ", true),
        _ if typed => state.replace_text(key, true),
        _ => false,
    };
    (edited, edited)
}

/// Layer live `<input>` state onto its accessibility node: role, toggled /
/// numeric value, disabled/read-only flags, and the actions it supports.
#[cfg(feature = "a11y")]
fn enrich_input_a11y_node(node: &mut A11yNode, state: &crate::input::InputState) {
    node.add_action(Action::Focus);
    if state.disabled() {
        node.set_disabled();
    }
    if state.readonly() {
        node.set_read_only();
    }

    if state.is_checked_like() {
        node.set_role(if state.is_radio() {
            Role::RadioButton
        } else {
            Role::CheckBox
        });
        node.set_toggled(if state.checked() {
            Toggled::True
        } else {
            Toggled::False
        });
        node.add_action(Action::Click);
    } else if state.is_range() || state.is_number() {
        node.set_role(if state.is_range() {
            Role::Slider
        } else {
            Role::NumberInput
        });
        if let Some(value) = state.numeric_value() {
            node.set_numeric_value(value);
        }
        if let Some(min) = state.min() {
            node.set_min_numeric_value(min);
        }
        if let Some(max) = state.max() {
            node.set_max_numeric_value(max);
        }
        node.set_numeric_value_step(state.step());
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        node.add_action(Action::SetValue);
    } else {
        if state.is_password() {
            node.set_role(Role::PasswordInput);
            node.clear_value();
        } else {
            node.set_role(if state.editing.multiline {
                Role::MultilineTextInput
            } else {
                Role::TextInput
            });
            node.set_value(state.value());
        }
        if let Some(placeholder) = state.placeholder() {
            node.set_placeholder(placeholder);
        }
        node.add_action(Action::SetValue);
    }
    if state.readonly() {
        for action in [
            Action::SetValue,
            Action::Increment,
            Action::Decrement,
            Action::Click,
        ] {
            node.remove_action(action);
        }
    } else if state.is_text_like() {
        node.add_action(Action::Click);
    }
}

#[cfg(feature = "a11y")]
fn a11y_target_unavailable(doc: &BaseDocument, id: NodeId) -> bool {
    if crate::focus::is_hidden_in_document(doc, id) || disabled_control_at(doc, id) {
        return true;
    }
    let mut current = doc.get_node(id);
    while let Some(node) = current {
        if node.element_data().is_some_and(|element| {
            element
                .attr(LocalName::from("aria-hidden"))
                .is_some_and(aria_truthy)
                || element
                    .attr(LocalName::from("aria-disabled"))
                    .is_some_and(aria_truthy)
        }) {
            return true;
        }
        current = node.parent.and_then(|parent| doc.get_node(parent));
    }
    false
}

#[cfg(feature = "a11y")]
fn write_a11y_label_text(node: &blitz_dom::Node, value: &mut String) {
    if crate::focus::is_hidden_node(node)
        || node.element_data().is_some_and(|element| {
            matches!(&*element.name.local, "input" | "textarea" | "select")
                || element.attr(LocalName::from("aria-hidden")) == Some("true")
        })
    {
        return;
    }
    if node.is_text_node() {
        value.push_str(&node.text_content());
    } else {
        for &child in &node.children {
            write_a11y_label_text(node.with(child), value);
        }
    }
}

/// Apply DOM-derived ARIA semantics (attributes + intrinsic element role) onto
/// an accessibility node.
#[cfg(feature = "a11y")]
fn enrich_a11y_node_from_attrs(node: &mut A11yNode, element: &blitz_dom::ElementData) {
    let mut has_href = false;
    for attr in element.attrs.iter() {
        let value: &str = attr.value.as_ref();
        match &*attr.name.local {
            "aria-label" if !value.is_empty() => node.set_label(value),
            "aria-hidden" if aria_truthy(value) => node.set_hidden(),
            "aria-disabled" if aria_truthy(value) => node.set_disabled(),
            "aria-selected" => node.set_selected(aria_truthy(value)),
            "aria-expanded" => node.set_expanded(aria_truthy(value)),
            "aria-busy" if aria_truthy(value) => node.set_busy(),
            "aria-multiselectable" if aria_truthy(value) => node.set_multiselectable(),
            "aria-sort" if value == "ascending" => {
                node.set_sort_direction(accesskit::SortDirection::Ascending)
            }
            "aria-sort" if value == "descending" => {
                node.set_sort_direction(accesskit::SortDirection::Descending)
            }
            "aria-level" | "aria-rowcount" | "aria-colcount" | "aria-rowindex"
            | "aria-colindex" | "aria-posinset" | "aria-setsize" => {
                if let Ok(n) = value.parse::<usize>() {
                    match &*attr.name.local {
                        "aria-level" => node.set_level(n),
                        "aria-rowcount" => node.set_row_count(n),
                        "aria-colcount" => node.set_column_count(n),
                        "aria-rowindex" => node.set_row_index(n.saturating_sub(1)),
                        "aria-colindex" => node.set_column_index(n.saturating_sub(1)),
                        "aria-posinset" => node.set_position_in_set(n),
                        "aria-setsize" => node.set_size_of_set(n),
                        _ => {}
                    }
                }
            }
            "aria-checked" => match value {
                "true" => node.set_toggled(Toggled::True),
                "mixed" => node.set_toggled(Toggled::Mixed),
                "false" => node.set_toggled(Toggled::False),
                _ => {}
            },
            "role" => {
                if let Some(role) = aria_role(value) {
                    node.set_role(role);
                }
            }
            "placeholder" if !value.is_empty() => node.set_placeholder(value),
            "href" => has_href = true,
            _ => {}
        }
    }

    match &*element.name.local {
        "a" if has_href && element.attr(LocalName::from("role")).is_none() => {
            node.set_role(Role::Link);
        }
        // A label can wrap an input. Treat it as a container so the native
        // adapter exposes the input while still resolving the label by ID.
        "label" => node.set_role(Role::GenericContainer),
        _ => {}
    }
    if node.role() == Role::TreeItem
        && let Some(expanded) = node.is_expanded()
    {
        node.add_action(if expanded {
            Action::Collapse
        } else {
            Action::Expand
        });
    }
    if matches!(
        node.role(),
        Role::TreeItem | Role::Grid | Role::Tree | Role::Splitter
    ) || (node.role() == Role::Row && node.is_selected().is_some())
    {
        node.add_action(Action::Focus);
    }
    if matches!(node.role(), Role::Button | Role::Link | Role::ColumnHeader) {
        node.add_action(Action::Click);
        node.add_action(Action::Focus);
    }
}

/// WAI-ARIA boolean attribute truthiness (`"true"` ⇒ true; absent/`"false"` ⇒
/// false).
#[cfg(feature = "a11y")]
fn aria_truthy(value: &str) -> bool {
    value.eq_ignore_ascii_case("true")
}

/// Map a subset of explicit ARIA `role=` strings to accesskit roles.
#[cfg(feature = "a11y")]
fn aria_role(value: &str) -> Option<Role> {
    Some(match value {
        "button" => Role::Button,
        "link" => Role::Link,
        "checkbox" => Role::CheckBox,
        "radio" => Role::RadioButton,
        "slider" => Role::Slider,
        "heading" => Role::Heading,
        "tree" => Role::Tree,
        "treeitem" => Role::TreeItem,
        "group" => Role::Group,
        "grid" => Role::Grid,
        "gridcell" => Role::GridCell,
        "row" => Role::Row,
        "rowgroup" => Role::RowGroup,
        "columnheader" => Role::ColumnHeader,
        "separator" => Role::Splitter,
        "listbox" => Role::ListBox,
        "option" => Role::ListBoxOption,
        "combobox" => Role::ComboBox,
        "textbox" => Role::TextInput,
        _ => return None,
    })
}

fn combine_tick_result(a: TickResult, b: TickResult) -> TickResult {
    TickResult {
        needs_paint: a.needs_paint || b.needs_paint,
        jobs_pending: a.jobs_pending || b.jobs_pending,
    }
}
