//! Interactive 3D dashboard and settings panels backed by world-space Solite UI.
//!
//! Run with `cargo run --release --example world_dashboard --features bevy-world-demo`.

use std::num::NonZeroU32;

use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    input::ButtonState,
    input::mouse::MouseButton,
    prelude::*,
    window::{PresentMode, PrimaryWindow, WindowEvent},
};
use solite::{
    bevy::{
        OverlayRect, SoliteCamera, SoliteEvent, SoliteInput, SoliteLiveResizePlugin, SolitePlugin,
        SoliteUi,
    },
    bevy_world::{
        SoliteWorldCamera, SoliteWorldEvent, SoliteWorldInput, SoliteWorldPlugin,
        SoliteWorldRegistry, SoliteWorldSurface, SoliteWorldUi,
    },
    world::{Quad, Vec3 as SoliteVec3},
};

const DASHBOARD: &str = r##"
import { createEventBridge } from "solite-runtime";
const events = createEventBridge();

function Gauge({ title, value, color, event }) {
  function change(n) {
    const next = Math.max(0, Math.min(100, Math.round(n)));
    globalThis.state[value] = next;
    events.emit({ name: event, payload: { value: next } });
  }
  function drag(e) { change(100 * e.localX / e.currentTarget.getBoundingClientRect().width); }
  return <section class="gauge">
    <div class="gauge-head"><span>{title}</span><strong>{() => `${Math.round(Number(globalThis.state[value]))}%`}</strong></div>
    <div class="meter" role="slider" aria-label={title} tabIndex={0}
      onPointerDown={e => { e.currentTarget.setPointerCapture(e.pointerId); drag(e); }}
      onPointerMove={e => { if (e.isCaptured) drag(e); }}
      onKeyDown={e => { if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        change(Number(globalThis.state[value]) + (e.key === "ArrowRight" ? 1 : -1)); e.preventDefault();
      } }}>
      <i style={() => `width:${globalThis.state[value]}%;background:${color}`} />
    </div>
  </section>;
}
function App() {
  return <main class="screen dashboard">
    <header><div><small>ATLAS / FLIGHT SYSTEMS</small><h1>Orbital dashboard</h1></div><span class="live">● LIVE LINK</span></header>
    <div class="readout"><span>DRONE POSITION</span><b>{() => `${globalThis.state.droneX} / ${globalThis.state.droneY}`}</b><span>SCORE</span><b>{() => globalThis.state.score}</b></div>
    <div class="gauge-grid">
      <Gauge title="Engine throttle" value="throttle" color="#56d7bd" event="throttle" />
      <Gauge title="Shield charge" value="shield" color="#73aaff" event="shield" />
      <Gauge title="Hull integrity" value="hull" color="#ffc56a" event="hull" />
    </div>
    <section class="actions"><div><small>FLIGHT MODE</small><div class="mode">{() => globalThis.state.mode}</div></div>
      <button onClick={() => events.emit({ name: "boost" })}>Engage boost</button>
      <button class="secondary" onClick={() => events.emit({ name: "cycle_mode" })}>Cycle mode</button>
    </section>
    <p class="hint">Drag a gauge, click a control, or move the drone with WASD. A solid target blocks the panel and receives gameplay clicks.</p>
  </main>;
}
export default App;
"##;

const SETTINGS: &str = r##"
import { createEventBridge } from "solite-runtime";
const events = createEventBridge();

function App() {
  function adjust(e) {
    const x = Math.max(0, Math.min(1, e.localX / e.currentTarget.getBoundingClientRect().width));
    const value = Math.round(5 + x * 25) / 10;
    globalThis.state.sensitivity = value;
    events.emit({ name: "sensitivity", payload: { value } });
  }
  return <main class="screen settings">
    <header><small>ATLAS / CONFIGURATION</small><h1>Control settings</h1></header>
    <p>Hold WASD to move. Adjust the drone's speed and vertical direction here.</p>
    <label>Movement speed <b>{() => Number(globalThis.state.sensitivity).toFixed(1)}</b>
      <div role="slider" class="meter" onPointerDown={e => {e.currentTarget.setPointerCapture(e.pointerId); adjust(e);}}
        onPointerMove={e => { if(e.isCaptured) adjust(e); }}>
        <i style={() => `width:${(globalThis.state.sensitivity-0.5)*40}%;background:#d47fff`} />
      </div>
    </label>
    <button class="toggle" onClick={() => {
      const value = !globalThis.state.invertY;
      globalThis.state.invertY = value;
      events.emit({ name: "invert", payload: { value } });
    }}>{() => globalThis.state.invertY ? "Vertical controls inverted" : "Invert vertical controls"}</button>
    <div class="settings-readout"><span>Applied configurations</span><strong>{() => globalThis.state.applied}</strong></div>
    <button onClick={() => events.emit({ name: "apply_settings" })}>Apply configuration</button>
    <small class="hint">This is an independent world-space UI instance.</small>
  </main>;
}
export default App;
"##;

const HUD: &str = r##"
import { createEventBridge } from "solite-runtime";
const events = createEventBridge();

function App() {
  return <div class="hud">
    <div><small>FLIGHT OPS</small><strong>ATLAS</strong></div>
    <div class="hud-line"><span>Drone</span><b>{() => `${globalThis.state.droneX}, ${globalThis.state.droneY}`}</b></div>
    <div class="hud-line"><span>Score</span><b>{() => globalThis.state.score}</b></div>
    <div class="hud-line"><span>Blocked clicks</span><b>{() => globalThis.state.occludedClicks}</b></div>
    <div class="hud-line"><span>UI passthrough</span><b>{() => globalThis.state.passthrough ? "ACTIVE" : "READY"}</b></div>
    <button onClick={() => events.emit({ name: "hud_ping" })}>Ping host</button>
  </div>;
}
export default App;
"##;

const WORLD_CSS: &str = r##"
* { box-sizing:border-box; }
.screen { width:100%; height:100vh; padding:28px; color:#eaf4ff; background:linear-gradient(145deg,#101d2ceF,#172c3aF2); font:21px system-ui,sans-serif; border:1px solid #4f7586; }
header { display:flex; justify-content:space-between; align-items:center; border-bottom:1px solid #426173; padding-bottom:14px; }
header small, small { color:#79c9bd; letter-spacing:2px; font-size:11px; }
h1 { font-size:30px; margin:4px 0 0; letter-spacing:1px; }
.live { color:#65e3be; font-size:12px; }
.readout { display:flex; gap:14px; align-items:center; margin:16px 0; padding:10px; background:#0a1521aa; border-radius:7px; font-size:12px; }
.readout span { color:#8fa8be; letter-spacing:1px; } .readout b { color:#eaf4ff; margin-right:auto; }
.gauge-grid { display:flex; flex-direction:column; gap:12px; }
.gauge { padding:12px 14px; background:#ffffff09; border:1px solid #365367; border-radius:8px; }
.gauge-head { display:flex; justify-content:space-between; margin-bottom:8px; } .gauge-head strong { color:#dff8f2; }
.meter { height:24px; background:#334657; border-radius:5px; overflow:hidden; } .meter i { display:block; height:100%; pointer-events:none; }
.actions { display:flex; align-items:center; gap:10px; margin-top:14px; padding:12px; background:#0c1722aa; border-radius:8px; }
.actions div:first-child { margin-right:auto; } .mode { color:#88bcff; font-weight:700; margin-top:3px; }
button { padding:10px 14px; color:#08201d; background:#62d9bf; border:0; border-radius:6px; font-weight:700; }
button.secondary { color:#deecfa; background:#35526a; }
.hint { color:#9ab1c4; font-size:12px; margin-top:14px; }
.settings { background:linear-gradient(145deg,#201729ef,#31223bf2); border-color:#6b5d82; }
.settings header { display:block; } .settings header small { color:#ddb3ff; }
.settings p { color:#bcc3d5; line-height:1.5; }
.settings label { display:block; margin:24px 0; color:#e8dff0; }
.settings label b { float:right; color:#e2b7ff; }
.settings .meter { margin-top:12px; }
.settings button.toggle { background:#45375c; color:#fff; margin-bottom:18px; }
.settings-readout { display:flex; justify-content:space-between; padding:14px 0; border-top:1px solid #655272; color:#b8adc5; }
.settings-readout strong { color:#e2b7ff; }
.settings button { color:#21102b; background:#d47fff; width:100%; }
"##;

const HUD_CSS: &str = r##"
.hud { display:flex; flex-direction:column; gap:4px; padding:12px 14px; color:#e9f4ff; background:#101b28eF; border:1px solid #4c7188; border-radius:8px; font:12px system-ui,sans-serif; }
.hud > div:first-child { display:flex; justify-content:space-between; align-items:center; margin-bottom:2px; }
.hud small { color:#67d8c1; letter-spacing:2px; } .hud strong { font-size:15px; letter-spacing:2px; }
.hud-line { display:flex; justify-content:space-between; color:#91a8bc; } .hud-line b { color:#e7f4ff; }
.hud button { margin-top:4px; padding:5px; color:#0b201d; background:#65d7bf; border:0; border-radius:4px; }
"##;

#[derive(Resource, Clone, Copy)]
struct Panels {
    dashboard: Entity,
    settings: Entity,
}

#[derive(Resource, Clone)]
struct UiSources {
    dashboard: SoliteWorldUi,
    settings: SoliteWorldUi,
}

#[derive(Resource, Default)]
struct FlightState {
    score: u32,
    drone_position: Vec2,
    occluded_clicks: u32,
    passthrough: bool,
    mode: usize,
    applied: u32,
}

const MODES: [&str; 3] = ["CRUISE", "INTERCEPT", "SURVEY"];
const HUD_RECT: OverlayRect = OverlayRect {
    x: 20,
    y: 20,
    width: 230,
    height: 170,
};

fn main() {
    let dashboard = SoliteWorldUi::from_jsx("world-dashboard.tsx", DASHBOARD)
        .expect("compile dashboard UI")
        .with_stylesheet(WORLD_CSS)
        .with_resolution(960, 680)
        .with_initial_state(serde_json::json!({
            "throttle": 36, "shield": 72, "hull": 94, "mode": "CRUISE",
            "droneX": 0, "droneY": 0, "score": 0
        }));
    let settings = SoliteWorldUi::from_jsx("world-settings.tsx", SETTINGS)
        .expect("compile settings UI")
        .with_stylesheet(WORLD_CSS)
        .with_resolution(640, 560)
        .with_initial_state(
            serde_json::json!({ "sensitivity": 1.2, "invertY": false, "applied": 0 }),
        );
    let hud = SolitePlugin::from_jsx("world-hud.tsx", HUD)
        .expect("compile screen HUD")
        .with_stylesheet(HUD_CSS)
        .with_rect(HUD_RECT)
        .with_initial_state(serde_json::json!({ "score": 0, "droneX": 0, "droneY": 0, "occludedClicks": 0, "passthrough": false }));

    let plugins = DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            present_mode: PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: NonZeroU32::new(1),
            ..default()
        }),
        ..default()
    });
    // Keep input and rendering in the same update for this small interactive scene.
    #[cfg(not(target_arch = "wasm32"))]
    let plugins = plugins.disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>();

    App::new()
        .add_plugins(plugins)
        .add_plugins(SoliteLiveResizePlugin)
        .add_plugins(SoliteWorldPlugin)
        .add_plugins(hud)
        .insert_resource(UiSources {
            dashboard,
            settings,
        })
        .init_resource::<FlightState>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                world_events,
                hud_events,
                observe_passthrough,
                move_drone,
                gameplay_occluder_click,
            ),
        )
        .run();
}

#[derive(Component)]
struct GameTarget;

#[derive(Component)]
struct Drone;

const DRONE_HOME: Vec3 = Vec3::new(0.0, 0.42, 1.5);

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    sources: Res<UiSources>,
) {
    let camera = commands
        .spawn((
            Camera3d::default(),
            Tonemapping::Linear,
            Msaa::Sample4,
            Transform::from_xyz(0.0, 2.5, 8.2).looking_at(Vec3::new(0.0, 2.0, 0.0), Vec3::Y),
            SoliteCamera,
            SoliteWorldCamera,
        ))
        .id();

    let dashboard = commands.spawn(sources.dashboard.clone()).id();
    let settings = commands.spawn(sources.settings.clone()).id();
    commands.insert_resource(Panels {
        dashboard,
        settings,
    });

    let dashboard_size = Vec2::new(4.8, 3.4);
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(dashboard_size.x, dashboard_size.y))),
        SoliteWorldSurface::new(dashboard, 960, 680)
            .with_quad(Quad::xy(
                SoliteVec3::default(),
                dashboard_size.x,
                dashboard_size.y,
            ))
            .on_camera(camera),
        Transform::from_xyz(-2.55, 2.25, 0.0),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(
            dashboard_size.x + 0.16,
            dashboard_size.y + 0.16,
            0.12,
        ))),
        MeshMaterial3d(materials.add(Color::srgb(0.08, 0.16, 0.22))),
        Transform::from_xyz(-2.55, 2.25, -0.12),
    ));

    let settings_size = Vec2::new(3.4, 3.1);
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(settings_size.x, settings_size.y))),
        SoliteWorldSurface::new(settings, 640, 560)
            .with_quad(Quad::xy(
                SoliteVec3::default(),
                settings_size.x,
                settings_size.y,
            ))
            .on_camera(camera),
        Transform::from_xyz(2.45, 2.15, 0.1).with_rotation(Quat::from_rotation_y(-0.12)),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(
            settings_size.x + 0.16,
            settings_size.y + 0.16,
            0.12,
        ))),
        MeshMaterial3d(materials.add(Color::srgb(0.20, 0.11, 0.28))),
        Transform::from_xyz(2.45, 2.15, -0.02).with_rotation(Quat::from_rotation_y(-0.12)),
    ));

    // This opaque object sits in front of the dashboard. The world's nearest
    // mesh ray hit blocks UI dispatch; gameplay_occluder_click receives the
    // same click and advances the game state.
    commands.spawn((
        GameTarget,
        Mesh3d(meshes.add(Cuboid::new(0.92, 0.92, 0.55))),
        MeshMaterial3d(materials.add(Color::srgb(0.92, 0.39, 0.16))),
        Transform::from_xyz(-2.52, 2.22, 1.15),
    ));

    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(30.0, 30.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.035, 0.055, 0.075))),
        Transform::from_xyz(0.0, 0.0, 0.0),
    ));
    commands.spawn((
        Drone,
        Mesh3d(meshes.add(Cuboid::new(0.43, 0.18, 0.32))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.84, 0.69),
            unlit: true,
            ..default()
        })),
        Transform::from_translation(DRONE_HOME),
    ));
    commands.spawn((
        PointLight {
            intensity: 1_200_000.0,
            ..default()
        },
        Transform::from_xyz(1.0, 7.0, 6.0),
    ));
}

#[derive(serde::Deserialize)]
#[serde(tag = "name", content = "payload", rename_all = "snake_case")]
enum DashboardEvent {
    Throttle { value: f64 },
    Shield { value: f64 },
    Hull { value: f64 },
    Boost,
    CycleMode,
    Sensitivity { value: f64 },
    Invert { value: bool },
    ApplySettings,
    HudPing,
}

impl solite::FromUiEvent for DashboardEvent {}

fn world_events(
    mut events: MessageReader<SoliteWorldEvent>,
    panels: Res<Panels>,
    registry: NonSend<SoliteWorldRegistry>,
    hud: NonSend<SoliteUi>,
    mut flight: ResMut<FlightState>,
) {
    for message in events.read() {
        use DashboardEvent::*;
        let event = match message.event.decode::<DashboardEvent>() {
            Ok(event) => event,
            Err(error) => {
                eprintln!("Invalid dashboard event: {error}");
                continue;
            }
        };
        match event {
            Throttle { value } | Shield { value } | Hull { value } => {
                let key = match event {
                    Throttle { .. } => "throttle",
                    Shield { .. } => "shield",
                    _ => "hull",
                };
                if let Some(state) = registry.state(panels.dashboard) {
                    state.set(key, serde_json::json!(value));
                }
            }
            Boost => {
                flight.score += 25;
                if let Some(state) = registry.state(panels.dashboard) {
                    state.set("score", serde_json::json!(flight.score));
                }
                hud.state().set("score", serde_json::json!(flight.score));
            }
            CycleMode => {
                flight.mode = (flight.mode + 1) % MODES.len();
                if let Some(state) = registry.state(panels.dashboard) {
                    state.set("mode", serde_json::json!(MODES[flight.mode]));
                }
            }
            Sensitivity { value } => {
                if let Some(state) = registry.state(panels.settings) {
                    state.set("sensitivity", serde_json::json!(value));
                }
            }
            Invert { value } => {
                if let Some(state) = registry.state(panels.settings) {
                    state.set("invertY", serde_json::json!(value));
                }
            }
            ApplySettings => {
                flight.applied += 1;
                if let Some(state) = registry.state(panels.settings) {
                    state.set("applied", serde_json::json!(flight.applied));
                }
            }
            HudPing => {}
        }
    }
}

fn hud_events(mut events: MessageReader<SoliteEvent>, hud: NonSend<SoliteUi>) {
    for event in events.read() {
        if matches!(
            event.0.decode::<DashboardEvent>(),
            Ok(DashboardEvent::HudPing)
        ) {
            hud.state().set("passthrough", serde_json::json!(false));
        }
    }
}

fn observe_passthrough(
    mut inputs: MessageReader<SoliteInput>,
    mut world_inputs: MessageReader<SoliteWorldInput>,
    hud: NonSend<SoliteUi>,
    mut flight: ResMut<FlightState>,
) {
    for input in inputs.read() {
        if !input.0.consumed {
            flight.passthrough = true;
            hud.state().set("passthrough", serde_json::json!(true));
        }
    }
    for input in world_inputs.read() {
        if !input.result.consumed {
            flight.passthrough = true;
            hud.state().set("passthrough", serde_json::json!(true));
        }
    }
}

fn move_drone(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut flight: ResMut<FlightState>,
    mut drone: Single<&mut Transform, With<Drone>>,
    registry: NonSend<SoliteWorldRegistry>,
    panels: Res<Panels>,
    hud: Option<NonSend<SoliteUi>>,
) {
    let active = |key| keys.pressed(key) || keys.just_pressed(key);
    let axis = |positive, negative| i32::from(active(positive)) - i32::from(active(negative));
    let direction = Vec2::new(
        axis(KeyCode::KeyD, KeyCode::KeyA) as f32,
        axis(KeyCode::KeyW, KeyCode::KeyS) as f32,
    );
    if direction == Vec2::ZERO {
        return;
    }
    let settings = registry.state(panels.settings);
    let speed = settings
        .as_ref()
        .and_then(|state| state.get("sensitivity"))
        .and_then(|n| n.as_f64())
        .unwrap_or(1.2) as f32;
    let invert_y =
        settings.as_ref().and_then(|state| state.get("invertY")) == Some(serde_json::json!(true));
    let direction = direction.normalize() * Vec2::new(1., if invert_y { -1. } else { 1. });
    let previous_readout = (flight.drone_position * 10.).round();
    flight.drone_position = (flight.drone_position + direction * speed * time.delta_secs())
        .clamp(Vec2::new(-3.6, -1.1), Vec2::new(3.6, 1.1));
    let position = flight.drone_position;
    drone.translation = DRONE_HOME + Vec3::new(position.x, 0., -position.y);

    let readout = (position * 10.).round();
    if readout == previous_readout {
        return;
    }
    let x = serde_json::json!(readout.x as i32);
    let y = serde_json::json!(readout.y as i32);
    if let Some(state) = registry.state(panels.dashboard) {
        state.set("droneX", x.clone());
        state.set("droneY", y.clone());
    }
    if let Some(hud) = hud {
        hud.state().set("droneX", x);
        hud.state().set("droneY", y);
    }
}

fn gameplay_occluder_click(
    mut raycast: bevy::picking::mesh_picking::ray_cast::MeshRayCast,
    blockers: Query<(), With<GameTarget>>,
    mut window_events: MessageReader<WindowEvent>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<SoliteWorldCamera>>,
    mut cursor: Local<Option<Vec2>>,
    mut flight: ResMut<FlightState>,
    registry: NonSend<SoliteWorldRegistry>,
    panels: Res<Panels>,
    hud: NonSend<SoliteUi>,
) {
    let Ok((window_id, _window)) = windows.single() else {
        return;
    };
    for event in window_events.read() {
        match event {
            WindowEvent::CursorMoved(e) if e.window == window_id => *cursor = Some(e.position),
            WindowEvent::MouseButtonInput(e)
                if e.window == window_id
                    && e.button == MouseButton::Left
                    && e.state == ButtonState::Pressed =>
            {
                let Some(position) = *cursor else {
                    continue;
                };
                if position.x >= HUD_RECT.x as f32
                    && position.x < (HUD_RECT.x + HUD_RECT.width) as f32
                    && position.y >= HUD_RECT.y as f32
                    && position.y < (HUD_RECT.y + HUD_RECT.height) as f32
                {
                    continue;
                }
                let Some((camera, transform)) = cameras.iter().next() else {
                    continue;
                };
                let Ok(ray) = camera.viewport_to_world(transform, position) else {
                    continue;
                };
                if !raycast
                    .cast_ray(ray, &default())
                    .first()
                    .is_some_and(|(entity, _)| blockers.contains(*entity))
                {
                    continue;
                }
                flight.occluded_clicks += 1;
                flight.score += 10;
                if let Some(state) = registry.state(panels.dashboard) {
                    state.set("score", serde_json::json!(flight.score));
                }
                hud.state().set("score", serde_json::json!(flight.score));
                hud.state()
                    .set("occludedClicks", serde_json::json!(flight.occluded_clicks));
                hud.state().set("passthrough", serde_json::json!(true));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn wasd_moves_drone_while_held_without_a_mounted_hud() {
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_millis(100));
        let mut app = App::new();
        app.insert_resource(time)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<FlightState>()
            .insert_resource(Panels {
                dashboard: Entity::PLACEHOLDER,
                settings: Entity::PLACEHOLDER,
            })
            .insert_non_send(SoliteWorldRegistry::default())
            .add_systems(Update, move_drone);
        let drone = app
            .world_mut()
            .spawn((Drone, Transform::from_translation(DRONE_HOME)))
            .id();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::KeyD);
        keys.clear_just_pressed(KeyCode::KeyW);
        keys.clear_just_pressed(KeyCode::KeyD);
        app.update();
        let after = app.world().get::<Transform>(drone).unwrap().translation;
        assert!(after.x > DRONE_HOME.x && after.z < DRONE_HOME.z);

        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyS);
        keys.press(KeyCode::KeyA);
        keys.release(KeyCode::KeyS);
        keys.release(KeyCode::KeyA);
        app.update();
        let returned = app.world().get::<Transform>(drone).unwrap().translation;
        assert!(returned.distance(DRONE_HOME) < 0.0001);
    }
}
