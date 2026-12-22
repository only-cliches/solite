//! Bevy 0.20 integration for a Solite overlay on a marked 3D camera.
//!
//! Add [`SolitePlugin`] after Bevy's rendering plugins and put [`SoliteCamera`]
//! on the camera. Access the UI through [`SoliteUi`] and read [`SoliteEvent`]
//! messages from normal Bevy systems.
//!
//! When a text control receives focus, `SolitePlugin` enables Bevy's window
//! IME and updates `Window::ime_position` from Solite's caret rectangle. Read
//! [`SoliteUi::text_input_state`] for input purpose/caret information, or call
//! [`SoliteUi::dispatch_text_input`] to feed host-originated commits and
//! selection edits. The editor API uses UTF-8 byte offsets and keeps password
//! surrounding text redacted.

use std::sync::Arc;

use bevy::{
    camera::CompositingSpace,
    core_pipeline::{
        schedule::{Core3d, Core3dSystems},
        upscaling::upscaling,
    },
    input::{
        ButtonState,
        keyboard::{Key, KeyCode},
        mouse::{MouseButton as BevyMouseButton, MouseScrollUnit},
        touch::TouchPhase as BevyTouchPhase,
    },
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, RenderApp,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        view::{ResolvedCompositingSpace, ViewTarget},
    },
    window::{
        CursorIcon as BevyCursorIcon, CursorSystems, Ime, PrimaryWindow, SystemCursorIcon,
        WindowEvent,
    },
};
use tokio::sync::mpsc;

#[cfg(feature = "bevy-world")]
use crate::bevy_world::{self, SoliteWorldCamera, SoliteWorldInput, SoliteWorldRegistry};
use crate::instance::InstanceCore as Instance;
use crate::{
    Event, InstanceConfig, KeyboardEvent, MouseButton, MouseEvent, StateHandle, TextInputEvent,
    TextInputState, TouchEvent, TouchPhase, VirtualSourceFile,
    gpu::{BlitColorSpace, BlitContext, BlitDraw},
};
#[cfg(feature = "bevy-world")]
use bevy::{camera::visibility::VisibleEntities, picking::mesh_picking::ray_cast::MeshRayCast};

/// Logical pixel bounds of the overlay in the primary window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Marks the 3D camera that composites the overlay.
#[derive(Component, Clone, Copy, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct SoliteCamera;

/// Lets macOS windows keep presenting while their swapchain size settles.
pub struct SoliteLiveResizePlugin;

impl Plugin for SoliteLiveResizePlugin {
    fn build(&self, app: &mut App) {
        #[cfg(target_os = "macos")]
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            use bevy::render::{Render, view::window::create_surfaces};
            render_app.add_systems(Render, settle_surface_sizes.before(create_surfaces));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = app;
    }
}

#[cfg(target_os = "macos")]
fn settle_surface_sizes(
    mut windows: Query<(Entity, &mut bevy::render::view::window::ExtractedWindow)>,
    mut sizes: Local<
        std::collections::HashMap<Entity, ((u32, u32), crate::gpu::WindowSurfaceResize)>,
    >,
) {
    sizes.retain(|entity, _| windows.contains(*entity));
    for (entity, mut window) in &mut windows {
        let requested = (window.physical_width, window.physical_height);
        if window.is_added() {
            sizes.remove(&entity);
        }
        let (configured, resize) = sizes
            .entry(entity)
            .or_insert_with(|| (requested, Default::default()));
        window.size_changed = resize.should_resize(*configured, requested);
        if window.size_changed {
            *configured = requested;
        } else if *configured != requested {
            (window.physical_width, window.physical_height) = *configured;
        }
    }
}

/// A JS event emitted by the overlay.
#[derive(Message, Clone, Debug)]
pub struct SoliteEvent(pub Event);

/// Result for one Bevy window input event routed through Solite.
#[derive(Message, Clone, Copy, Debug)]
pub struct SoliteInput(pub crate::InputResult);

/// The mounted UI. Access this as a Bevy `NonSend` or `NonSendMut` parameter.
pub struct SoliteUi {
    /// Access state, events, and styles on the mounted instance. The plugin
    /// owns painting; calling `render`, `render_draw`, or `read_pixels` here
    /// can race with Bevy's pipelined rendering.
    pub instance: Instance,
    events: mpsc::UnboundedReceiver<Event>,
    rect: Option<OverlayRect>,
    scale: f64,
    cursor: (f32, f32),
    focused: bool,
    keys: std::collections::HashSet<KeyCode>,
    last_input: crate::InputResult,
    ime_enabled: bool,
    ime_composing: bool,
    pending_paint: bool,
    frame_rect: Option<OverlayRect>,
}

impl SoliteUi {
    /// Get the thread-safe state handle for updating the Solid store.
    pub fn state(&self) -> StateHandle {
        self.instance.state()
    }

    /// Whether keyboard events are routed to the overlay.
    pub fn has_focus(&self) -> bool {
        self.focused
    }
    /// The consumption and scheduling outcome from the latest routed event.
    pub fn last_input_result(&self) -> crate::InputResult {
        self.last_input
    }

    /// Route keyboard input to the overlay, or clear its focused element.
    /// A subsequent Tab key press selects the first focusable element.
    pub fn set_keyboard_focus(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            if self.ime_composing {
                self.last_input = self
                    .instance
                    .dispatch_text_input(TextInputEvent::Cancel)
                    .unwrap_or_default();
                self.ime_composing = false;
            }
            self.last_input = self.instance.blur().unwrap_or_default();
        }
    }

    /// Current focused text-control state for native keyboard and cursor setup.
    pub fn text_input_state(&mut self) -> Result<Option<TextInputState>, crate::InputError> {
        self.instance.text_input_state()
    }

    /// Forward a host-provided IME edit or lifecycle action.
    pub fn dispatch_text_input(
        &mut self,
        event: TextInputEvent,
    ) -> Result<crate::InputResult, crate::InputError> {
        self.instance.dispatch_text_input(event)
    }

    /// Whether the overlay currently requests native IME text input.
    pub fn ime_enabled(&self) -> bool {
        self.ime_enabled
    }
}

/// Mount a compiled Solite module as an overlay in the primary window.
#[derive(Clone)]
pub struct SolitePlugin {
    source: OverlaySource,
    stylesheets: Vec<String>,
    initial_state: Option<serde_json::Value>,
    rect: Option<OverlayRect>,
}

#[derive(Clone)]
enum OverlaySource {
    Module(String),
    Files(Vec<VirtualSourceFile>),
}

impl SolitePlugin {
    pub fn new(compiled_module: impl Into<String>) -> Self {
        Self {
            source: OverlaySource::Module(compiled_module.into()),
            stylesheets: Vec::new(),
            initial_state: None,
            rect: None,
        }
    }

    /// Mount precompiled virtual files, such as an AOT bundle's `modules()`.
    pub fn from_virtual_files(files: Vec<VirtualSourceFile>) -> Self {
        Self {
            source: OverlaySource::Files(files),
            stylesheets: Vec::new(),
            initial_state: None,
            rect: None,
        }
    }

    /// Compile a JSX or TSX module and use it as the overlay entry point.
    #[cfg(feature = "jsx-compiler")]
    pub fn from_jsx(
        path: impl AsRef<std::path::Path>,
        source: &str,
    ) -> Result<Self, crate::CompileError> {
        Ok(Self::new(crate::compile_component_source(
            path.as_ref(),
            source,
        )?))
    }

    pub fn with_stylesheet(mut self, css: impl Into<String>) -> Self {
        self.stylesheets.push(css.into());
        self
    }

    pub fn with_initial_state(mut self, state: serde_json::Value) -> Self {
        self.initial_state = Some(state);
        self
    }

    /// Constrain the overlay to a fixed rectangle; by default it fills the window.
    pub fn with_rect(mut self, rect: OverlayRect) -> Self {
        assert!(
            rect.width > 0 && rect.height > 0,
            "overlay dimensions must be nonzero"
        );
        self.rect = Some(rect);
        self
    }
}

#[derive(Resource, Clone)]
struct OverlaySettings(SolitePlugin);

#[derive(Resource, Clone, Default)]
struct OverlayDraw(Option<BlitDraw>);

impl Plugin for SolitePlugin {
    fn build(&self, app: &mut App) {
        install_window_cursor(app);
        app.insert_resource(OverlaySettings(self.clone()))
            .add_message::<SoliteEvent>()
            .add_message::<SoliteInput>()
            .add_plugins(ExtractComponentPlugin::<SoliteCamera>::default())
            .add_systems(PreStartup, mount)
            .add_systems(PreUpdate, (forward_input, publish_overlay_events).chain())
            .add_systems(PostUpdate, (update_ui, publish_overlay_events).chain());
        #[cfg(feature = "gamepad")]
        install_gamepads(app);
        let render_app = app
            .get_sub_app_mut(RenderApp)
            .expect("SolitePlugin requires Bevy's RenderPlugin");
        render_app
            .init_resource::<OverlayDraw>()
            .add_systems(ExtractSchedule, extract_overlay)
            .add_systems(
                Core3d,
                composite
                    .after(Core3dSystems::PostProcess)
                    .after(bevy::ui_render::render_pass::ui_pass)
                    .before(upscaling),
            );
    }
}

struct SoliteWindowCursorPlugin;

pub(crate) fn install_window_cursor(app: &mut App) {
    if !app.is_plugin_added::<SoliteWindowCursorPlugin>() {
        app.add_plugins(SoliteWindowCursorPlugin);
    }
}

impl Plugin for SoliteWindowCursorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, update_window_cursor.before(CursorSystems::Update));
    }
}

fn update_window_cursor(
    mut commands: Commands,
    windows: Query<(Entity, Option<&BevyCursorIcon>), With<PrimaryWindow>>,
    mut events: MessageReader<WindowEvent>,
    mut overlay: Option<NonSendMut<SoliteUi>>,
    #[cfg(feature = "bevy-world")] mut world: Option<NonSendMut<SoliteWorldRegistry>>,
    mut previous: Local<Option<Option<BevyCursorIcon>>>,
) {
    let Ok((window, current)) = windows.single() else {
        return;
    };
    let mut cursor_changed = false;
    for event in events.read() {
        cursor_changed |= match event {
            WindowEvent::CursorMoved(event) => event.window == window,
            WindowEvent::MouseButtonInput(event) => event.window == window,
            WindowEvent::CursorLeft(event) => event.window == window,
            WindowEvent::WindowFocused(event) => event.window == window,
            _ => false,
        };
    }
    if !cursor_changed {
        return;
    }

    let cursor = overlay.as_mut().and_then(|ui| {
        let (x, y) = ui.cursor;
        let (width, height) = ui.instance.size();
        if x >= 0. && y >= 0. && x < width as f32 && y < height as f32 {
            ui.instance.cursor_icon().ok().flatten()
        } else {
            None
        }
    });
    #[cfg(feature = "bevy-world")]
    let cursor = cursor.or_else(|| world.as_mut().and_then(|world| world.cursor_icon()));

    if let Some(cursor) = cursor {
        previous.get_or_insert_with(|| current.cloned());
        let next = BevyCursorIcon::System(system_cursor(cursor));
        if current != Some(&next) {
            commands.entity(window).insert(next);
        }
    } else if let Some(previous) = previous.take() {
        if let Some(icon) = previous {
            commands.entity(window).insert(icon);
        } else {
            commands.entity(window).remove::<BevyCursorIcon>();
        }
    }
}

fn system_cursor(icon: crate::CursorIcon) -> SystemCursorIcon {
    macro_rules! map_icons {
        ($($name:ident),* $(,)?) => {
            match icon {
                $(crate::CursorIcon::$name => SystemCursorIcon::$name,)*
                _ => SystemCursorIcon::Default,
            }
        };
    }
    map_icons!(
        Default,
        ContextMenu,
        Help,
        Pointer,
        Progress,
        Wait,
        Cell,
        Crosshair,
        Text,
        VerticalText,
        Alias,
        Copy,
        Move,
        NoDrop,
        NotAllowed,
        Grab,
        Grabbing,
        EResize,
        NResize,
        NeResize,
        NwResize,
        SResize,
        SeResize,
        SwResize,
        WResize,
        EwResize,
        NsResize,
        NeswResize,
        NwseResize,
        ColResize,
        RowResize,
        AllScroll,
        ZoomIn,
        ZoomOut,
    )
}

fn mount(world: &mut World) {
    let settings = world.resource::<OverlaySettings>().0.clone();
    let device = Arc::new(world.resource::<RenderDevice>().wgpu_device().clone());
    let queue = Arc::new((**world.resource::<RenderQueue>()).clone());
    let mut windows = world.query_filtered::<&Window, With<PrimaryWindow>>();
    let window = windows
        .single(world)
        .expect("SolitePlugin requires a primary window");
    let rect = bounds(settings.rect, window);
    let scale = window.scale_factor() as f64;
    let mut config =
        InstanceConfig::new(device, queue, rect.width, rect.height).with_scale_factor(scale);
    config.stylesheets = settings.stylesheets;
    config.initial_state = settings.initial_state;
    let mounted = match settings.source {
        OverlaySource::Module(source) => Instance::new_inner(config, &source),
        OverlaySource::Files(files) => Instance::new_from_virtual_files_inner(config, files),
    };
    let (instance, events) = mounted.expect("mount Solite overlay");
    world.insert_non_send(SoliteUi {
        instance,
        events,
        rect: settings.rect,
        scale,
        cursor: (-1.0, -1.0),
        focused: false,
        keys: Default::default(),
        last_input: crate::InputResult::default(),
        ime_enabled: false,
        ime_composing: false,
        pending_paint: true,
        frame_rect: None,
    });
}

fn bounds(rect: Option<OverlayRect>, window: &Window) -> OverlayRect {
    rect.unwrap_or(OverlayRect {
        x: 0,
        y: 0,
        width: window.width().round().max(1.0) as u32,
        height: window.height().round().max(1.0) as u32,
    })
}

fn update_ui(mut ui: NonSendMut<SoliteUi>, windows: Query<&Window, With<PrimaryWindow>>) {
    let Ok(window) = windows.single() else {
        ui.frame_rect = None;
        return;
    };
    let rect = bounds(ui.rect, window);
    let scale = window.scale_factor() as f64;
    if ui.instance.size() != (rect.width, rect.height) || ui.scale != scale {
        ui.instance
            .resize_with_scale_factor(rect.width, rect.height, scale);
        ui.scale = scale;
    }
    let tick = ui.instance.tick();
    ui.pending_paint |= tick.needs_paint;
    let physical = |n: u32| (n as f64 * scale).round() as u32;
    ui.frame_rect = Some(OverlayRect {
        x: physical(rect.x),
        y: physical(rect.y),
        width: physical(rect.width).max(1),
        height: physical(rect.height).max(1),
    });
}

fn publish_overlay_events(mut ui: NonSendMut<SoliteUi>, mut events: MessageWriter<SoliteEvent>) {
    while let Ok(event) = ui.events.try_recv() {
        events.write(SoliteEvent(event));
    }
}

fn render_pending(ui: &mut SoliteUi, draw: &mut OverlayDraw) {
    let Some(rect) = ui.frame_rect else {
        draw.0 = None;
        return;
    };
    if ui.pending_paint || draw.0.is_none() {
        draw.0 = Some(
            ui.instance
                .render_draw(rect.x, rect.y, rect.width, rect.height),
        );
        ui.pending_paint = false;
    }
}

fn extract_overlay(
    mut main_world: ResMut<MainWorld>,
    mut draw: ResMut<OverlayDraw>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    // Extraction waits for the previous render submission before repainting the shared texture.
    if let Some(mut ui) = main_world.get_non_send_mut::<SoliteUi>() {
        render_pending(&mut ui, &mut draw);
    } else {
        draw.0 = None;
    }
}

#[cfg(feature = "gamepad")]
struct ControllerPlugin;

#[cfg(feature = "gamepad")]
pub(crate) fn install_gamepads(app: &mut App) {
    if !app.is_plugin_added::<ControllerPlugin>() {
        app.add_plugins(ControllerPlugin);
    }
}

#[cfg(feature = "gamepad")]
impl Plugin for ControllerPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SoliteInput>();
        app.init_resource::<SoliteGamepad>().add_systems(
            PreUpdate,
            forward_gamepads
                .after(bevy::input::InputSystems)
                .after(forward_input),
        );
    }
}

/// Configure or disable navigation driven by Bevy's controller components.
#[cfg(feature = "gamepad")]
#[derive(Resource)]
pub struct SoliteGamepad {
    pub enabled: bool,
    pub navigation: crate::gamepad::GamepadNavigation,
    /// Set a world UI entity to route controller actions there instead of the HUD.
    #[cfg(feature = "bevy-world")]
    pub world_ui: Option<Entity>,
    active: Option<Entity>,
}

#[cfg(feature = "gamepad")]
impl Default for SoliteGamepad {
    fn default() -> Self {
        Self {
            enabled: true,
            navigation: Default::default(),
            #[cfg(feature = "bevy-world")]
            world_ui: None,
            active: None,
        }
    }
}

#[cfg(feature = "gamepad")]
fn forward_gamepads(
    mut overlay: Option<NonSendMut<SoliteUi>>,
    #[cfg(feature = "bevy-world")] mut registry: Option<NonSendMut<SoliteWorldRegistry>>,
    #[cfg(feature = "bevy-world")] mut world_results: Option<MessageWriter<SoliteWorldInput>>,
    mut config: ResMut<SoliteGamepad>,
    time: Res<Time>,
    pads: Query<(Entity, &Gamepad)>,
    mut results: MessageWriter<SoliteInput>,
) {
    let selected = pads.iter().next().filter(|_| config.enabled);
    let entity = selected.map(|(entity, _)| entity);
    if config.active != entity {
        config.navigation.reset();
        config.active = entity;
    }
    if let Some((_, pad)) = selected {
        let state = crate::gamepad::bevy_gamepad_state(pad);
        for action in config.navigation.update(state, time.delta_secs()) {
            #[cfg(feature = "bevy-world")]
            if let Some(target) = config.world_ui
                && let Some(registry) = registry.as_mut()
                && registry.contains_ui(target)
            {
                let result = registry
                    .dispatch_navigation(target, action)
                    .unwrap_or_default();
                results.write(SoliteInput(result));
                if let Some(writer) = world_results.as_mut() {
                    writer.write(SoliteWorldInput {
                        ui: target,
                        surface: Entity::PLACEHOLDER,
                        result,
                    });
                }
                continue;
            }
            let Some(ui) = overlay.as_mut() else { continue };
            ui.last_input = ui.instance.dispatch_navigation(action).unwrap_or_default();
            ui.focused |= ui.last_input.consumed;
            results.write(SoliteInput(ui.last_input));
        }
    }
}

pub(crate) fn forward_input(
    mut ui: NonSendMut<SoliteUi>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut input: MessageReader<WindowEvent>,
    mut input_results: MessageWriter<SoliteInput>,
    #[cfg(feature = "bevy-world")] mut world_results: Option<MessageWriter<SoliteWorldInput>>,
    #[cfg(feature = "bevy-world")] mut world_registry: Option<NonSendMut<SoliteWorldRegistry>>,
    #[cfg(feature = "bevy-world")] mut world_raycast: Option<MeshRayCast>,
    #[cfg(feature = "bevy-world")] world_cameras: Query<
        (Entity, &Camera, &GlobalTransform, &VisibleEntities),
        With<SoliteWorldCamera>,
    >,
) {
    let Ok((window_id, mut window)) = windows.single_mut() else {
        return;
    };
    let rect = bounds(ui.rect, &window);
    sync_ime_window(&mut ui, &mut window, rect);
    let events = input.read();
    #[cfg(feature = "bevy-world")]
    let events = bevy_world::coalesce_cursor_moves(events, world_registry.is_some());
    for event in events {
        match event {
            WindowEvent::CursorMoved(e) if e.window == window_id => {
                ui.cursor = (e.position.x - rect.x as f32, e.position.y - rect.y as f32);
                let (x, y) = ui.cursor;
                #[cfg(feature = "bevy-world")]
                let captured = forward_world_pointer(
                    &mut world_registry,
                    &mut world_raycast,
                    &world_cameras,
                    crate::PointerEvent {
                        id: crate::PointerEvent::MOUSE_ID,
                        kind: crate::PointerKind::Mouse,
                        phase: crate::PointerPhase::Move,
                        x: e.position.x,
                        y: e.position.y,
                        button: None,
                        buttons: crate::PointerButtons::default(),
                        pressure: None,
                    },
                    true,
                );
                #[cfg(feature = "bevy-world")]
                if let Some(result) = captured {
                    ui.last_input = result.result;
                    input_results.write(SoliteInput(ui.last_input));
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                    continue;
                }
                ui.last_input = ui
                    .instance
                    .dispatch_mouse(x, y, MouseEvent::Move { x, y })
                    .unwrap_or_default();
                #[cfg(feature = "bevy-world")]
                if !ui.last_input.consumed {
                    if let Some(result) = forward_world_pointer(
                        &mut world_registry,
                        &mut world_raycast,
                        &world_cameras,
                        crate::PointerEvent {
                            id: crate::PointerEvent::MOUSE_ID,
                            kind: crate::PointerKind::Mouse,
                            phase: crate::PointerPhase::Move,
                            x: e.position.x,
                            y: e.position.y,
                            button: None,
                            buttons: crate::PointerButtons::default(),
                            pressure: None,
                        },
                        false,
                    ) {
                        ui.last_input = ui.last_input.merge(result.result);
                        if let Some(writer) = world_results.as_mut() {
                            writer.write(result);
                        }
                    }
                } else if let Some(registry) = world_registry.as_mut()
                    && let Ok(Some(result)) = registry.cancel_pointer(crate::PointerEvent::MOUSE_ID)
                {
                    ui.last_input = ui.last_input.merge(result.result);
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                }
            }
            WindowEvent::CursorLeft(e) if e.window == window_id => {
                ui.cursor = (-1.0, -1.0);
                ui.last_input = ui
                    .instance
                    .dispatch_mouse(-1.0, -1.0, MouseEvent::Move { x: -1.0, y: -1.0 })
                    .unwrap_or_default();
                #[cfg(feature = "bevy-world")]
                if let Some(registry) = world_registry.as_mut() {
                    let _ = registry.clear_mouse_hover();
                }
            }
            WindowEvent::MouseButtonInput(e) if e.window == window_id => {
                let button = match e.button {
                    BevyMouseButton::Left => MouseButton::Left,
                    BevyMouseButton::Right => MouseButton::Right,
                    BevyMouseButton::Middle => MouseButton::Middle,
                    _ => continue,
                };
                let (x, y) = ui.cursor;
                if e.state == ButtonState::Pressed && button == MouseButton::Left {
                    ui.focused =
                        x >= 0.0 && y >= 0.0 && x < rect.width as f32 && y < rect.height as f32;
                }
                let event = match e.state {
                    ButtonState::Pressed => MouseEvent::Down { x, y, button },
                    ButtonState::Released => MouseEvent::Up { x, y, button },
                };
                #[cfg(feature = "bevy-world")]
                let pointer_event =
                    crate::PointerEvent::mouse(x + rect.x as f32, y + rect.y as f32, event);
                #[cfg(feature = "bevy-world")]
                if let Some(result) = forward_world_pointer(
                    &mut world_registry,
                    &mut world_raycast,
                    &world_cameras,
                    pointer_event,
                    true,
                ) {
                    ui.last_input = result.result;
                    input_results.write(SoliteInput(ui.last_input));
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                    continue;
                }
                ui.last_input = ui.instance.dispatch_mouse(x, y, event).unwrap_or_default();
                #[cfg(feature = "bevy-world")]
                if !ui.last_input.consumed {
                    if let Some(result) = forward_world_pointer(
                        &mut world_registry,
                        &mut world_raycast,
                        &world_cameras,
                        pointer_event,
                        false,
                    ) {
                        if pointer_event.phase == crate::PointerPhase::Down {
                            let mut cancel = pointer_event.at([x, y]);
                            cancel.phase = crate::PointerPhase::Cancel;
                            cancel.buttons = crate::PointerButtons::default();
                            if let Ok(cleanup) = ui.instance.dispatch_pointer(cancel) {
                                ui.last_input.needs_paint |= cleanup.needs_paint;
                                ui.last_input.jobs_pending |= cleanup.jobs_pending;
                            }
                        }
                        ui.last_input = ui.last_input.merge(result.result);
                        if let Some(writer) = world_results.as_mut() {
                            writer.write(result);
                        }
                    }
                } else if e.state == ButtonState::Released
                    && let Some(registry) = world_registry.as_mut()
                    && let Ok(Some(result)) = registry.cancel_pointer(crate::PointerEvent::MOUSE_ID)
                {
                    ui.last_input = ui.last_input.merge(result.result);
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                }
            }
            WindowEvent::MouseWheel(e) if e.window == window_id => {
                let factor = if e.unit == MouseScrollUnit::Line {
                    16.0
                } else {
                    1.0
                };
                let (x, y) = ui.cursor;
                #[cfg(feature = "bevy-world")]
                if let Some(result) = forward_world_wheel(
                    &mut world_registry,
                    &mut world_raycast,
                    &world_cameras,
                    Vec2::new(x + rect.x as f32, y + rect.y as f32),
                    e.x * factor,
                    e.y * factor,
                    true,
                ) {
                    ui.last_input = result.result;
                    input_results.write(SoliteInput(ui.last_input));
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                    continue;
                }
                ui.last_input = ui
                    .instance
                    .dispatch_mouse(
                        x,
                        y,
                        MouseEvent::Wheel {
                            x,
                            y,
                            delta_x: e.x * factor,
                            delta_y: e.y * factor,
                        },
                    )
                    .unwrap_or_default();
                #[cfg(feature = "bevy-world")]
                if !ui.last_input.consumed {
                    if let Some(result) = forward_world_wheel(
                        &mut world_registry,
                        &mut world_raycast,
                        &world_cameras,
                        Vec2::new(x + rect.x as f32, y + rect.y as f32),
                        e.x * factor,
                        e.y * factor,
                        false,
                    ) {
                        ui.last_input = ui.last_input.merge(result.result);
                        if let Some(writer) = world_results.as_mut() {
                            writer.write(result);
                        }
                    }
                }
            }
            WindowEvent::TouchInput(e) if e.window == window_id => {
                let x = e.position.x - rect.x as f32;
                let y = e.position.y - rect.y as f32;
                let phase = match e.phase {
                    BevyTouchPhase::Started => TouchPhase::Started,
                    BevyTouchPhase::Moved => TouchPhase::Moved,
                    BevyTouchPhase::Ended => TouchPhase::Ended,
                    BevyTouchPhase::Canceled => TouchPhase::Cancelled,
                };
                if phase == TouchPhase::Started {
                    ui.focused =
                        x >= 0.0 && y >= 0.0 && x < rect.width as f32 && y < rect.height as f32;
                }
                #[cfg(feature = "bevy-world")]
                let pointer_event: crate::PointerEvent = TouchEvent {
                    id: e.id,
                    phase,
                    x: e.position.x,
                    y: e.position.y,
                }
                .into();
                #[cfg(feature = "bevy-world")]
                if let Some(result) = forward_world_pointer(
                    &mut world_registry,
                    &mut world_raycast,
                    &world_cameras,
                    pointer_event,
                    true,
                ) {
                    ui.last_input = result.result;
                    input_results.write(SoliteInput(ui.last_input));
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                    continue;
                }
                ui.last_input = ui
                    .instance
                    .dispatch_touch(TouchEvent {
                        id: e.id,
                        phase,
                        x,
                        y,
                    })
                    .unwrap_or_default();
                #[cfg(feature = "bevy-world")]
                if !ui.last_input.consumed {
                    if let Some(result) = forward_world_pointer(
                        &mut world_registry,
                        &mut world_raycast,
                        &world_cameras,
                        pointer_event,
                        false,
                    ) {
                        if pointer_event.phase == crate::PointerPhase::Down {
                            let mut cancel = pointer_event.at([x, y]);
                            cancel.phase = crate::PointerPhase::Cancel;
                            cancel.buttons = crate::PointerButtons::default();
                            if let Ok(cleanup) = ui.instance.dispatch_pointer(cancel) {
                                ui.last_input.needs_paint |= cleanup.needs_paint;
                                ui.last_input.jobs_pending |= cleanup.jobs_pending;
                            }
                        }
                        ui.last_input = ui.last_input.merge(result.result);
                        if let Some(writer) = world_results.as_mut() {
                            writer.write(result);
                        }
                    }
                } else if phase == TouchPhase::Moved
                    && let Some(registry) = world_registry.as_mut()
                    && let Ok(Some(result)) = registry.cancel_pointer(e.id)
                {
                    ui.last_input = ui.last_input.merge(result.result);
                    if let Some(writer) = world_results.as_mut() {
                        writer.write(result);
                    }
                }
            }
            WindowEvent::KeyboardInput(e) if e.window == window_id => {
                let pressed = e.state == ButtonState::Pressed;
                if pressed {
                    ui.keys.insert(e.key_code);
                } else {
                    ui.keys.remove(&e.key_code);
                }
                if !ui.focused {
                    continue;
                }
                let shortcut = (ui.keys.contains(&KeyCode::ControlLeft)
                    || ui.keys.contains(&KeyCode::ControlRight)
                    || ui.keys.contains(&KeyCode::SuperLeft)
                    || ui.keys.contains(&KeyCode::SuperRight))
                    && !(ui.keys.contains(&KeyCode::AltLeft)
                        || ui.keys.contains(&KeyCode::AltRight));
                let key = if ui.ime_composing
                    && !shortcut
                    && (e.text.is_some()
                        || matches!(&e.logical_key, Key::Character(_) | Key::Dead(_)))
                {
                    String::new()
                } else {
                    match &e.logical_key {
                        Key::Space => " ".to_owned(),
                        Key::Character(value) => e
                            .text
                            .as_ref()
                            .filter(|s| !shortcut && !s.is_empty())
                            .unwrap_or(value)
                            .to_string(),
                        Key::Unidentified(_) => "Unidentified".to_owned(),
                        Key::Dead(Some(ch)) => ch.to_string(),
                        Key::Dead(None) => String::new(),
                        key => format!("{key:?}"),
                    }
                };
                let active = |a, b| ui.keys.contains(&a) || ui.keys.contains(&b);
                let event = KeyboardEvent {
                    key,
                    code: format!("{:?}", e.key_code),
                    key_code: 0,
                    repeat: e.repeat,
                    shift_key: active(KeyCode::ShiftLeft, KeyCode::ShiftRight),
                    ctrl_key: active(KeyCode::ControlLeft, KeyCode::ControlRight),
                    alt_key: active(KeyCode::AltLeft, KeyCode::AltRight),
                    meta_key: active(KeyCode::SuperLeft, KeyCode::SuperRight),
                };
                if pressed {
                    ui.last_input = ui.instance.dispatch_key_down(event).unwrap_or_default();
                } else {
                    ui.last_input = ui.instance.dispatch_key_up(event).unwrap_or_default();
                }
            }
            WindowEvent::Ime(Ime::Enabled {
                window: event_window,
            }) if *event_window == window_id => {
                ui.ime_enabled = true;
            }
            WindowEvent::Ime(Ime::Preedit {
                window: event_window,
                value,
                cursor,
            }) if *event_window == window_id => {
                ui.ime_enabled = true;
                ui.ime_composing = !value.is_empty();
                ui.last_input = ui
                    .instance
                    .dispatch_text_input(TextInputEvent::Preedit {
                        text: value.clone(),
                        cursor: *cursor,
                    })
                    .unwrap_or_default();
            }
            WindowEvent::Ime(Ime::Commit {
                window: event_window,
                value,
            }) if *event_window == window_id => {
                ui.ime_enabled = true;
                ui.ime_composing = false;
                ui.last_input = ui
                    .instance
                    .dispatch_text_input(TextInputEvent::Commit(value.clone()))
                    .unwrap_or_default();
            }
            WindowEvent::Ime(Ime::Disabled {
                window: event_window,
            }) if *event_window == window_id => {
                ui.ime_enabled = false;
                if std::mem::replace(&mut ui.ime_composing, false) {
                    ui.last_input = ui
                        .instance
                        .dispatch_text_input(TextInputEvent::Cancel)
                        .unwrap_or_default();
                }
            }
            WindowEvent::WindowFocused(e) if e.window == window_id && !e.focused => {
                ui.focused = false;
                ui.cursor = (-1.0, -1.0);
                ui.keys.clear();
                ui.last_input = ui.instance.cancel_pointers().unwrap_or_default();
                #[cfg(feature = "bevy-world")]
                if let Some(registry) = world_registry.as_mut()
                    && let Ok(result) = registry.cancel_all_pointers()
                {
                    ui.last_input = ui.last_input.merge(result);
                }
                if std::mem::replace(&mut ui.ime_composing, false) {
                    let cancel = ui
                        .instance
                        .dispatch_text_input(TextInputEvent::Cancel)
                        .unwrap_or_default();
                    ui.last_input = ui.last_input.merge(cancel);
                }
                ui.ime_enabled = false;
                let blur = ui.instance.blur().unwrap_or_default();
                ui.last_input = ui.last_input.merge(blur);
            }
            _ => continue,
        }
        if !matches!(event, WindowEvent::Ime(_)) {
            sync_ime_window(&mut ui, &mut window, rect);
        }
        input_results.write(SoliteInput(ui.last_input));
    }
}

#[cfg(feature = "bevy-world")]
fn forward_world_pointer(
    registry: &mut Option<NonSendMut<SoliteWorldRegistry>>,
    raycast: &mut Option<MeshRayCast>,
    cameras: &Query<(Entity, &Camera, &GlobalTransform, &VisibleEntities), With<SoliteWorldCamera>>,
    event: crate::PointerEvent,
    captured_only: bool,
) -> Option<SoliteWorldInput> {
    let registry = registry.as_mut()?;
    let registry: &mut SoliteWorldRegistry = &mut **registry;
    let raycast = raycast.as_mut()?;
    if captured_only {
        let existing = if matches!(
            event.phase,
            crate::PointerPhase::Up | crate::PointerPhase::Cancel
        ) {
            registry.has_pointer_target(event.id)
        } else {
            registry.has_pointer_capture(event.id)
        };
        if !existing {
            return None;
        }
    }
    let requested = if captured_only {
        registry.pointer_camera(event.id)
    } else {
        None
    };
    let Some((camera, ray)) =
        bevy_world::camera_ray(cameras, Vec2::new(event.x, event.y), requested)
    else {
        return registry.cancel_pointer(event.id).ok().flatten();
    };
    bevy_world::cast_and_route(registry, raycast, ray, event, Some(camera), cameras)
        .ok()
        .flatten()
}

#[cfg(feature = "bevy-world")]
fn forward_world_wheel(
    registry: &mut Option<NonSendMut<SoliteWorldRegistry>>,
    raycast: &mut Option<MeshRayCast>,
    cameras: &Query<(Entity, &Camera, &GlobalTransform, &VisibleEntities), With<SoliteWorldCamera>>,
    position: Vec2,
    delta_x: f32,
    delta_y: f32,
    captured_only: bool,
) -> Option<SoliteWorldInput> {
    let registry = registry.as_mut()?;
    let registry: &mut SoliteWorldRegistry = &mut **registry;
    let raycast = raycast.as_mut()?;
    let active = registry.has_pointer_capture(crate::PointerEvent::MOUSE_ID);
    if captured_only && !active {
        return None;
    }
    let requested = if active {
        registry.pointer_camera(crate::PointerEvent::MOUSE_ID)
    } else {
        None
    };
    let (camera, ray) = bevy_world::camera_ray(cameras, position, requested)?;
    let ray = bevy_world::bevy_ray(ray)?;
    let hit = bevy_world::cast_visible_hit(raycast, ray, Some(camera), cameras)
        .filter(|(id, _)| registry.accepts_camera(*id, Some(camera)));
    if !active && hit.is_none() {
        return None;
    }
    registry
        .dispatch_wheel(ray, hit, crate::PointerEvent::MOUSE_ID, delta_x, delta_y)
        .ok()
        .flatten()
}

fn sync_ime_window(ui: &mut SoliteUi, window: &mut Window, rect: OverlayRect) {
    let state = if ui.focused {
        ui.instance.text_input_state().ok().flatten()
    } else {
        None
    };
    ui.ime_enabled = state.is_some();
    window.ime_enabled = ui.ime_enabled;
    if let Some(state) = state {
        window.ime_position =
            Vec2::new(rect.x as f32 + state.caret.x, rect.y as f32 + state.caret.y);
    } else if std::mem::replace(&mut ui.ime_composing, false) {
        ui.last_input = ui
            .instance
            .dispatch_text_input(TextInputEvent::Cancel)
            .unwrap_or_default();
    }
}

fn composite(
    view: ViewQuery<(&ViewTarget, Option<&ResolvedCompositingSpace>), With<SoliteCamera>>,
    draw: Res<OverlayDraw>,
    mut pipelines: Local<
        std::collections::HashMap<
            (bevy::render::render_resource::TextureFormat, BlitColorSpace),
            BlitContext,
        >,
    >,
    mut ctx: RenderContext,
) {
    let Some(draw) = draw.0.as_ref() else {
        return;
    };
    let (target, resolved_space) = view.into_inner();
    let color_space = match ResolvedCompositingSpace::space(resolved_space) {
        Some(CompositingSpace::Srgb) => BlitColorSpace::Srgb,
        Some(CompositingSpace::Oklab) => BlitColorSpace::Oklab,
        _ => BlitColorSpace::Linear,
    };
    let device = ctx.render_device().wgpu_device().clone();
    let pipeline = pipelines
        .entry((target.main_texture_format(), color_space))
        .or_insert_with(|| {
            BlitContext::for_color_space(&device, target.main_texture_format(), color_space)
        });
    let attachment = target.get_unsampled_color_attachment();
    pipeline.encode_blit_to_view(
        &device,
        ctx.command_encoder(),
        attachment.view,
        target.main_texture().width(),
        target.main_texture().height(),
        std::slice::from_ref(draw),
        attachment.ops.load,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        input::{keyboard::KeyboardInput, mouse::MouseButtonInput, touch::TouchInput},
        window::CursorMoved,
    };

    #[derive(serde::Deserialize)]
    #[serde(tag = "name", content = "payload", rename_all = "camelCase")]
    enum OverlayEvent {
        Clicked,
        Key { key: String },
    }

    impl crate::FromUiEvent for OverlayEvent {}

    #[derive(Resource, Default)]
    struct ObservedInput {
        focused: bool,
        clicks: usize,
    }

    fn observe_input(
        ui: NonSend<SoliteUi>,
        mut events: MessageReader<SoliteEvent>,
        mut observed: ResMut<ObservedInput>,
    ) {
        observed.focused = ui.has_focus();
        observed.clicks += events
            .read()
            .filter(|event| matches!(event.0.decode(), Ok(OverlayEvent::Clicked)))
            .count();
    }

    #[test]
    fn overlay_forwards_input_and_repaints_after_scale_change() {
        let gpu = pollster::block_on(crate::gpu::GpuContext::headless()).expect("headless GPU");
        let files = vec![
            VirtualSourceFile {
                path: "index.js".into(),
                source: r#"
                    import { createEventBridge } from "solite-runtime";
                    import { click } from "./handler.js";
                    const events = createEventBridge();
                    function App() {
                        const button = __sol_createElement("button");
                        __sol_setProperty(button, "onClick", click);
                        __sol_setProperty(button, "onKeyDown", (event) => events.emit({ name: "key", payload: { key: event.key } }));
                        return button;
                    }
                    export default App;
                "#
                .into(),
            },
            VirtualSourceFile {
                path: "handler.js".into(),
                source: r#"
                    import { createEventBridge } from "solite-runtime";
                    const events = createEventBridge();
                    export function click() { events.emit({ name: "clicked" }); }
                "#.into(),
            },
        ];
        let settings = SolitePlugin::from_virtual_files(files)
            .with_stylesheet("button { width: 100px; height: 40px; background: red; }")
            .with_rect(OverlayRect {
                x: 10,
                y: 20,
                width: 120,
                height: 60,
            });
        let mut app = App::new();
        install_window_cursor(&mut app);
        app.add_message::<WindowEvent>()
            .add_message::<SoliteEvent>()
            .add_message::<SoliteInput>()
            .insert_resource(OverlaySettings(settings))
            .insert_resource(RenderDevice::new((*gpu.device).clone()))
            .insert_resource(RenderQueue::new((*gpu.queue).clone()))
            .init_resource::<ObservedInput>()
            .add_systems(PreStartup, mount)
            .add_systems(Startup, |_: NonSend<SoliteUi>| {})
            .add_systems(PreUpdate, (forward_input, publish_overlay_events).chain())
            .add_systems(Update, observe_input)
            .add_systems(PostUpdate, (update_ui, publish_overlay_events).chain());
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.update();
        let mut draw = OverlayDraw::default();
        render_pending(&mut app.world_mut().non_send_mut::<SoliteUi>(), &mut draw);
        assert!(draw.0.is_some());
        assert_eq!(
            app.world()
                .non_send::<SoliteUi>()
                .instance
                .texture()
                .width(),
            120
        );
        app.world_mut()
            .write_message(WindowEvent::CursorMoved(CursorMoved {
                window,
                position: Vec2::new(30.0, 30.0),
                delta: None,
            }));
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut()
                .write_message(WindowEvent::MouseButtonInput(MouseButtonInput {
                    button: BevyMouseButton::Left,
                    state,
                    window,
                }));
        }
        app.update();
        assert_eq!(
            app.world().get::<BevyCursorIcon>(window),
            Some(&BevyCursorIcon::System(SystemCursorIcon::Pointer))
        );
        render_pending(&mut app.world_mut().non_send_mut::<SoliteUi>(), &mut draw);
        let events = app
            .world()
            .resource::<bevy::ecs::message::Messages<SoliteEvent>>();
        let mut cursor = events.get_cursor();
        assert!(
            cursor
                .read(events)
                .any(|event| matches!(event.0.decode(), Ok(OverlayEvent::Clicked)))
        );
        assert!(app.world().non_send::<SoliteUi>().has_focus());
        let observed = app.world().resource::<ObservedInput>();
        assert!(observed.focused);
        assert_eq!(observed.clicks, 1);
        app.world_mut()
            .write_message(WindowEvent::KeyboardInput(KeyboardInput {
                key_code: KeyCode::KeyA,
                logical_key: Key::Character("a".into()),
                state: ButtonState::Pressed,
                text: Some("a".into()),
                repeat: false,
                window,
            }));
        app.update();
        let events = app
            .world()
            .resource::<bevy::ecs::message::Messages<SoliteEvent>>();
        let mut cursor = events.get_cursor();
        assert!(cursor.read(events).any(|event| matches!(
            event.0.decode(),
            Ok(OverlayEvent::Key { key }) if key == "a"
        )));
        let mut cursor = events.get_cursor_current();
        for phase in [BevyTouchPhase::Started, BevyTouchPhase::Ended] {
            app.world_mut()
                .write_message(WindowEvent::TouchInput(TouchInput {
                    phase,
                    position: Vec2::new(30.0, 30.0),
                    window,
                    force: None,
                    id: 7,
                }));
        }
        app.update();
        let events = app
            .world()
            .resource::<bevy::ecs::message::Messages<SoliteEvent>>();
        assert!(
            cursor
                .read(events)
                .any(|event| matches!(event.0.decode(), Ok(OverlayEvent::Clicked)))
        );
        app.world_mut()
            .entity_mut(window)
            .get_mut::<Window>()
            .unwrap()
            .resolution
            .set_scale_factor_override(Some(2.0));
        app.update();
        assert_eq!(
            app.world()
                .non_send::<SoliteUi>()
                .instance
                .texture()
                .width(),
            240
        );
    }
}
