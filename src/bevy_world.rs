//! Bevy world-space Solite surfaces.
//!
//! Attach [`SoliteWorldUi`] to an entity to own an instance, and attach
//! [`SoliteWorldSurface`] to one or more mesh entities that display that UI.
//! The instance and its target image are shared; each mesh keeps an independent
//! surface identity and pointer capture state.

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::{
    asset::{AssetId, Assets, Handle},
    camera::{Camera, visibility::VisibleEntities},
    ecs::system::SystemParam,
    image::{Image, ImageSampler},
    input::{
        ButtonState,
        mouse::{MouseButton as BevyMouseButton, MouseScrollUnit},
        touch::TouchPhase as BevyTouchPhase,
    },
    math::{Dir3, Vec2, Vec3},
    mesh::Mesh3d,
    pbr::{MeshMaterial3d, StandardMaterial},
    picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings},
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
    window::{PrimaryWindow, WindowEvent},
};
use tokio::sync::mpsc;

use crate::{
    Event, InputError, InputResult, InstanceConfig, NavigationAction, PointerButtons, PointerEvent,
    PointerId, PointerKind, PointerPhase, StateHandle, VirtualSourceFile,
    gpu::{BlitColorSpace, BlitContext, BlitDraw},
    instance::InstanceCore,
    world::{Quad, Ray, UvTransform, Vec3 as WorldVec3},
};
use bevy::{asset::RenderAssetUsages, math::Affine2, shape::Ray3d};

/// Marks a camera as eligible to produce world-space UI rays.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct SoliteWorldCamera;

/// Component-local source used by a world UI instance.
#[derive(Clone, Debug)]
enum WorldSource {
    Module(String),
    Files(Vec<VirtualSourceFile>),
}

fn same_source(a: &WorldSource, b: &WorldSource) -> bool {
    match (a, b) {
        (WorldSource::Module(a), WorldSource::Module(b)) => a == b,
        (WorldSource::Files(a), WorldSource::Files(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| a.path == b.path && a.source == b.source)
        }
        _ => false,
    }
}

/// Owns one Solite UI instance. Put it on a stable entity and reference that
/// entity from one or more [`SoliteWorldSurface`] components.
#[derive(Component, Clone, Debug)]
pub struct SoliteWorldUi {
    source: WorldSource,
    stylesheets: Vec<String>,
    initial_state: Option<serde_json::Value>,
    pub scale_factor: f64,
    pub width: u32,
    pub height: u32,
}

impl SoliteWorldUi {
    /// Use a compiled Solite JavaScript module as the UI source.
    pub fn new(compiled_module: impl Into<String>) -> Self {
        Self {
            source: WorldSource::Module(compiled_module.into()),
            stylesheets: Vec::new(),
            initial_state: None,
            scale_factor: 1.0,
            width: 512,
            height: 512,
        }
    }

    /// Use a precompiled virtual module graph.
    pub fn from_virtual_files(files: Vec<VirtualSourceFile>) -> Self {
        Self {
            source: WorldSource::Files(files),
            stylesheets: Vec::new(),
            initial_state: None,
            scale_factor: 1.0,
            width: 512,
            height: 512,
        }
    }

    /// Compile TSX and use the resulting module.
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

    pub fn with_stylesheet(mut self, stylesheet: impl Into<String>) -> Self {
        self.stylesheets.push(stylesheet.into());
        self
    }

    pub fn with_initial_state(mut self, state: serde_json::Value) -> Self {
        self.initial_state = Some(state);
        self
    }

    pub fn with_scale_factor(mut self, scale_factor: f64) -> Self {
        self.scale_factor = scale_factor.max(0.01);
        self
    }

    /// Set the viewport in logical pixels. The scale factor controls texture resolution.
    pub fn with_resolution(mut self, width: u32, height: u32) -> Self {
        self.width = width.max(1);
        self.height = height.max(1);
        self
    }
}

/// A 3D mesh carrying a world UI image.
///
/// `local_quad` describes the same plane as the mesh in its local coordinates;
/// its corners are top-left, top-right, bottom-right, bottom-left. UVs returned
/// by Bevy's mesh raycaster are used for ordinary hits. `local_quad` projects
/// captured pointers when the ray leaves the mesh.
#[derive(Component, Clone, Debug)]
pub struct SoliteWorldSurface {
    pub ui: Entity,
    /// Physical surface resolution in pixels.
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub uv_transform: UvTransform,
    pub local_quad: Quad,
    pub enabled: bool,
    pub camera: Option<Entity>,
}

impl SoliteWorldSurface {
    pub fn new(ui: Entity, width: u32, height: u32) -> Self {
        Self {
            ui,
            width: width.max(1),
            height: height.max(1),
            scale_factor: 1.0,
            uv_transform: UvTransform::IDENTITY,
            local_quad: Quad::xy(WorldVec3::default(), 1.0, 1.0),
            enabled: true,
            camera: None,
        }
    }

    pub fn with_uv_transform(mut self, transform: UvTransform) -> Self {
        self.uv_transform = transform;
        self
    }

    pub fn with_quad(mut self, local_quad: Quad) -> Self {
        self.local_quad = local_quad;
        self
    }

    pub fn on_camera(mut self, camera: Entity) -> Self {
        self.camera = Some(camera);
        self
    }

    pub fn with_scale_factor(mut self, scale_factor: f64) -> Self {
        self.scale_factor = scale_factor.max(0.01);
        self
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
}

fn logical_point_from_uv(
    uv_transform: UvTransform,
    logical_width: f32,
    logical_height: f32,
    uv: [f32; 2],
) -> (f32, f32) {
    let uv = uv_transform.map(uv[0], uv[1]);
    (uv[0] * logical_width, uv[1] * logical_height)
}

fn transform_quad(transform: &GlobalTransform, quad: Quad) -> Quad {
    Quad::new(quad.corners.map(|v| {
        let p = transform.transform_point(Vec3::new(v.x, v.y, v.z));
        WorldVec3::new(p.x, p.y, p.z)
    }))
}

/// Event emitted by a world UI. For input events, `surface` identifies the
/// originating mesh. Events without a mesh origin use `Entity::PLACEHOLDER`.
#[derive(Message, Clone, Debug)]
pub struct SoliteWorldEvent {
    pub ui: Entity,
    pub surface: Entity,
    pub event: Event,
}

/// Consumption and scheduling result from a world-surface input event.
#[derive(Message, Clone, Copy, Debug)]
pub struct SoliteWorldInput {
    pub ui: Entity,
    pub surface: Entity,
    pub result: InputResult,
}

/// Host-supplied ray input. Use this for controllers, VR pointers, or custom
/// input sources; mouse and touch rays are routed automatically from marked
/// cameras.
#[derive(Message, Clone, Copy, Debug)]
pub struct SoliteWorldRayInput {
    pub ray: Ray,
    pub event: PointerEvent,
    pub camera: Option<Entity>,
}

/// Host-supplied navigation action for a particular world UI entity.
#[derive(Message, Clone, Copy, Debug)]
pub struct SoliteWorldNavigationInput {
    pub ui: Entity,
    pub action: NavigationAction,
}

/// Image handle created and updated by the world integration.
#[derive(Component, Clone, Debug)]
pub struct SoliteWorldTexture(pub Handle<Image>);

struct WorldUiInstance {
    instance: InstanceCore,
    events: mpsc::UnboundedReceiver<Event>,
    texture: Handle<Image>,
    physical_size: (u32, u32),
    needs_paint: bool,
    source: WorldSource,
    stylesheets: Vec<String>,
    initial_state: Option<serde_json::Value>,
}

#[derive(Clone, Copy)]
struct ActivePointer {
    surface: Entity,
    last_x: f32,
    last_y: f32,
    kind: PointerKind,
    button: Option<crate::MouseButton>,
    camera: Option<Entity>,
    captured: bool,
}

#[derive(Clone, Copy)]
struct SurfaceSnapshot {
    ui: Entity,
    quad: Quad,
    uv_transform: UvTransform,
    width: f32,
    height: f32,
    enabled: bool,
    camera: Option<Entity>,
}

#[derive(Clone)]
struct SurfaceMaterial {
    material: Handle<StandardMaterial>,
    image: AssetId<Image>,
    previous: Option<Handle<StandardMaterial>>,
    uv_transform: UvTransform,
    ui: Entity,
}

/// Main-world registry of non-send Solite instances and independent mesh
/// surfaces. Access it through `World::get_non_send::<SoliteWorldRegistry>()`.
pub struct SoliteWorldRegistry {
    uis: HashMap<Entity, WorldUiInstance>,
    surfaces: HashMap<Entity, SurfaceSnapshot>,
    materials: HashMap<Entity, SurfaceMaterial>,
    pointers: HashMap<PointerId, ActivePointer>,
    hovered: HashMap<PointerId, Vec<(Entity, Entity, PointerEvent)>>,
    pending_events: Vec<SoliteWorldEvent>,
}

impl Default for SoliteWorldRegistry {
    fn default() -> Self {
        Self {
            uis: HashMap::new(),
            surfaces: HashMap::new(),
            materials: HashMap::new(),
            pointers: HashMap::new(),
            hovered: HashMap::new(),
            pending_events: Vec::new(),
        }
    }
}

impl SoliteWorldRegistry {
    pub(crate) fn cursor_icon(&mut self) -> Option<crate::CursorIcon> {
        let &(_, ui, _) = self.hovered.get(&PointerEvent::MOUSE_ID)?.first()?;
        self.uis.get_mut(&ui)?.instance.cursor_icon().ok().flatten()
    }

    pub(crate) fn clear_mouse_hover(&mut self) -> Result<(), InputError> {
        self.update_hover(PointerEvent::MOUSE_ID, Vec::new())
    }

    pub fn state(&self, ui: Entity) -> Option<StateHandle> {
        self.uis.get(&ui).map(|entry| entry.instance.state())
    }

    pub fn contains_ui(&self, ui: Entity) -> bool {
        self.uis.contains_key(&ui)
    }

    pub fn has_pointer_capture(&self, pointer: PointerId) -> bool {
        self.pointers.get(&pointer).is_some_and(|active| {
            self.uis
                .get(
                    &self
                        .surfaces
                        .get(&active.surface)
                        .map_or(Entity::PLACEHOLDER, |s| s.ui),
                )
                .is_some_and(|ui| ui.instance.has_pointer_capture(pointer))
        })
    }

    pub fn has_pointer_target(&self, pointer: PointerId) -> bool {
        self.pointers.contains_key(&pointer)
    }

    pub(crate) fn accepts_camera(&self, surface: Entity, camera: Option<Entity>) -> bool {
        self.surfaces
            .get(&surface)
            .is_some_and(|s| s.enabled && s.camera.is_none_or(|id| Some(id) == camera))
    }

    pub fn pointer_camera(&self, pointer: PointerId) -> Option<Entity> {
        self.pointers.get(&pointer).and_then(|active| active.camera)
    }

    // A ray miss has no new target to receive motion. Explicitly end the
    // previous hover so :hover and pointerleave reflect the visible hit set.
    fn update_hover(
        &mut self,
        pointer: PointerId,
        next: Vec<(Entity, Entity, PointerEvent)>,
    ) -> Result<(), InputError> {
        if let Some(old) = self.hovered.remove(&pointer) {
            for (surface, ui_id, mut event) in old {
                if next.iter().any(|(_, id, _)| *id == ui_id)
                    || self
                        .pointers
                        .get(&pointer)
                        .is_some_and(|p| p.surface == surface)
                {
                    continue;
                }
                if let Some(ui) = self.uis.get_mut(&ui_id) {
                    event.phase = PointerPhase::Cancel;
                    event.buttons = PointerButtons::default();
                    ui.needs_paint |= ui.instance.dispatch_pointer(event)?.needs_paint;
                    self.collect_events(ui_id, Some(surface));
                }
            }
        }
        if !next.is_empty() {
            self.hovered.insert(pointer, next);
        }
        Ok(())
    }

    /// Cancel all active world pointers, such as when the primary window loses focus.
    pub fn cancel_all_pointers(&mut self) -> Result<InputResult, InputError> {
        for pointer in self.hovered.keys().copied().collect::<Vec<_>>() {
            self.update_hover(pointer, Vec::new())?;
        }
        let pointers: Vec<_> = self.pointers.keys().copied().collect();
        let mut result = InputResult::default();
        for pointer in pointers {
            if let Some(active) = self.pointers.get(&pointer).copied() {
                result = result.merge(self.cancel_surface_pointer(pointer, active)?);
            }
        }
        Ok(result)
    }

    pub fn cancel_pointer(
        &mut self,
        pointer: PointerId,
    ) -> Result<Option<SoliteWorldInput>, InputError> {
        self.update_hover(pointer, Vec::new())?;
        let Some(active) = self.pointers.get(&pointer).copied() else {
            return Ok(None);
        };
        let Some(surface) = self.surfaces.get(&active.surface).copied() else {
            self.pointers.remove(&pointer);
            return Ok(None);
        };
        let result = self.cancel_surface_pointer(pointer, active)?;
        Ok(Some(SoliteWorldInput {
            ui: surface.ui,
            surface: active.surface,
            result,
        }))
    }

    fn cancel_surface_pointer(
        &mut self,
        pointer: PointerId,
        active: ActivePointer,
    ) -> Result<InputResult, InputError> {
        let mut result = InputResult::default();
        if let Some(snapshot) = self.surfaces.get(&active.surface).copied()
            && let Some(ui) = self.uis.get_mut(&snapshot.ui)
        {
            result = ui.instance.dispatch_pointer(PointerEvent {
                id: pointer,
                kind: active.kind,
                phase: PointerPhase::Cancel,
                x: active.last_x,
                y: active.last_y,
                button: active.button,
                buttons: PointerButtons::default(),
                pressure: None,
            })?;
            ui.needs_paint |= result.needs_paint;
        }
        self.pointers.remove(&pointer);
        if let Some(snapshot) = self.surfaces.get(&active.surface).copied() {
            self.collect_events(snapshot.ui, Some(active.surface));
        }
        Ok(result)
    }

    /// Route a navigation action to a world UI instance.
    pub fn dispatch_navigation(
        &mut self,
        ui: Entity,
        action: NavigationAction,
    ) -> Result<InputResult, InputError> {
        let Some(entry) = self.uis.get_mut(&ui) else {
            return Ok(InputResult::default());
        };
        let result = entry.instance.dispatch_navigation(action)?;
        entry.needs_paint |= result.needs_paint;
        self.collect_events(ui, None);
        Ok(result)
    }

    pub fn dispatch_wheel(
        &mut self,
        ray: Ray,
        hit: Option<(Entity, [f32; 2])>,
        pointer: PointerId,
        delta_x: f32,
        delta_y: f32,
    ) -> Result<Option<SoliteWorldInput>, InputError> {
        let surface_id = self
            .pointers
            .get(&pointer)
            .map(|active| active.surface)
            .or_else(|| hit.map(|(surface, _)| surface));
        let Some(surface_id) = surface_id else {
            return Ok(None);
        };
        let Some(surface) = self.surfaces.get(&surface_id).copied() else {
            return Ok(None);
        };
        if !surface.enabled {
            return Ok(None);
        }
        let uv = if self.pointers.contains_key(&pointer) {
            surface
                .quad
                .project(ray)
                .map(|point| surface.uv_transform.map(point.u, point.v))
                .unwrap_or([0.0, 0.0])
        } else {
            hit.filter(|(_, uv)| uv.iter().all(|value| value.is_finite()))
                .map(|(_, uv)| surface.uv_transform.map(uv[0], uv[1]))
                .unwrap_or([0.0, 0.0])
        };
        let x = uv[0] * surface.width;
        let y = uv[1] * surface.height;
        let Some(ui) = self.uis.get_mut(&surface.ui) else {
            return Ok(None);
        };
        let result = ui.instance.dispatch_wheel(x, y, delta_x, delta_y)?;
        ui.needs_paint |= result.needs_paint;
        self.collect_events(surface.ui, Some(surface_id));
        Ok(Some(SoliteWorldInput {
            ui: surface.ui,
            surface: surface_id,
            result,
        }))
    }

    /// Route an externally supplied ray; native pointer capture stays bound to
    /// the original surface until up/cancel even if the ray crosses another mesh.
    pub fn dispatch_ray(
        &mut self,
        ray: Ray,
        event: PointerEvent,
        hit: Option<(Entity, [f32; 2])>,
        camera: Option<Entity>,
    ) -> Result<Option<SoliteWorldInput>, InputError> {
        let active = self.pointers.get(&event.id).copied();
        let hit = hit.filter(|(entity, uv)| {
            uv.iter().all(|n| n.is_finite())
                && self
                    .surfaces
                    .get(entity)
                    .is_some_and(|s| s.enabled && s.camera.is_none_or(|id| Some(id) == camera))
        });
        if active.is_some_and(|active| active.camera.is_some() && active.camera != camera) {
            return Ok(None);
        }
        let target = active.map(|a| a.surface).or_else(|| hit.map(|(id, _)| id));
        let Some(surface_id) = target else {
            return Ok(None);
        };
        let Some(surface) = self.surfaces.get(&surface_id).copied() else {
            self.pointers.remove(&event.id);
            return Ok(None);
        };
        if !surface.enabled {
            return self.cancel_pointer(event.id);
        }
        let map =
            |uv| logical_point_from_uv(surface.uv_transform, surface.width, surface.height, uv);
        let (x, y) = if let Some((_, uv)) = hit.filter(|(id, _)| *id == surface_id) {
            map(uv)
        } else if let Some(active) = active.filter(|a| a.captured) {
            // A drag can continue on the original plane, even behind another mesh.
            // A missed release must never activate the last hovered control.
            surface
                .quad
                .project(ray)
                .map(|p| map([p.u, p.v]))
                .filter(|_| event.phase != PointerPhase::Up)
                .unwrap_or_else(|| {
                    if event.phase == PointerPhase::Up {
                        (-1., -1.)
                    } else {
                        (active.last_x, active.last_y)
                    }
                })
        } else {
            return self.cancel_pointer(event.id);
        };
        let mut routed = event;
        (routed.x, routed.y) = (x, y);
        let Some(ui) = self.uis.get_mut(&surface.ui) else {
            return Ok(None);
        };
        let result = ui.instance.dispatch_pointer(routed)?;
        ui.needs_paint |= result.needs_paint;
        if event.phase == PointerPhase::Down {
            self.pointers.insert(
                event.id,
                ActivePointer {
                    surface: surface_id,
                    last_x: routed.x,
                    last_y: routed.y,
                    kind: event.kind,
                    button: event.button,
                    camera,
                    captured: ui.instance.has_pointer_capture(event.id),
                },
            );
        } else if let Some(active) = self.pointers.get_mut(&event.id) {
            active.last_x = routed.x;
            active.last_y = routed.y;
            active.captured = ui.instance.has_pointer_capture(event.id);
        }
        let mut result = result;
        let has_capture = ui.instance.has_pointer_capture(event.id);
        self.collect_events(surface.ui, Some(surface_id));
        if has_capture || active.is_some_and(|a| a.captured) {
            result.consumed = true;
        }
        let output = SoliteWorldInput {
            ui: surface.ui,
            surface: surface_id,
            result,
        };
        if matches!(event.phase, PointerPhase::Up | PointerPhase::Cancel) {
            self.pointers.remove(&event.id);
        }
        Ok(Some(output))
    }

    fn cancel_surface(&mut self, surface: Entity) -> Result<InputResult, InputError> {
        let hovered: Vec<_> = self
            .hovered
            .iter()
            .filter_map(|(&id, hits)| hits.iter().any(|(s, _, _)| *s == surface).then_some(id))
            .collect();
        for id in hovered {
            self.update_hover(id, Vec::new())?;
        }
        let mut result = InputResult::default();
        let pointers: Vec<_> = self
            .pointers
            .iter()
            .filter_map(|(&id, &p)| (p.surface == surface).then_some((id, p)))
            .collect();
        for (id, p) in pointers {
            result = result.merge(self.cancel_surface_pointer(id, p)?);
        }
        Ok(result)
    }

    fn collect_events(&mut self, ui_id: Entity, surface: Option<Entity>) {
        let Some(ui) = self.uis.get_mut(&ui_id) else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = ui.events.try_recv() {
            events.push(event);
        }
        if let Some(surface) = surface {
            self.pending_events
                .extend(events.into_iter().map(|event| SoliteWorldEvent {
                    ui: ui_id,
                    surface,
                    event,
                }));
            return;
        }
        // Timer, state and navigation events belong to the UI, even if mirrored.
        self.pending_events
            .extend(events.into_iter().map(|event| SoliteWorldEvent {
                ui: ui_id,
                surface: Entity::PLACEHOLDER,
                event,
            }));
    }
}

#[derive(Resource, Default)]
struct WorldCopies {
    pending: HashMap<AssetId<Image>, WorldCopy>,
    live: HashSet<AssetId<Image>>,
}

struct WorldCopy {
    image: AssetId<Image>,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

/// Enables world-space Solite UI. Requires Bevy's `RenderPlugin` and
/// `PbrPlugin`; add it after `DefaultPlugins`.
#[derive(Default)]
pub struct SoliteWorldPlugin;

impl Plugin for SoliteWorldPlugin {
    fn build(&self, app: &mut App) {
        crate::bevy::install_window_cursor(app);
        #[cfg(feature = "gamepad")]
        crate::bevy::install_gamepads(app);
        app.add_message::<SoliteWorldEvent>()
            .add_message::<SoliteWorldInput>()
            .add_message::<SoliteWorldRayInput>()
            .add_message::<SoliteWorldNavigationInput>()
            .add_systems(PreStartup, initialize_registry)
            .add_systems(PreUpdate, route_world_input)
            .add_systems(
                PreUpdate,
                publish_world_events
                    .after(route_world_input)
                    .after_weak(crate::bevy::forward_input),
            )
            .add_systems(
                PostUpdate,
                (sync_world_surfaces, update_world_ui, publish_world_events)
                    .chain()
                    .after(TransformSystems::Propagate),
            );
        let render_app = app
            .get_sub_app_mut(RenderApp)
            .expect("SoliteWorldPlugin requires Bevy's RenderPlugin");
        render_app
            .init_resource::<WorldCopies>()
            .add_systems(ExtractSchedule, extract_world_ui)
            .add_systems(
                Render,
                copy_world_textures
                    .after(RenderSystems::PrepareAssets)
                    .before(RenderSystems::Render),
            );
    }
}

fn initialize_registry(world: &mut World) {
    world.insert_non_send(SoliteWorldRegistry::default());
}

fn create_target_image(images: &mut Assets<Image>, width: u32, height: u32) -> Handle<Image> {
    let mut image = Image::new_target_texture(
        width.max(1),
        height.max(1),
        wgpu::TextureFormat::Rgba8UnormSrgb,
        None,
    );
    image.data = None;
    let texture = &mut image.texture_descriptor;
    texture.mip_level_count = texture.size.max_mips(texture.dimension);
    image.sampler = ImageSampler::linear();
    image.copy_on_resize = false;
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    images.add(image)
}

fn release_surface_material(world: &mut World, surface: Entity, material: SurfaceMaterial) {
    if let Some(mut materials) = world.get_resource_mut::<Assets<StandardMaterial>>() {
        materials.remove(material.material.id());
    }
    if let Ok(mut entity) = world.get_entity_mut(surface) {
        if let Some(previous) = material.previous {
            entity.insert(MeshMaterial3d(previous));
        } else {
            entity.remove::<MeshMaterial3d<StandardMaterial>>();
        }
        entity.remove::<SoliteWorldTexture>();
    }
}

fn sync_world_surfaces(world: &mut World) {
    let mut ui_query = world.query_filtered::<Entity, With<SoliteWorldUi>>();
    let ui_entities: HashSet<_> = ui_query.iter(world).collect();
    let mut surface_query = world.query::<(Entity, &SoliteWorldSurface, &GlobalTransform)>();
    let surface_specs: Vec<_> = surface_query
        .iter(world)
        .map(|(entity, surface, transform)| (entity, surface.clone(), *transform))
        .collect();

    let device = Arc::new(world.resource::<RenderDevice>().wgpu_device().clone());
    let queue = Arc::new((**world.resource::<RenderQueue>()).clone());
    let mut registry = world
        .remove_non_send::<SoliteWorldRegistry>()
        .unwrap_or_default();
    let stale_uis: Vec<_> = registry
        .uis
        .keys()
        .copied()
        .filter(|e| !ui_entities.contains(e))
        .collect();
    for entity in stale_uis {
        let dependent: Vec<_> = registry
            .surfaces
            .iter()
            .filter_map(|(surface, snapshot)| (snapshot.ui == entity).then_some(*surface))
            .collect();
        for surface in dependent {
            let _ = registry.cancel_surface(surface);
            registry.surfaces.remove(&surface);
            if let Some(material) = registry.materials.remove(&surface) {
                release_surface_material(world, surface, material);
            }
        }
        if let Some(ui) = registry.uis.remove(&entity)
            && let Some(mut images) = world.get_resource_mut::<Assets<Image>>()
        {
            images.remove(ui.texture.id());
        }
    }

    for entity in ui_entities {
        let spec = world.get::<SoliteWorldUi>(entity).unwrap();
        if let Some(entry) = registry.uis.get_mut(&entity)
            && same_source(&entry.source, &spec.source)
            && entry.stylesheets == spec.stylesheets
            && entry.initial_state == spec.initial_state
        {
            let viewport = entry.instance.viewport_environment();
            if (
                viewport.logical_width,
                viewport.logical_height,
                viewport.scale_factor,
            ) != (spec.width, spec.height, spec.scale_factor)
            {
                entry
                    .instance
                    .resize_with_scale_factor(spec.width, spec.height, spec.scale_factor);
                let (width, height) = entry.instance.viewport_environment().physical_size();
                if (width, height) != entry.physical_size {
                    let mut images = world.resource_mut::<Assets<Image>>();
                    images.remove(entry.texture.id());
                    entry.texture = create_target_image(&mut images, width, height);
                    entry.physical_size = (width, height);
                }
                entry.needs_paint = true;
            }
            continue;
        }
        let spec = spec.clone();
        if registry.uis.contains_key(&entity) {
            let dependent: Vec<_> = registry
                .surfaces
                .iter()
                .filter_map(|(surface, snapshot)| (snapshot.ui == entity).then_some(*surface))
                .collect();
            for surface in dependent {
                let _ = registry.cancel_surface(surface);
            }
        }
        if let Some(ui) = registry.uis.remove(&entity)
            && let Some(mut images) = world.get_resource_mut::<Assets<Image>>()
        {
            images.remove(ui.texture.id());
        }
        let physical_width = (spec.width as f64 * spec.scale_factor).round().max(1.0) as u32;
        let physical_height = (spec.height as f64 * spec.scale_factor).round().max(1.0) as u32;
        let mounted = {
            let mut images = world.resource_mut::<Assets<Image>>();

            let mut config = InstanceConfig::new(
                Arc::clone(&device),
                Arc::clone(&queue),
                spec.width,
                spec.height,
            )
            .with_scale_factor(spec.scale_factor);
            config.stylesheets = spec.stylesheets.clone();
            config.initial_state = spec.initial_state.clone();
            let result = match spec.source.clone() {
                WorldSource::Module(module) => InstanceCore::new_inner(config, &module),
                WorldSource::Files(files) => {
                    InstanceCore::new_from_virtual_files_inner(config, files)
                }
            };
            result.map(|(instance, events)| {
                (
                    instance,
                    events,
                    create_target_image(&mut images, physical_width, physical_height),
                )
            })
        };
        match mounted {
            Ok((instance, events, texture)) => {
                registry.uis.insert(
                    entity,
                    WorldUiInstance {
                        instance,
                        events,
                        texture,
                        physical_size: (physical_width, physical_height),
                        needs_paint: true,
                        source: spec.source,
                        stylesheets: spec.stylesheets,
                        initial_state: spec.initial_state,
                    },
                );
            }
            Err(error) => eprintln!("failed to mount world UI for {entity:?}: {error}"),
        }
    }

    let valid_surfaces: HashSet<_> = surface_specs.iter().map(|(entity, _, _)| *entity).collect();
    let stale_surfaces: Vec<_> = registry
        .surfaces
        .keys()
        .copied()
        .filter(|e| !valid_surfaces.contains(e))
        .collect();
    for surface in stale_surfaces {
        let _ = registry.cancel_surface(surface);
        registry.surfaces.remove(&surface);
        if let Some(material) = registry.materials.remove(&surface) {
            release_surface_material(world, surface, material);
        }
    }

    for (surface_entity, surface, transform) in surface_specs {
        if registry.surfaces.get(&surface_entity).is_some_and(|old| {
            old.ui != surface.ui
                || old.camera != surface.camera
                || (old.enabled && !surface.enabled)
        }) {
            let _ = registry.cancel_surface(surface_entity);
        }
        let Some(image_handle) = registry.uis.get(&surface.ui).map(|ui| ui.texture.clone()) else {
            let _ = registry.cancel_surface(surface_entity);
            registry.surfaces.remove(&surface_entity);
            if let Some(material) = registry.materials.remove(&surface_entity) {
                release_surface_material(world, surface_entity, material);
            }
            continue;
        };
        let quad = transform_quad(&transform, surface.local_quad);
        registry.surfaces.insert(
            surface_entity,
            SurfaceSnapshot {
                ui: surface.ui,
                quad,
                uv_transform: surface.uv_transform,
                width: surface.width as f32 / surface.scale_factor as f32,
                height: surface.height as f32 / surface.scale_factor as f32,
                enabled: surface.enabled,
                camera: surface.camera,
            },
        );
        let needs_material = registry.materials.get(&surface_entity).is_none_or(|m| {
            m.ui != surface.ui
                || m.image != image_handle.id()
                || m.uv_transform != surface.uv_transform
        });
        if needs_material {
            let previous = if let Some(old) = registry.materials.remove(&surface_entity) {
                if let Some(mut materials) = world.get_resource_mut::<Assets<StandardMaterial>>() {
                    materials.remove(old.material.id());
                }
                old.previous
            } else {
                world
                    .get::<MeshMaterial3d<StandardMaterial>>(surface_entity)
                    .map(|material| material.0.clone())
            };
            let uv_transform = Affine2::from_cols(
                Vec2::new(
                    surface.uv_transform.u_axis[0],
                    surface.uv_transform.u_axis[1],
                ),
                Vec2::new(
                    surface.uv_transform.v_axis[0],
                    surface.uv_transform.v_axis[1],
                ),
                Vec2::new(
                    surface.uv_transform.origin[0],
                    surface.uv_transform.origin[1],
                ),
            );
            let material_handle = {
                let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
                materials.add(StandardMaterial {
                    base_color_texture: Some(image_handle.clone()),
                    uv_transform,
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                })
            };
            if let Ok(mut entity) = world.get_entity_mut(surface_entity) {
                entity.insert((
                    MeshMaterial3d(material_handle.clone()),
                    SoliteWorldTexture(image_handle.clone()),
                ));
            }
            registry.materials.insert(
                surface_entity,
                SurfaceMaterial {
                    material: material_handle,
                    image: image_handle.id(),
                    previous,
                    uv_transform: surface.uv_transform,
                    ui: surface.ui,
                },
            );
        }
    }
    world.insert_non_send(registry);
}

fn update_world_ui(mut registry: NonSendMut<SoliteWorldRegistry>) {
    let ui_ids: Vec<_> = registry.uis.keys().copied().collect();
    for ui_id in ui_ids {
        if let Some(ui) = registry.uis.get_mut(&ui_id) {
            let tick = ui.instance.tick();
            ui.needs_paint |= tick.needs_paint;
        }
        registry.collect_events(ui_id, None);
    }
}

fn publish_world_events(
    mut registry: NonSendMut<SoliteWorldRegistry>,
    mut events: MessageWriter<SoliteWorldEvent>,
) {
    for event in registry.pending_events.drain(..) {
        events.write(event);
    }
}

fn extract_world_ui(
    _main_thread: bevy::ecs::system::NonSendMarker,
    mut main_world: ResMut<MainWorld>,
    mut copies: ResMut<WorldCopies>,
) {
    let Some(mut registry) = main_world.get_non_send_mut::<SoliteWorldRegistry>() else {
        copies.live.clear();
        copies.pending.clear();
        return;
    };
    copies.live = registry.uis.values().map(|ui| ui.texture.id()).collect();
    let live = copies.live.clone();
    copies.pending.retain(|image, _| live.contains(image));
    for ui in registry.uis.values_mut() {
        if ui.needs_paint {
            let view = ui.instance.render();
            ui.needs_paint = false;
            copies.pending.insert(
                ui.texture.id(),
                WorldCopy {
                    image: ui.texture.id(),
                    view,
                    width: ui.physical_size.0,
                    height: ui.physical_size.1,
                },
            );
        }
    }
}

fn copy_world_textures(
    mut copies: ResMut<WorldCopies>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut blits: Local<HashMap<wgpu::TextureFormat, (BlitContext, BlitContext)>>,
) {
    let mut completed = Vec::new();
    for (id, copy) in &copies.pending {
        if !copies.live.contains(id) {
            continue;
        }
        let Some(target) = images.get(copy.image) else {
            continue;
        };
        let texture: &wgpu::Texture = &target.texture;
        let device = device.wgpu_device();
        let format = target.texture_descriptor.format;
        let (blit, mip_blit) = blits.entry(format).or_insert_with(|| {
            (
                BlitContext::for_color_space(device, format, BlitColorSpace::Linear),
                BlitContext::for_mipmaps(device, format),
            )
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("solite world surface texture copy"),
        });
        let mip_view = |level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut output = mip_view(0);
        blit.encode_blit_to_view(
            device,
            &mut encoder,
            &output,
            copy.width,
            copy.height,
            &[BlitDraw {
                view: copy.view.clone(),
                x: 0,
                y: 0,
                width: copy.width,
                height: copy.height,
            }],
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        );
        for level in 1..texture.mip_level_count() {
            let input = output;
            output = mip_view(level);
            let size = texture.size().mip_level_size(level, texture.dimension());
            mip_blit.encode_blit_to_view(
                device,
                &mut encoder,
                &output,
                size.width,
                size.height,
                &[BlitDraw {
                    view: input,
                    x: 0,
                    y: 0,
                    width: size.width,
                    height: size.height,
                }],
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            );
        }
        queue.submit([encoder.finish()]);
        completed.push(*id);
    }
    for id in completed {
        copies.pending.remove(&id);
    }
}

#[derive(SystemParam)]
struct CameraPick<'w, 's> {
    cameras: Query<
        'w,
        's,
        (
            Entity,
            &'static Camera,
            &'static GlobalTransform,
            &'static VisibleEntities,
        ),
        With<SoliteWorldCamera>,
    >,
    windows: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
}

// A frame can receive many mouse positions. Use the latest position in each
// run so picking can't build up behind motion, preserving button, wheel and
// other event boundaries so presses and releases still use the right point.
pub(crate) fn coalesce_cursor_moves<'a>(
    events: impl Iterator<Item = &'a WindowEvent>,
    enabled: bool,
) -> impl Iterator<Item = &'a WindowEvent> {
    let mut events = events
        .filter(move |event| !enabled || !matches!(event, WindowEvent::MouseMotion(_)))
        .peekable();
    std::iter::from_fn(move || {
        let mut event = events.next()?;
        if enabled && let WindowEvent::CursorMoved(first) = event {
            while matches!(events.peek(), Some(WindowEvent::CursorMoved(next)) if next.window == first.window)
            {
                event = events.next().unwrap();
            }
        }
        Some(event)
    })
}

fn route_world_input(
    mut registry: NonSendMut<SoliteWorldRegistry>,
    overlay: Option<NonSend<crate::bevy::SoliteUi>>,
    mut ray_cast: MeshRayCast,
    cameras: CameraPick,
    mut window_events: MessageReader<WindowEvent>,
    mut external: MessageReader<SoliteWorldRayInput>,
    mut navigation: MessageReader<SoliteWorldNavigationInput>,
    mut outputs: MessageWriter<SoliteWorldInput>,
) {
    // When the screen-space plugin is mounted, bevy.rs forwards input through
    // the same path so overlay consumption and world capture have one priority.
    for input in navigation.read() {
        if let Ok(result) = registry.dispatch_navigation(input.ui, input.action) {
            outputs.write(SoliteWorldInput {
                ui: input.ui,
                surface: Entity::PLACEHOLDER,
                result,
            });
        }
    }
    if overlay.is_none()
        && let Ok((window_id, window)) = cameras.windows.single()
    {
        let mut cursor = window.cursor_position();
        for message in coalesce_cursor_moves(window_events.read(), true) {
            let event = match message {
                WindowEvent::CursorMoved(e) if e.window == window_id => {
                    cursor = Some(e.position);
                    let (x, y) = (e.position.x, e.position.y);
                    PointerEvent::mouse(x, y, crate::MouseEvent::Move { x, y })
                }
                WindowEvent::MouseButtonInput(e) if e.window == window_id => {
                    let button = match e.button {
                        BevyMouseButton::Left => crate::MouseButton::Left,
                        BevyMouseButton::Right => crate::MouseButton::Right,
                        BevyMouseButton::Middle => crate::MouseButton::Middle,
                        _ => continue,
                    };
                    let Some(Vec2 { x, y }) = cursor else {
                        if e.state == ButtonState::Released
                            && let Ok(Some(result)) =
                                registry.cancel_pointer(PointerEvent::MOUSE_ID)
                        {
                            outputs.write(result);
                        }
                        continue;
                    };
                    PointerEvent::mouse(
                        x,
                        y,
                        match e.state {
                            ButtonState::Pressed => crate::MouseEvent::Down { x, y, button },
                            ButtonState::Released => crate::MouseEvent::Up { x, y, button },
                        },
                    )
                }
                WindowEvent::MouseWheel(e) if e.window == window_id => {
                    let Some(position) = cursor else {
                        continue;
                    };
                    let pointer = PointerEvent::MOUSE_ID;
                    let Some((camera_id, ray)) =
                        camera_ray(&cameras.cameras, position, registry.pointer_camera(pointer))
                    else {
                        continue;
                    };
                    let Some(ray) = bevy_ray(ray) else {
                        continue;
                    };
                    let hit =
                        cast_visible_hit(&mut ray_cast, ray, Some(camera_id), &cameras.cameras)
                            .filter(|(surface, _)| {
                                registry.accepts_camera(*surface, Some(camera_id))
                            });
                    let factor = if e.unit == MouseScrollUnit::Line {
                        16.
                    } else {
                        1.
                    };
                    if let Ok(Some(result)) =
                        registry.dispatch_wheel(ray, hit, pointer, e.x * factor, e.y * factor)
                    {
                        outputs.write(result);
                    }
                    continue;
                }
                WindowEvent::TouchInput(e) if e.window == window_id => crate::TouchEvent {
                    id: e.id,
                    x: e.position.x,
                    y: e.position.y,
                    phase: match e.phase {
                        BevyTouchPhase::Started => crate::TouchPhase::Started,
                        BevyTouchPhase::Moved => crate::TouchPhase::Moved,
                        BevyTouchPhase::Ended => crate::TouchPhase::Ended,
                        BevyTouchPhase::Canceled => crate::TouchPhase::Cancelled,
                    },
                }
                .into(),
                WindowEvent::WindowFocused(e) if e.window == window_id && !e.focused => {
                    let _ = registry.clear_mouse_hover();
                    let pointers: Vec<_> = registry.pointers.keys().copied().collect();
                    for pointer in pointers {
                        if let Ok(Some(result)) = registry.cancel_pointer(pointer) {
                            outputs.write(result);
                        }
                    }
                    continue;
                }
                WindowEvent::CursorLeft(e) if e.window == window_id => {
                    cursor = None;
                    let _ = registry.clear_mouse_hover();
                    continue;
                }
                _ => continue,
            };
            let position = Vec2::new(event.x, event.y);
            let Some((camera_id, ray)) = camera_ray(
                &cameras.cameras,
                position,
                registry.pointer_camera(event.id),
            ) else {
                if let Ok(Some(result)) = registry.cancel_pointer(event.id) {
                    outputs.write(result);
                }
                continue;
            };
            if let Ok(Some(result)) = cast_and_route(
                &mut registry,
                &mut ray_cast,
                ray,
                event,
                Some(camera_id),
                &cameras.cameras,
            ) {
                outputs.write(result);
            }
        }
    }
    for input in external.read() {
        let camera = input.camera;
        let Some(direction) = Dir3::new(Vec3::new(
            input.ray.direction.x,
            input.ray.direction.y,
            input.ray.direction.z,
        ))
        .ok() else {
            continue;
        };
        if let Ok(Some(result)) = cast_and_route(
            &mut registry,
            &mut ray_cast,
            Ray3d::new(
                Vec3::new(input.ray.origin.x, input.ray.origin.y, input.ray.origin.z),
                direction,
            ),
            input.event,
            camera,
            &cameras.cameras,
        ) {
            outputs.write(result);
        }
    }
}

pub(crate) fn camera_ray(
    cameras: &Query<(Entity, &Camera, &GlobalTransform, &VisibleEntities), With<SoliteWorldCamera>>,
    position: Vec2,
    requested: Option<Entity>,
) -> Option<(Entity, Ray3d)> {
    cameras
        .iter()
        .filter(|(id, camera, _, _)| {
            camera.is_active
                && match requested {
                    Some(wanted) => *id == wanted,
                    None => camera
                        .logical_viewport_rect()
                        .is_some_and(|rect| rect.contains(position)),
                }
        })
        .filter_map(|(id, camera, transform, _)| {
            camera
                .viewport_to_world(transform, position)
                .ok()
                .map(|ray| (camera.order, id, ray))
        })
        .max_by_key(|(order, _, _)| *order)
        .map(|(_, id, ray)| (id, ray))
}

pub(crate) fn cast_and_route(
    registry: &mut SoliteWorldRegistry,
    ray_cast: &mut MeshRayCast,
    ray: Ray3d,
    event: PointerEvent,
    camera: Option<Entity>,
    cameras: &Query<(Entity, &Camera, &GlobalTransform, &VisibleEntities), With<SoliteWorldCamera>>,
) -> Result<Option<SoliteWorldInput>, InputError> {
    let Some(ray) = bevy_ray(ray) else {
        return Ok(None);
    };
    let hits = visible_hits(ray_cast, ray, camera, cameras);
    let eligible = hits
        .into_iter()
        .map_while(|(id, uv)| registry.accepts_camera(id, camera).then_some((id, uv)))
        .collect::<Vec<_>>();
    if let Some(active) = registry.pointers.get(&event.id) {
        let hit = eligible.into_iter().find(|(id, _)| *id == active.surface);
        let result = registry.dispatch_ray(ray, event, hit, camera)?;
        if event.phase == PointerPhase::Up
            && event.kind != PointerKind::Touch
            && hit.is_some()
            && let Some(output) = result
        {
            registry.update_hover(event.id, vec![(output.surface, output.ui, event)])?;
        }
        return Ok(result);
    }
    if matches!(event.phase, PointerPhase::Up | PointerPhase::Cancel) {
        return Ok(None);
    }
    let mut last = None;
    let mut aggregate = InputResult::default();
    let mut hovering = Vec::new();
    for hit in eligible {
        if event.phase == PointerPhase::Down && last.is_some() {
            registry.cancel_pointer(event.id)?;
        }
        if let Some(mut output) = registry.dispatch_ray(ray, event, Some(hit), camera)? {
            if event.phase == PointerPhase::Move && event.kind != PointerKind::Touch {
                hovering.push((output.surface, output.ui, event));
            }
            aggregate = aggregate.merge(output.result);
            output.result = aggregate;
            last = Some(output);
            if aggregate.consumed {
                break;
            }
        }
    }
    registry.update_hover(event.id, hovering)?;
    Ok(last)
}

pub(crate) fn bevy_ray(ray: Ray3d) -> Option<Ray> {
    Ray::new(
        WorldVec3::new(ray.origin.x, ray.origin.y, ray.origin.z),
        WorldVec3::new(ray.direction.x, ray.direction.y, ray.direction.z),
    )
}

/// The nearest visible mesh blocks surfaces behind it, even if it has no UV
/// attribute or is not itself a Solite surface.
pub(crate) fn cast_visible_hit(
    ray_cast: &mut MeshRayCast,
    ray: Ray,
    camera: Option<Entity>,
    cameras: &Query<(Entity, &Camera, &GlobalTransform, &VisibleEntities), With<SoliteWorldCamera>>,
) -> Option<(Entity, [f32; 2])> {
    visible_hits(ray_cast, ray, camera, cameras)
        .into_iter()
        .next()
}

fn visible_hits(
    ray_cast: &mut MeshRayCast,
    ray: Ray,
    camera: Option<Entity>,
    cameras: &Query<(Entity, &Camera, &GlobalTransform, &VisibleEntities), With<SoliteWorldCamera>>,
) -> Vec<(Entity, [f32; 2])> {
    let visible = camera
        .and_then(|id| cameras.get(id).ok())
        .filter(|(_, c, _, _)| c.is_active)
        .map(|(_, _, _, visible)| {
            visible
                .iter(TypeId::of::<Mesh3d>())
                .copied()
                .collect::<HashSet<_>>()
        });
    let filter =
        |entity| camera.is_none() || visible.as_ref().is_some_and(|set| set.contains(&entity));
    let Ok(direction) = Dir3::new(Vec3::new(ray.direction.x, ray.direction.y, ray.direction.z))
    else {
        return Vec::new();
    };
    ray_cast
        .cast_ray(
            Ray3d::new(
                Vec3::new(ray.origin.x, ray.origin.y, ray.origin.z),
                direction,
            ),
            &MeshRayCastSettings::default()
                .with_filter(&filter)
                .never_early_exit(),
        )
        .iter()
        .map_while(|(entity, hit)| {
            let uv = hit.uv.filter(|uv| uv.is_finite())?;
            Some((*entity, [uv.x, uv.y]))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_coalesces_mouse_motion_without_crossing_a_click() {
        use bevy::{
            input::mouse::{MouseButtonInput, MouseMotion},
            window::CursorMoved,
        };

        let window = Entity::from_bits(1);
        let motion = |x| {
            WindowEvent::CursorMoved(CursorMoved {
                window,
                position: Vec2::new(x, 10.),
                delta: None,
            })
        };
        let click = |state| {
            WindowEvent::MouseButtonInput(MouseButtonInput {
                window,
                button: BevyMouseButton::Left,
                state,
            })
        };
        let motion_with_device_delta = |x| {
            [
                motion(x as f32),
                WindowEvent::MouseMotion(MouseMotion { delta: Vec2::X }),
            ]
        };
        let events: Vec<_> = (0..1000)
            .flat_map(motion_with_device_delta)
            .chain([click(ButtonState::Pressed)])
            .chain((1000..2000).flat_map(motion_with_device_delta))
            .chain([click(ButtonState::Released)])
            .collect();
        let processed: Vec<_> = coalesce_cursor_moves(events.iter(), true).collect();
        assert_eq!(processed.len(), 4);
        assert!(matches!(processed[0], WindowEvent::CursorMoved(e) if e.position.x == 999.));
        assert!(
            matches!(processed[1], WindowEvent::MouseButtonInput(e) if e.state == ButtonState::Pressed)
        );
        assert!(matches!(processed[2], WindowEvent::CursorMoved(e) if e.position.x == 1999.));
        assert!(
            matches!(processed[3], WindowEvent::MouseButtonInput(e) if e.state == ButtonState::Released)
        );
    }

    #[test]
    fn uv_transform_maps_to_logical_surface_pixels() {
        let (x, y) =
            logical_point_from_uv(UvTransform::vertical_flip(), 800.0, 400.0, [0.25, 0.75]);
        assert!((x - 200.0).abs() < 0.001);
        assert!((y - 100.0).abs() < 0.001);
    }

    #[test]
    fn independent_pointer_ids_hold_independent_surface_routes() {
        let mut registry = SoliteWorldRegistry::default();
        let first = Entity::from_bits(1);
        let second = Entity::from_bits(2);
        registry.pointers.insert(
            11,
            ActivePointer {
                captured: true,
                surface: first,
                last_x: 10.0,
                last_y: 20.0,
                kind: PointerKind::Touch,
                button: Some(crate::MouseButton::Left),
                camera: None,
            },
        );
        registry.pointers.insert(
            12,
            ActivePointer {
                captured: true,
                surface: second,
                last_x: 30.0,
                last_y: 40.0,
                kind: PointerKind::Touch,
                button: Some(crate::MouseButton::Left),
                camera: None,
            },
        );
        assert_eq!(registry.pointers[&11].surface, first);
        assert_eq!(registry.pointers[&12].surface, second);
    }
    #[cfg(feature = "gamepad")]
    #[test]
    fn controller_targets_a_world_ui_without_an_overlay() {
        let gpu = pollster::block_on(crate::gpu::GpuContext::headless()).unwrap();
        let mut app = App::new();
        crate::bevy::install_gamepads(&mut app);
        crate::bevy::install_gamepads(&mut app);
        app.init_resource::<Time>()
            .add_message::<SoliteWorldInput>();
        let world = app.world_mut();
        initialize_registry(world);
        world.insert_resource(RenderDevice::new((*gpu.device).clone()));
        world.insert_resource(RenderQueue::new((*gpu.queue).clone()));
        world.insert_resource(Assets::<Image>::default());
        let ui = world.spawn(SoliteWorldUi::new(r#"
            import {createElement} from "solite-runtime";
            export default function Menu() {
                return createElement("button",{autofocus:true,onClick:()=>state.submitted=true},"OK");
            }
        "#).with_resolution(100,100)).id();
        sync_world_surfaces(world);
        world.resource_mut::<crate::bevy::SoliteGamepad>().world_ui = Some(ui);
        let mut pad = Gamepad::default();
        pad.digital_mut()
            .press(bevy::input::gamepad::GamepadButton::South);
        world.spawn(pad);
        app.update();
        let registry = app.world().get_non_send::<SoliteWorldRegistry>().unwrap();
        assert_eq!(
            registry.state(ui).unwrap().get("submitted"),
            Some(serde_json::json!(true))
        );
    }

    #[test]
    fn mesh_picking_respects_occlusion_and_camera_visibility() {
        use bevy::camera::primitives::Aabb;
        use bevy::ecs::system::SystemState;
        bevy::tasks::ComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mesh = meshes.add(Rectangle::new(2., 2.));
        world.insert_resource(meshes);
        let mut spawn = |z| {
            world
                .spawn((
                    Mesh3d(mesh.clone()),
                    GlobalTransform::from_xyz(1., 0., z),
                    Aabb::from_min_max(Vec3::new(-1., -1., -0.01), Vec3::new(1., 1., 0.01)),
                    InheritedVisibility::VISIBLE,
                    ViewVisibility::VISIBLE,
                ))
                .id()
        };
        let surface = spawn(0.);
        let occluder = spawn(0.5);
        let mut visible = VisibleEntities::default();
        visible.push(surface, TypeId::of::<Mesh3d>());
        let camera = world
            .spawn((
                Camera::default(),
                GlobalTransform::default(),
                visible,
                SoliteWorldCamera,
            ))
            .id();
        let mut system = SystemState::<(MeshRayCast, CameraPick)>::new(&mut world);
        let ray = Ray::new(WorldVec3::new(1.5, 0., 2.), WorldVec3::new(0., 0., -1.)).unwrap();
        let pick = |world: &mut World, system: &mut SystemState<(MeshRayCast, CameraPick)>| {
            let (mut cast, cameras) = system.get_mut(world).unwrap();
            cast_visible_hit(&mut cast, ray, Some(camera), &cameras.cameras)
        };
        let (id, uv) = pick(&mut world, &mut system).unwrap();
        assert_eq!(id, surface);
        assert!((uv[0] - 0.75).abs() < 0.001);

        let gpu = pollster::block_on(crate::gpu::GpuContext::headless()).unwrap();
        initialize_registry(&mut world);
        world.insert_resource(RenderDevice::new((*gpu.device).clone()));
        world.insert_resource(RenderQueue::new((*gpu.queue).clone()));
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        let ui = world
            .spawn(
                SoliteWorldUi::new(
                    r#"
            import {createElement} from "solite-runtime";
            export default function Panel() {
                return createElement("button",{
                    style:"display:block;width:100px;height:100px",
                    onClick:() => state.clicked = true
                },"Pick me");
            }
        "#,
                )
                .with_resolution(100, 100),
            )
            .id();
        world
            .entity_mut(surface)
            .insert(SoliteWorldSurface::new(ui, 100, 100).on_camera(camera));
        sync_world_surfaces(&mut world);
        let mut input =
            SystemState::<(NonSendMut<SoliteWorldRegistry>, MeshRayCast, CameraPick)>::new(
                &mut world,
            );
        {
            let (mut registry, mut cast, cameras) = input.get_mut(&mut world).unwrap();
            let mouse_ray = Ray3d::new(Vec3::new(1.5, 0., 2.), Dir3::NEG_Z);
            let button = crate::MouseButton::Left;
            let (x, y) = (10., 10.);
            cast_and_route(
                &mut registry,
                &mut cast,
                mouse_ray,
                PointerEvent::mouse(x, y, crate::MouseEvent::Move { x, y }),
                Some(camera),
                &cameras.cameras,
            )
            .unwrap();
            assert_eq!(registry.cursor_icon(), Some(crate::CursorIcon::Pointer));
            for mouse in [
                crate::MouseEvent::Down { x, y, button },
                crate::MouseEvent::Up { x, y, button },
            ] {
                let event = PointerEvent::mouse(x, y, mouse);
                let result = cast_and_route(
                    &mut registry,
                    &mut cast,
                    mouse_ray,
                    event,
                    Some(camera),
                    &cameras.cameras,
                )
                .unwrap()
                .unwrap();
                assert!(result.result.consumed);
            }
            assert_eq!(
                registry.state(ui).unwrap().get("clicked"),
                Some(serde_json::json!(true))
            );
        }

        world
            .get_mut::<VisibleEntities>(camera)
            .unwrap()
            .push(occluder, TypeId::of::<Mesh3d>());
        assert_eq!(pick(&mut world, &mut system).unwrap().0, occluder);
        {
            let (mut registry, mut cast, cameras) = input.get_mut(&mut world).unwrap();
            cast_and_route(
                &mut registry,
                &mut cast,
                Ray3d::new(Vec3::new(1.5, 0., 2.), Dir3::NEG_Z),
                PointerEvent::mouse(10., 10., crate::MouseEvent::Move { x: 10., y: 10. }),
                Some(camera),
                &cameras.cameras,
            )
            .unwrap();
            assert_eq!(registry.cursor_icon(), None);
        }
        world.get_mut::<Camera>(camera).unwrap().is_active = false;
        assert!(pick(&mut world, &mut system).is_none());
    }

    #[test]
    fn shared_images_capture_and_materials_follow_entity_lifetimes() {
        let gpu = pollster::block_on(crate::gpu::GpuContext::headless()).unwrap();
        let mut world = World::new();
        initialize_registry(&mut world);
        world.insert_resource(RenderDevice::new((*gpu.device).clone()));
        world.insert_resource(RenderQueue::new((*gpu.queue).clone()));
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        let ui = world
            .spawn(
                SoliteWorldUi::new(
                    r#"
            import {createElement} from "solite-runtime";
            export default function Panel() {
                return createElement("button",{
                    style:"display:block;width:100px;height:100px;",
                    onPointerDown:e=>e.setPointerCapture(),
                    onPointerCancel:()=>state.cancelled=true,
                    onClick:()=>state.clicked=true
                },"Drag");
            }
        "#,
                )
                .with_resolution(100, 100),
            )
            .id();
        let mut spawn = || {
            world
                .spawn((
                    SoliteWorldSurface::new(ui, 100, 100),
                    GlobalTransform::default(),
                ))
                .id()
        };
        let first = spawn();
        let second = spawn();
        sync_world_surfaces(&mut world);
        let image = world.get::<SoliteWorldTexture>(first).unwrap().0.id();
        assert_eq!(
            image,
            world.get::<SoliteWorldTexture>(second).unwrap().0.id()
        );
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 2);
        let state = {
            let mut registry = world.get_non_send_mut::<SoliteWorldRegistry>().unwrap();
            let ray = Ray::new(WorldVec3::new(0., 0., 2.), WorldVec3::new(0., 0., -1.)).unwrap();
            let down = PointerEvent::mouse(
                0.,
                0.,
                crate::MouseEvent::Down {
                    x: 0.,
                    y: 0.,
                    button: crate::MouseButton::Left,
                },
            );
            let result = registry
                .dispatch_ray(ray, down, Some((first, [0.5, 0.5])), None)
                .unwrap()
                .unwrap();
            assert!(result.result.consumed);
            assert!(registry.has_pointer_capture(down.id));
            registry.state(ui).unwrap()
        };
        world.despawn(first);
        sync_world_surfaces(&mut world);
        assert_eq!(state.get("cancelled"), Some(serde_json::json!(true)));
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 1);
        assert!(world.resource::<Assets<Image>>().contains(image));
        world.get_mut::<SoliteWorldUi>(ui).unwrap().scale_factor = 2.;
        sync_world_surfaces(&mut world);
        assert!(!world.resource::<Assets<Image>>().contains(image));
        let image = world.get::<SoliteWorldTexture>(second).unwrap().0.id();
        let resized = world.resource::<Assets<Image>>().get(image).unwrap();
        assert_eq!(resized.width(), 200);
        assert_eq!(resized.texture_descriptor.mip_level_count, 8);
        assert_eq!(
            world
                .get_non_send::<SoliteWorldRegistry>()
                .unwrap()
                .state(ui)
                .unwrap()
                .get("cancelled"),
            Some(serde_json::json!(true))
        );
        world.despawn(ui);
        sync_world_surfaces(&mut world);
        assert!(
            !world
                .get_non_send::<SoliteWorldRegistry>()
                .unwrap()
                .contains_ui(ui)
        );
        assert!(world.get::<SoliteWorldTexture>(second).is_none());
        assert!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(second)
                .is_none()
        );
        assert!(world.resource::<Assets<StandardMaterial>>().is_empty());
        assert!(!world.resource::<Assets<Image>>().contains(image));
    }
}
