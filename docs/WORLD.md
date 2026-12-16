# World-space UI

Solite renders a UI into a GPU texture. Your scene controls placement, depth,
visibility and composition. Multiple meshes can share a texture and each can
have its own input surface. Use separate UI instances for independent state,
focus and scroll positions.

## Running the Bevy dashboard

```sh
cargo run --release -p solite --example world_dashboard --features bevy-world-demo
```

Drag a gauge across the gap to the settings panel. The original gauge keeps
the drag. Click **Engage boost** for 25 points or the orange cube for 10.
The cube blocks the controls behind it. Hold WASD to move the teal drone and
watch the position readouts update. The settings panel controls movement speed
and vertical direction. The HUD and both panels are rendered by Solite.

The [example](../examples/world_dashboard.rs) uses Bevy 0.20. For a game that
already configures Bevy, enable just `bevy-world` for mesh materials and
picking. The demo feature additionally enables windowing, logging and the TSX
compiler. Screen overlays alone need only `bevy`.

## Custom engines

Use `solite::world` without any Bevy dependency. The host draws the texture
returned by `Instance::render()` and builds a ray from its input device.
For example, given a mounted `ui` and a `PointerEvent` called `pointer`,

```rust
use solite::world::{Quad, Ray, Vec3, WorldRouter, WorldSurface};
use std::collections::HashMap;

// Keep the registry and router alive across events.
let mut instances = HashMap::from([(7_u64, ui)]);
let mut router = WorldRouter::new();
let quad = Quad::xy(Vec3::default(), 4.0, 2.0);
let mut panel = WorldSurface::new(42, 7, quad, 1600.0, 800.0);
panel.set_resolution([1600, 800], [2.0, 2.0]);
router.add_surface(panel);

let ray = Ray::new(Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
let result = router.dispatch_ray(&mut instances, ray, pointer)?;
if !result.consumed {
    game.handle_pointer(pointer);
}
```

Surface 42 maps the center of the texture to logical pixel (400, 200).
Use a different surface ID with the same instance key to mirror this UI.
Implement `WorldInputHost` for a custom registry. To dispatch a single hit
directly, use `surface.dispatch_pointer(&mut ui, pointer.at(surface.uv_to_logical(uv)))?`.

- `Ray::intersect_plane` and `Quad::intersect` reject parallel rays and hits
  behind the origin. Pass world-space corners to `Quad::new` in top-left,
  top-right, bottom-right, bottom-left order. `Quad::project` also returns
  coordinates beyond the edges for drags.
- UV (0, 0) is the top left. Apply `UvTransform::vertical_flip()` for a
  bottom-left origin. `UvTransform::new(origin, u_axis, v_axis)` maps an atlas
  or rotated region. Use the same transform in your material.
- `dispatch_ray` orders quad hits by distance. For curved meshes and custom
  occlusion, call `dispatch_hits` with a slice of `WorldUvHit { surface, uv }`
  in interaction order. Exclude hidden surfaces and hits behind occluders.
  Dispatch even an empty slice so releases and cancellations reach the owner.
  Supply extrapolated UVs for continuous drags beyond arbitrary meshes.
- Preserve pointer IDs across events. Call `set_surface_enabled`,
  `remove_surface` or `clear` before retiring instances to send cancellation.
  For a moved quad, update its corners and call `add_surface` with the same IDs.

## Bevy entities and input

Install `solite::bevy_world::SoliteWorldPlugin` after Bevy's `DefaultPlugins`.
Mark a 3D camera with `SoliteWorldCamera`. To display the optional screen HUD
as well, add `solite::bevy::SolitePlugin` and mark its camera with `SoliteCamera`.

In a startup system with `Commands`, `Assets<Mesh>` and a compiled UI module,

```rust
use solite::bevy_world::{SoliteWorldSurface, SoliteWorldUi};
use solite::world::{Quad, Vec3 as Point};

let ui = commands.spawn(SoliteWorldUi::new(module)
    .with_resolution(800, 400)
    .with_scale_factor(2.0)).id();
commands.spawn((
    Mesh3d(meshes.add(Rectangle::new(4.0, 2.0))),
    Transform::from_xyz(0.0, 1.0, 0.0),
    SoliteWorldSurface::new(ui, 1600, 800)
        .with_scale_factor(2.0)
        .with_quad(Quad::xy(Point::default(), 4.0, 2.0))
        .on_camera(camera),
));
```

The UI takes logical dimensions. Each surface takes physical dimensions and
a scale factor that should map to the same logical size. Use UV0 for picking
and a matching mesh-local quad for drag projection. The default quad is a
centered 1 × 1 XY rectangle. Bevy applies the global transform. Restrict a
panel with `.on_camera(entity)` or disable interaction with `set_enabled(false)`.

The plugin binds an unlit, alpha-blended `StandardMaterial` and exposes the
shared image through `SoliteWorldTexture`. The main-world non-send registry
owns the UI. Render extraction publishes dirty textures for a GPU blit into
Bevy images. No CPU readback is needed. Removing the surface restores the
previous material. Despawning the UI releases the shared image and detaches
its remaining surfaces.

- Read `NonSend<SoliteWorldRegistry>` in a system and call
  `registry.state(ui_entity)` after the first post-update to get a state
  handle. Read `SoliteWorldEvent` messages for TSX events. The `ui` field
  identifies the instance and `surface` identifies the originating mesh.
  Events with no mesh origin use `Entity::PLACEHOLDER`.
- Mouse and touch use the primary window. Captures take priority, followed
  by the interactive HUD and camera-visible world meshes in distance order.
  A solid non-UI mesh, a disabled surface or a mesh without valid UVs blocks
  deeper hits. Read `SoliteWorldInput` for world results. With the HUD installed,
  `SoliteInput` includes the combined window input result.
- Send `SoliteWorldRayInput { ray, event, camera }` for a controller or custom
  pointer. Use a distinct ID for each source. Supply a marked camera for
  camera-specific visibility. For host picking, call the registry's
  `dispatch_ray` directly with the closest eligible mesh and its UV.
- With `gamepad`, set `SoliteGamepad.world_ui` to `Some(ui_entity)` to route
  the Bevy controller to a panel. Set it to `None` to return to the HUD.
  The resource is available from `solite::bevy`.
- Send `SoliteWorldNavigationInput { ui, action }` to direct controller actions
  to the intended panel. For immediate consumption use
  `registry.dispatch_navigation(ui, action)?` with `NonSendMut`. See
  [controller navigation](NAVIGATION.md) for bindings and repeat.
