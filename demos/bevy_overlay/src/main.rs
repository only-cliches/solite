//! A Solid UI composited over a Bevy 3D scene.
//!
//! `cargo run -p solite-bevy-demo`

use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use solite::bevy::{
    OverlayRect, SoliteCamera, SoliteEvent, SoliteLiveResizePlugin, SolitePlugin, SoliteUi,
};

#[derive(serde::Deserialize)]
#[serde(tag = "name", content = "payload", rename_all = "camelCase")]
enum UiEvent {
    Increment,
}

impl solite::FromUiEvent for UiEvent {}

const UI: &str = r#"
import { createEventBridge } from "solite-runtime";
const events = createEventBridge();

function App() {
  return <div class="panel">
    <h2>Solite + Bevy</h2>
    <p>Button presses: {() => globalThis.state.count}</p>
    <button onClick={() => events.emit({ name: "increment" })}>Increment</button>
  </div>;
}
export default App;
"#;

const CSS: &str = r#"
.panel { color: white; background: #172633e6; padding: 20px; font-size: 18px; }
button { padding: 8px 14px; background: #41977d; color: white; border: 0; }
"#;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(SoliteLiveResizePlugin)
        .add_plugins(
            SolitePlugin::from_jsx("overlay.tsx", UI)
                .expect("compile overlay")
                .with_stylesheet(CSS)
                .with_initial_state(serde_json::json!({"count": 0}))
                .with_rect(OverlayRect {
                    x: 24,
                    y: 24,
                    width: 300,
                    height: 180,
                }),
        )
        .add_systems(Startup, setup)
        .add_systems(Update, update_count)
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        Transform::from_xyz(0.0, 2.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
        SoliteCamera,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(2.0, 2.0, 2.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.15, 0.5, 0.8))),
    ));
    commands.spawn((
        PointLight {
            intensity: 4_000_000.0,
            ..default()
        },
        Transform::from_xyz(4.0, 6.0, 5.0),
    ));
}

fn update_count(
    ui: NonSend<SoliteUi>,
    mut events: MessageReader<SoliteEvent>,
    mut count: Local<u32>,
) {
    for event in events.read() {
        if matches!(event.0.decode::<UiEvent>(), Ok(UiEvent::Increment)) {
            *count += 1;
            ui.state().set("count", serde_json::json!(*count));
        }
    }
}
