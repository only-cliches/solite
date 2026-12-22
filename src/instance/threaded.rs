//! Public, thread-safe handle to a worker-owned Solite instance.

use blitz_dom::NodeId;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread;

use crate::events::{
    ElementHandle, Event, HostEventEnvelope, HostEventError, InputError, InputResult,
    KeyboardEvent, MouseEvent, PointerEvent, PointerId, ToUiEvent, TouchEvent,
};
use crate::js::TickResult;
use crate::state::StateHandle;
use crate::viewport::{FullscreenViewport, ViewportEnvironment};

use super::{
    InstanceConfig, InstanceCore, InstanceError, RegisterFontError, RegisterImageError,
    StylesheetId,
};

struct CoreTask {
    // A task that ticks returns whether QuickJS needs another batch.
    run: Box<dyn FnOnce(&mut InstanceCore) -> Option<bool> + Send>,
    barrier: bool,
}

/// A Solite instance whose QuickJS runtime, DOM, layout, and offscreen painter
/// are owned by a dedicated worker thread.
///
/// Input dispatch waits for handlers and default actions on the worker.
/// Ticks, runtime events and painting stay asynchronous. `render` returns
/// the most recently completed UI texture; a newer view appears after the
/// worker finishes its next update. Hosts with event-driven render loops can
/// await [`wake_handle`](Self::wake_handle) to learn when a new view is ready.
pub struct Instance {
    worker_id: thread::ThreadId,
    worker: Option<thread::JoinHandle<()>>,
    tasks: Arc<Mutex<Option<Sender<CoreTask>>>>,
    output: Arc<RwLock<Option<RenderOutput>>>,
    state: StateHandle,
    wake: Arc<tokio::sync::Notify>,
    tick_queued: Arc<AtomicBool>,
    viewport: ViewportEnvironment,
    keyboard_frame: Option<crate::KeyboardFrame>,
    container_id: NodeId,
    worker_gate: Arc<WorkerGate>,
    redraw_callback: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
}

struct WorkerGate {
    paused: Mutex<bool>,
    resumed: Condvar,
    stopping: AtomicBool,
}

struct RenderOutput {
    document_revision: u64,
    texture: Arc<wgpu::Texture>,
    view: Arc<wgpu::TextureView>,
}

struct Ready {
    state: StateHandle,
    wake: Arc<tokio::sync::Notify>,
    viewport: ViewportEnvironment,
    container_id: NodeId,
    events: tokio::sync::mpsc::UnboundedReceiver<Event>,
}

impl Instance {
    fn spawn<F>(
        factory: F,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<Event>), InstanceError>
    where
        F: FnOnce() -> Result<
                (InstanceCore, tokio::sync::mpsc::UnboundedReceiver<Event>),
                InstanceError,
            > + Send
            + 'static,
    {
        let (task_tx, task_rx) = mpsc::channel::<CoreTask>();
        let tasks = Arc::new(Mutex::new(Some(task_tx)));
        let worker_tasks = Arc::downgrade(&tasks);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let output = Arc::new(RwLock::new(None));
        let worker_output = Arc::clone(&output);
        let tick_queued = Arc::new(AtomicBool::new(false));
        let worker_gate = Arc::new(WorkerGate {
            paused: Mutex::new(false),
            resumed: Condvar::new(),
            stopping: AtomicBool::new(false),
        });
        let worker_gate_for_thread = Arc::clone(&worker_gate);
        let redraw_callback = Arc::new(Mutex::new(None::<Arc<dyn Fn() + Send + Sync>>));
        let worker_redraw_callback = Arc::clone(&redraw_callback);

        let worker = thread::Builder::new()
            .name("solite-quickjs-instance".into())
            .spawn(move || {
                let (mut core, events) = match factory() {
                    Ok(created) => created,
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                        return;
                    }
                };
                let completion_tasks = worker_tasks.clone();
                core.net_provider.set_completion_callback(Arc::new(move || {
                    let Some(tasks) = completion_tasks.upgrade() else {
                        return;
                    };
                    if let Some(sender) = tasks.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
                        let _ = sender.send(CoreTask {
                            run: Box::new(|core| Some(core.tick().jobs_pending)),
                            barrier: true,
                        });
                    }
                }));
                let view = Arc::new(core.render());
                let ready = Ready {
                    state: core.state(),
                    wake: core.wake_handle(),
                    viewport: core.viewport_environment(),
                    container_id: core.container_id(),
                    events,
                };
                *worker_output.write().unwrap_or_else(|p| p.into_inner()) = Some(RenderOutput {
                    document_revision: core.document_revision(),
                    texture: Arc::clone(&core.texture),
                    view,
                });
                if ready_tx.send(Ok(ready)).is_err() {
                    return;
                }

                let mut jobs_pending = false;
                let mut deferred_task = None;
                loop {
                    let mut paused = worker_gate_for_thread
                        .paused
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    while *paused && !worker_gate_for_thread.stopping.load(Ordering::Acquire) {
                        paused = worker_gate_for_thread
                            .resumed
                            .wait(paused)
                            .unwrap_or_else(|p| p.into_inner());
                    }
                    drop(paused);
                    if worker_gate_for_thread.stopping.load(Ordering::Acquire) {
                        break;
                    }

                    // CSS transitions need frames even after the host stops
                    // sending state changes or ticks.
                    let animating = core.doc.borrow().is_animating();
                    let first_task = if let Some(task) = deferred_task.take() {
                        Some(task)
                    } else if jobs_pending {
                        match task_rx.try_recv() {
                            Ok(task) => Some(task),
                            Err(mpsc::TryRecvError::Disconnected) => break,
                            Err(mpsc::TryRecvError::Empty) => None,
                        }
                    } else if animating {
                        match task_rx.recv_timeout(std::time::Duration::from_millis(16)) {
                            Ok(task) => Some(task),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match task_rx.recv() {
                            Ok(task) => Some(task),
                            Err(_) => break,
                        }
                    };
                    if worker_gate_for_thread.stopping.load(Ordering::Acquire) {
                        break;
                    }
                    let mut processed = false;
                    let mut ticked = None;
                    if let Some(task) = first_task {
                        if task.barrier && core.needs_paint {
                            deferred_task = Some(task);
                        } else {
                            let barrier = task.barrier;
                            ticked = (task.run)(&mut core);
                            processed = true;
                            // Apply a burst of ordered inputs before laying out and painting.
                            for _ in 1..(if barrier { 1 } else { 32 }) {
                                if worker_gate_for_thread.stopping.load(Ordering::Acquire) {
                                    break;
                                }
                                let Ok(task) = task_rx.try_recv() else { break };
                                if task.barrier && core.needs_paint {
                                    deferred_task = Some(task);
                                    break;
                                }
                                let barrier = task.barrier;
                                ticked = (task.run)(&mut core);
                                if barrier {
                                    break;
                                }
                            }
                        }
                    }
                    // Continue the job queue after events have scheduled work. Ticking
                    // once per loop also keeps animations moving under a busy input queue.
                    let paused = *worker_gate_for_thread
                        .paused
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    if worker_gate_for_thread.stopping.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some(pending) = ticked {
                        jobs_pending = pending;
                    } else if !paused && (processed || animating || jobs_pending) {
                        jobs_pending = core.tick().jobs_pending;
                    }
                    if !paused && core.needs_paint {
                        let view = Arc::new(core.render());
                        *worker_output.write().unwrap_or_else(|p| p.into_inner()) =
                            Some(RenderOutput {
                                document_revision: core.document_revision(),
                                texture: Arc::clone(&core.texture),
                                view,
                            });
                        core.wake.notify_one();
                        let callback = worker_redraw_callback
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone();
                        if let Some(callback) = callback {
                            callback();
                        }
                    }
                }
                // `core` and QuickJS are dropped on the thread that created
                // them, satisfying QuickJS's thread affinity.
            })
            .expect("spawn Solite QuickJS worker");

        let ready = ready_rx
            .recv()
            .expect("Solite QuickJS worker exited before initialization")?;
        Ok((
            Self {
                worker_id: worker.thread().id(),
                worker: Some(worker),
                tasks,
                output,
                state: ready.state,
                wake: ready.wake,
                tick_queued,
                viewport: ready.viewport,
                keyboard_frame: None,
                container_id: ready.container_id,
                worker_gate,
                redraw_callback,
            },
            ready.events,
        ))
    }

    fn enqueue(&self, task: impl FnOnce(&mut InstanceCore) + Send + 'static) {
        if let Some(tasks) = self
            .tasks
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = tasks.send(CoreTask {
                run: Box::new(move |core| {
                    task(core);
                    None
                }),
                barrier: false,
            });
        }
    }

    fn enqueue_barrier(&self, task: impl FnOnce(&mut InstanceCore) + Send + 'static) {
        if let Some(tasks) = self
            .tasks
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = tasks.send(CoreTask {
                run: Box::new(move |core| {
                    task(core);
                    None
                }),
                barrier: true,
            });
        }
    }

    fn call<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut InstanceCore) -> R + Send + 'static,
    ) -> Option<R> {
        let (tx, rx) = mpsc::sync_channel(1);
        let task = CoreTask {
            run: Box::new(move |core| {
                let _ = tx.send(operation(core));
                None
            }),
            barrier: true,
        };
        if self
            .tasks
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .is_none_or(|tasks| tasks.send(task).is_err())
        {
            return None;
        }
        rx.recv().ok()
    }

    fn pending_result() -> TickResult {
        TickResult {
            needs_paint: true,
            // The worker owns job-queue pumping. This asks the host to show
            // the latest available view once without keeping a redraw loop
            // spinning while JavaScript runs.
            jobs_pending: false,
        }
    }

    /// Create a Solite instance and mount its component on the dedicated
    /// QuickJS worker thread. The initial mount completes before this returns.
    pub fn new(
        config: InstanceConfig,
        component_source: &str,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<Event>), InstanceError> {
        let source = component_source.to_owned();
        Self::spawn(move || InstanceCore::new_inner(config, &source))
    }

    pub fn new_from_file(
        config: InstanceConfig,
        component_path: &Path,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<Event>), InstanceError> {
        let path = component_path.to_path_buf();
        Self::spawn(move || InstanceCore::new_from_file_inner(config, &path))
    }

    pub fn new_from_dir(
        config: InstanceConfig,
        source_dir: &Path,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<Event>), InstanceError> {
        Self::new_from_file(config, source_dir)
    }

    pub fn new_from_virtual_files(
        config: InstanceConfig,
        files: Vec<crate::js::VirtualSourceFile>,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<Event>), InstanceError> {
        Self::spawn(move || InstanceCore::new_from_virtual_files_inner(config, files))
    }

    /// Queue a JS job-queue tick on this instance's worker thread. Duplicate
    /// ticks are coalesced while one is already queued or running. The
    /// returned result requests a redraw; `render()` returns the latest
    /// completed view, and `wake_handle()` can notify async host loops when a
    /// newer view has finished.
    pub fn tick(&mut self) -> TickResult {
        if self
            .tick_queued
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let queued = Arc::clone(&self.tick_queued);
            let sent = self
                .tasks
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .is_some_and(|tasks| {
                    tasks
                        .send(CoreTask {
                            run: Box::new(move |core| {
                                queued.store(false, Ordering::Release);
                                Some(core.tick().jobs_pending)
                            }),
                            barrier: true,
                        })
                        .is_ok()
                });
            if !sent {
                self.tick_queued.store(false, Ordering::Release);
            }
        }
        Self::pending_result()
    }

    /// Revision of the latest published document, without waiting for the worker.
    /// Compare within one instance only. Paint-only caret blinks do not advance it.
    pub fn document_revision(&self) -> u64 {
        self.output
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .expect("initial output is published before construction completes")
            .document_revision
    }

    /// Latest completed UI texture. This never waits for JavaScript or layout.
    pub fn render(&self) -> wgpu::TextureView {
        self.output
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .expect("Solite worker publishes its initial output before construction completes")
            .view
            .as_ref()
            .clone()
    }

    pub fn render_draw(&self, x: u32, y: u32, width: u32, height: u32) -> crate::gpu::BlitDraw {
        crate::gpu::BlitDraw {
            view: self.render(),
            x,
            y,
            width,
            height,
        }
    }

    pub fn texture(&self) -> Arc<wgpu::Texture> {
        Arc::clone(
            &self
                .output
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .expect("Solite worker publishes its initial output before construction completes")
                .texture,
        )
    }

    pub fn register_synced<T>(
        &mut self,
        name: impl Into<String>,
        initial: T,
        mode: crate::SyncMode,
    ) -> Result<crate::Synced<T>, crate::SyncError>
    where
        T: serde::Serialize + serde::de::DeserializeOwned + Send + 'static,
    {
        let name = name.into();
        self.call(move |core| core.register_synced(name, initial, mode))
            .expect("Solite instance worker stopped")
    }

    pub fn read_pixels(&self) -> Vec<u8> {
        self.call(|core| core.read_pixels()).unwrap_or_default()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.resize_with_scale_factor(width, height, self.viewport_environment().scale_factor);
    }

    pub fn resize_with_scale_factor(&mut self, width: u32, height: u32, scale_factor: f64) {
        let environment = self
            .viewport_environment()
            .with_logical_size(width, height)
            .with_scale_factor(scale_factor);
        self.set_viewport_environment(environment);
    }

    pub fn set_viewport_environment(&mut self, environment: ViewportEnvironment) {
        let mut environment = environment.normalized();
        if let Some(frame) = self.keyboard_frame {
            environment.keyboard_inset = frame.normalized(environment).bottom_inset();
        }
        if self.viewport == environment {
            return;
        }
        self.viewport = environment;
        self.enqueue_barrier(move |core| core.set_viewport_environment(environment));
    }

    pub fn sync_fullscreen_viewport(&mut self, viewport: &mut FullscreenViewport) -> bool {
        let Some(environment) = viewport.take_changed_environment() else {
            return false;
        };
        self.set_viewport_environment(environment);
        true
    }

    pub fn viewport_environment(&self) -> ViewportEnvironment {
        self.viewport
    }

    pub fn set_keyboard_frame(&mut self, frame: crate::KeyboardFrame) -> Result<bool, InputError> {
        let accepted = self.input_call(move |core| Ok(core.set_keyboard_frame(frame)))?;
        if accepted {
            self.keyboard_frame = Some(frame);
            self.viewport.keyboard_inset = frame.normalized(self.viewport).bottom_inset();
        }
        Ok(accepted)
    }

    pub fn clear_keyboard_frame(&mut self) {
        if self.keyboard_frame.take().is_some() {
            self.viewport.keyboard_inset = 0.;
            self.enqueue(move |core| core.clear_keyboard_frame());
        }
    }

    pub fn keyboard_frame(&self) -> Result<crate::KeyboardFrame, InputError> {
        self.input_call(|core| Ok(core.keyboard_frame()))
    }

    // Input observes earlier tasks in FIFO order. Unlike a GPU barrier it
    // can resolve layout without waiting for a pending paint to be submitted.
    fn input_call<R: Send + 'static>(
        &self,
        op: impl FnOnce(&mut InstanceCore) -> Result<R, InputError> + Send + 'static,
    ) -> Result<R, InputError> {
        if thread::current().id() == self.worker_id {
            return Err(InputError::Reentrant);
        }
        if self.worker_gate.stopping.load(Ordering::Acquire) {
            return Err(InputError::Stopped);
        }
        if *self
            .worker_gate
            .paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
        {
            return Err(InputError::Paused);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.enqueue(move |core| {
            let _ = tx.send(op(core));
        });
        rx.recv().map_err(|_| InputError::Stopped)?
    }

    pub fn dispatch_mouse(
        &mut self,
        x: f32,
        y: f32,
        event: MouseEvent,
    ) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_mouse(x, y, event))
    }

    /// The system cursor for the currently hovered element.
    pub fn cursor_icon(&mut self) -> Result<Option<crate::CursorIcon>, InputError> {
        self.input_call(InstanceCore::cursor_icon)
    }

    pub fn dispatch_wheel(
        &mut self,
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
    ) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_wheel(x, y, delta_x, delta_y))
    }

    pub fn dispatch_touch(&mut self, event: TouchEvent) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_touch(event))
    }

    pub fn dispatch_pointer(&mut self, event: PointerEvent) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_pointer(event))
    }

    pub fn set_clipboard(&mut self, clipboard: Option<Arc<dyn crate::Clipboard>>) {
        self.enqueue(move |core| core.set_clipboard(clipboard));
    }

    /// Ask the host to draw its native text menus instead of drawing them in Solite.
    pub fn set_host_text_context_menu(&mut self, enabled: bool) {
        self.enqueue(move |core| core.set_host_text_context_menu(enabled));
    }

    /// Take the latest right-click menu request for display on the host UI thread.
    pub fn take_text_context_menu(&mut self) -> Result<Option<crate::TextContextMenu>, InputError> {
        self.input_call(InstanceCore::take_text_context_menu)
    }

    /// Apply a command picked from a host menu to its original, still-focused field.
    pub fn activate_text_context_menu(
        &mut self,
        menu: crate::TextContextMenu,
        action: crate::TextEditAction,
    ) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.activate_text_context_menu(menu, action))
    }

    pub fn dispatch_text_input(
        &mut self,
        event: crate::TextInputEvent,
    ) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_text_input(event))
    }

    pub fn dispatch_text_input_for_session(
        &mut self,
        session: u64,
        event: crate::TextInputEvent,
    ) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_text_input_for_session(session, event))
    }

    pub fn text_input_state(&self) -> Result<Option<crate::TextInputState>, InputError> {
        self.input_call(InstanceCore::text_input_state)
    }

    pub fn dispatch_navigation(
        &mut self,
        action: crate::NavigationAction,
    ) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_navigation(action))
    }

    pub fn focus(&mut self, handle: ElementHandle) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.focus(handle))
    }

    pub fn focus_by_id(&mut self, id: &str) -> Result<InputResult, InputError> {
        let id = id.to_owned();
        self.input_call(move |core| core.focus_by_id(&id))
    }

    pub fn focused_element(&self) -> Result<Option<ElementHandle>, InputError> {
        self.input_call(InstanceCore::focused_element)
    }

    pub fn blur(&mut self) -> Result<InputResult, InputError> {
        self.input_call(InstanceCore::blur)
    }

    pub fn cancel_pointers(&mut self) -> Result<InputResult, InputError> {
        self.input_call(|core| core.cancel_pointers())
    }

    pub fn has_pointer_capture(&self, id: PointerId) -> bool {
        self.input_call(move |core| Ok(core.has_pointer_capture(id)))
            .unwrap_or(false)
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Result<Option<ElementHandle>, InputError> {
        self.input_call(move |core| core.hit_test(x, y))
    }

    pub fn is_element_valid(&self, element: ElementHandle) -> bool {
        self.input_call(move |core| Ok(core.is_element_valid(element)))
            .unwrap_or(false)
    }

    pub fn dispatch_key_down(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_key_down(event))
    }

    pub fn dispatch_key_up(&mut self, event: KeyboardEvent) -> Result<InputResult, InputError> {
        self.input_call(move |core| core.dispatch_key_up(event))
    }

    pub fn state(&self) -> StateHandle {
        self.state.clone()
    }

    /// Serialize a typed event and queue it for delivery on the instance worker.
    pub fn dispatch_host_event(
        &mut self,
        event: &impl ToUiEvent,
    ) -> Result<TickResult, HostEventError> {
        let event = HostEventEnvelope::encode(event)?;
        self.enqueue(move |core| {
            core.dispatch_event_envelope(event);
        });
        Ok(Self::pending_result())
    }

    #[cfg(feature = "a11y")]
    pub fn accessibility_tree(&self) -> accesskit::TreeUpdate {
        self.call(|core| core.accessibility_tree())
            .expect("Solite instance worker stopped")
    }

    #[cfg(feature = "a11y")]
    pub fn perform_accessibility_action(
        &mut self,
        request: &accesskit::ActionRequest,
    ) -> TickResult {
        let request = request.clone();
        self.enqueue(move |core| {
            let _ = core.perform_accessibility_action(&request);
        });
        Self::pending_result()
    }

    pub fn take_send_event_error(&self) -> Option<String> {
        self.call(|core| core.take_send_event_error()).flatten()
    }

    pub fn next_blink_deadline(&self) -> Option<std::time::Instant> {
        self.call(|core| core.next_blink_deadline()).flatten()
    }

    pub fn next_wake_deadline(&self) -> Option<std::time::Instant> {
        self.call(|core| core.next_wake_deadline()).flatten()
    }

    /// A notification source for event-driven hosts. It wakes after worker
    /// paints and state changes, so hosts can request redraws without polling.
    pub fn wake_handle(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.wake)
    }

    /// Set a host redraw callback invoked after each newly painted view is
    /// published. It runs on the worker thread; keep it short and do not call
    /// blocking worker methods from it.
    pub fn set_redraw_callback(&self, callback: impl Fn() + Send + Sync + 'static) {
        *self
            .redraw_callback
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(callback));
    }

    /// Wait for current Solite work to finish and pause the instance worker.
    /// While paused, it will not process queued work or submit GPU commands.
    /// Pair this with [`resume_painting`](Self::resume_painting) when the host
    /// must reconfigure a wgpu surface that shares this device.
    pub fn pause_painting(&mut self) {
        if *self
            .worker_gate
            .paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
        {
            return;
        }
        let gate = Arc::clone(&self.worker_gate);
        self.call(move |_| {
            *gate.paused.lock().unwrap_or_else(|p| p.into_inner()) = true;
        })
        .expect("Solite instance worker stopped");
    }

    /// Resume processing queued instance work after a host GPU operation.
    pub fn resume_painting(&mut self) {
        *self
            .worker_gate
            .paused
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = false;
        self.worker_gate.resumed.notify_all();
    }

    pub fn add_stylesheet(&mut self, css: &str) -> StylesheetId {
        let css = css.to_owned();
        self.call(move |core| core.add_stylesheet(&css))
            .expect("Solite instance worker stopped")
    }

    pub fn replace_stylesheet(&mut self, id: StylesheetId, css: &str) -> bool {
        let css = css.to_owned();
        self.call(move |core| core.replace_stylesheet(id, &css))
            .unwrap_or(false)
    }

    pub fn remove_stylesheet(&mut self, id: StylesheetId) -> bool {
        self.call(move |core| core.remove_stylesheet(id))
            .unwrap_or(false)
    }

    pub fn upsert_stylesheet(&mut self, id: Option<StylesheetId>, css: &str) -> StylesheetId {
        let css = css.to_owned();
        self.call(move |core| core.upsert_stylesheet(id, &css))
            .expect("Solite instance worker stopped")
    }

    pub fn reload_imported_stylesheets(
        &mut self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> bool {
        let paths = paths
            .into_iter()
            .map(|path| path.as_ref().to_path_buf())
            .collect::<Vec<_>>();
        self.call(move |core| core.reload_imported_stylesheets(paths))
            .unwrap_or(false)
    }

    pub fn input_value(&self, node_id: NodeId) -> Option<String> {
        self.call(move |core| core.input_value(node_id)).flatten()
    }

    pub fn set_input_value(&mut self, node_id: NodeId, value: impl Into<String>) -> bool {
        let value = value.into();
        self.call(move |core| core.set_input_value(node_id, value))
            .unwrap_or(false)
    }

    pub fn set_scrollbar_theme(&mut self, theme: Option<crate::scrollbar::ScrollbarTheme>) {
        self.enqueue(move |core| core.set_scrollbar_theme(theme));
    }

    pub fn size(&self) -> (u32, u32) {
        (self.viewport.logical_width, self.viewport.logical_height)
    }

    pub fn container_id(&self) -> NodeId {
        self.container_id
    }

    pub fn select_node_ids(&self) -> Vec<NodeId> {
        self.call(|core| core.select_node_ids()).unwrap_or_default()
    }

    pub fn set_select_dropdown_open(&mut self, select_id: NodeId, open: bool) {
        self.enqueue(move |core| core.set_select_dropdown_open(select_id, open));
    }

    pub fn set_shell_provider(&self, shell_provider: Arc<dyn blitz_traits::shell::ShellProvider>) {
        self.enqueue(move |core| core.set_shell_provider(shell_provider));
    }

    pub fn set_base_url(&self, url: &str) -> bool {
        let url = url.to_owned();
        if url::Url::parse(&url).is_err() {
            return false;
        }
        self.enqueue(move |core| {
            let _ = core.set_base_url(&url);
        });
        true
    }

    pub fn register_font_bytes(
        &mut self,
        family: &str,
        bytes: Vec<u8>,
        format: crate::fonts::FontFormat,
    ) -> StylesheetId {
        let family = family.to_owned();
        self.call(move |core| core.register_font_bytes(&family, bytes, format))
            .expect("Solite instance worker stopped")
    }

    pub fn register_font_from_path(
        &mut self,
        family: &str,
        path: &Path,
    ) -> Result<StylesheetId, RegisterFontError> {
        let family = family.to_owned();
        let path = path.to_path_buf();
        self.call(move |core| core.register_font_from_path(&family, &path))
            .expect("Solite instance worker stopped")
    }

    pub fn register_image_bytes(&self, url: impl Into<String>, bytes: Vec<u8>) {
        let url = url.into();
        self.enqueue(move |core| core.register_image_bytes(url, bytes));
    }

    pub fn register_image_from_path(
        &self,
        url: impl Into<String>,
        path: &Path,
    ) -> Result<(), RegisterImageError> {
        let url = url.into();
        let path = path.to_path_buf();
        self.call(move |core| core.register_image_from_path(url, &path))
            .expect("Solite instance worker stopped")
    }

    pub fn watch_files(component_path: &Path) -> notify::Result<super::FileWatch> {
        InstanceCore::watch_files(component_path)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.worker_gate.stopping.store(true, Ordering::Release);
        *self.tasks.lock().unwrap_or_else(|p| p.into_inner()) = None;
        *self
            .worker_gate
            .paused
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = false;
        self.worker_gate.resumed.notify_all();
        // Finish cancellation and GPU teardown before the caller can unload
        // the graphics driver. A redraw callback can drop the last handle on
        // this very worker, in which case joining would deadlock.
        if thread::current().id() != self.worker_id
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}
