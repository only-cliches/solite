use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "common/gpu.rs"]
mod gpu;

use solite::gpu::{BlitDraw, present_to_surface};
use solite::winit::{WinitBridge, WinitForward};
use solite::{Instance, InstanceConfig, gamepad::GamepadPoller};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const SETTINGS_CSS: &str = r#"
* { box-sizing: border-box; }
.screen { width: 100%; height: 100%; padding: 36px; color: #eff8ff; background: #111722; font-family: system-ui, sans-serif; }
header { margin-bottom: 24px; color: #79d9c4; font-size: 14px; letter-spacing: 2px; }
h1 { margin: 0 0 18px; font-size: 32px; }
p { color: #aebdca; }
.panel { width: 520px; padding: 24px; border: 1px solid #3d4b5d; border-radius: 18px; background: #1d2734; }
.row { display: flex; align-items: center; justify-content: space-between; gap: 20px; margin: 12px 0; padding: 12px; border-radius: 10px; background: #283545; }
button { min-width: 150px; padding: 12px 16px; border: 1px solid #70859b; border-radius: 9px; color: #f4fbff; background: #34465b; font-size: 16px; }
button:focus, button:focus-visible { outline: 3px solid #78e2cc; outline-offset: 3px; }
button:hover { background: #435c73; }
.control { min-width: 180px; padding: 10px; border: 1px solid #70859b; border-radius: 8px; color: #f4fbff; background: #283545; }
.range { width: 220px; accent-color: #78e2cc; }
.display-layer { z-index: 1; }
.advanced-layer { z-index: 2; }
.value { color: #78e2cc; font-variant-numeric: tabular-nums; }
.overlay { position: fixed; inset: 0; display: flex; align-items: center; justify-content: center; background: rgba(4, 8, 14, .78); }
.dialog { width: 440px; padding: 26px; border: 1px solid #71859a; border-radius: 18px; background: #202c3a; box-shadow: 0 18px 60px #0009; }
.dialog h2 { margin-top: 0; }
.hint { margin-top: 18px; color: #8497aa; font-size: 13px; }
"#;

const SETTINGS_TSX: &str = r#"
import { createSignal, Show } from "solite-runtime";

function App() {
  const [dialog, setDialog] = createSignal("");
  const [music, setMusic] = createSignal(true);
  const [quality, setQuality] = createSignal("High");
  const [volume, setVolume] = createSignal(72);
  const changeDialog = value => { setDialog(value); globalThis.state.demoDialog = value; };
  const changeVolume = value => { setVolume(value); globalThis.state.volumeValue = value; };
  const cancel = () => changeDialog("");
  globalThis.state.demoDialog = dialog();
  globalThis.state.volumeValue = volume();
  return (
    <main class="screen">
      <header>GRID RUNNER / CONTROLLER SETTINGS</header>
      <h1>Settings</h1>
      <p>Use the D-pad or left stick. South selects; East returns.</p>
      <section class="panel">
        <div class="row"><label for="master-volume">Master volume</label><span class="value">{() => `${volume()}%`}</span></div>
        <div class="row"><input id="master-volume" class="control range" type="range" min="0" max="100" step="1" value={String(volume())} autofocus onFocus={() => globalThis.state.focusedId = "master-volume"} onInput={event => changeVolume(Number(event.value))} /></div>
        <div class="row"><label for="music-toggle">Music</label><input id="music-toggle" class="control" type="checkbox" checked={music()} onFocus={() => globalThis.state.focusedId = "music-toggle"} onInput={event => setMusic(event.checked)} /></div>
        <div class="row"><label for="graphics-quality">Graphics</label><select id="graphics-quality" class="control" value={quality()} onFocus={() => globalThis.state.focusedId = "graphics-quality"} onChange={event => setQuality(event.value)}><option value="High">High</option><option value="Medium">Medium</option><option value="Low">Low</option></select></div>
        <div class="row"><button id="display-settings" onFocus={() => globalThis.state.focusedId = "display-settings"} onClick={() => changeDialog("display")}>Display settings</button><button onClick={() => changeDialog("confirm")}>Restore defaults…</button></div>
      </section>
      <div class="hint">D-pad / stick: navigate · South: submit · East: cancel</div>
      <Show when={dialog() === "display" || dialog() === "advanced"}>
        <div class="overlay display-layer"><section class="dialog" role="dialog" modal onCancel={cancel}>
          <h2>Display</h2><p>Nested settings dialog</p>
          <div class="row"><label for="dialog-quality">Quality</label><select id="dialog-quality" class="control" value={quality()} onFocus={() => globalThis.state.focusedId = "dialog-quality"} onChange={event => setQuality(event.value)}><option value="High">High</option><option value="Medium">Medium</option><option value="Low">Low</option></select></div>
          <button id="advanced-open" onFocus={() => globalThis.state.focusedId = "advanced-open"} onClick={() => changeDialog("advanced")}>Advanced…</button>
          <button onClick={cancel}>Back</button>
        </section></div>
      </Show>
      <Show when={dialog() === "advanced"}>
        <div class="overlay advanced-layer"><section class="dialog" role="dialog" modal onCancel={() => changeDialog("display")}>
          <h2>Advanced display</h2><p>Choose the detail level.</p>
          <div class="row"><label for="texture-quality">Texture quality</label><select id="texture-quality" class="control" value={quality()} onFocus={() => globalThis.state.focusedId = "texture-quality"} onChange={event => setQuality(event.value)}><option value="High">High</option><option value="Medium">Medium</option><option value="Low">Low</option></select></div>
          <button onClick={() => changeDialog("display")}>Back</button>
        </section></div>
      </Show>
      <Show when={dialog() === "confirm"}>
        <div class="overlay"><section class="dialog" role="dialog" modal onCancel={cancel}>
          <h2>Restore defaults?</h2><p>This resets volume, music, and graphics options.</p>
          <button onClick={() => { changeVolume(72); setMusic(true); setQuality("High"); cancel(); }}>Restore</button>
          <button onClick={cancel}>Keep settings</button>
        </section></div>
      </Show>
    </main>
  );
}
export default App;
"#;

struct App {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    instance: Option<Instance>,
    bridge: WinitBridge,
    gamepad: Option<GamepadPoller>,
    last_frame: Instant,
}

type Gpu = gpu::Gpu;

impl Default for App {
    fn default() -> Self {
        Self {
            window: None,
            gpu: None,
            instance: None,
            bridge: WinitBridge::default(),
            gamepad: None,
            last_frame: Instant::now(),
        }
    }
}

impl ApplicationHandler for App {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(16),
        ));
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Solite Controller Settings")
                        .with_inner_size(winit::dpi::LogicalSize::new(960, 720)),
                )
                .expect("create window"),
        );
        let gpu = pollster::block_on(gpu::init_gpu(window.clone(), "solite-controller-settings"));
        self.bridge.set_scale_factor(window.scale_factor());
        let component = solite::compile_component_source(
            std::path::Path::new("examples/controller_settings.tsx"),
            SETTINGS_TSX,
        )
        .expect("compile controller settings component");
        let (mut instance, _) = Instance::new(
            InstanceConfig {
                width: 960,
                height: 720,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![SETTINGS_CSS.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: 1.0,
            },
            &component,
        )
        .expect("create controller settings UI");
        let _ = instance.tick();
        match GamepadPoller::new() {
            Ok(gamepad) => self.gamepad = Some(gamepad),
            Err(error) => eprintln!("gamepad initialization failed: {error}"),
        }
        self.window = Some(window.clone());
        self.gpu = Some(gpu);
        self.instance = Some(instance);
        window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !self.window.as_ref().is_some_and(|window| window.id() == id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = now.duration_since(self.last_frame).as_secs_f32();
                self.last_frame = now;
                if let (Some(instance), Some(gpu)) = (self.instance.as_mut(), self.gpu.as_mut()) {
                    if let Some(gamepad) = self.gamepad.as_mut() {
                        for action in gamepad.poll(dt) {
                            let _ = instance.dispatch_navigation(action);
                        }
                    }
                    let resizing = self
                        .window
                        .as_ref()
                        .is_some_and(|window| gpu.resize_for_frame(window));
                    let tick = instance.tick();
                    if tick.needs_paint || resizing {
                        let view = instance.render().clone();
                        if present_to_surface(
                            &gpu.device,
                            &gpu.queue,
                            &gpu.surface,
                            &gpu.config,
                            &gpu.blit,
                            &[BlitDraw {
                                view,
                                x: 0,
                                y: 0,
                                width: gpu.config.width,
                                height: gpu.config.height,
                            }],
                        ) {
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                    }
                    if tick.jobs_pending {
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(window) = &self.window {
                    self.bridge.set_scale_factor(window.scale_factor());
                }
                let (width, height) = self.bridge.to_logical_size(size.width, size.height);
                if let Some(instance) = self.instance.as_mut() {
                    instance.resize_with_scale_factor(width, height, self.bridge.scale_factor());
                }
            }
            other => {
                if let (Some(instance), Some(window)) =
                    (self.instance.as_mut(), self.window.as_ref())
                {
                    let forward: WinitForward =
                        self.bridge.handle_for_window(window, instance, &other);
                    if forward.needs_redraw || forward.jobs_pending {
                        window.request_redraw();
                    }
                }
            }
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("create event loop");
    event_loop
        .run_app(&mut App::default())
        .expect("run controller settings example");
}

#[cfg(test)]
mod tests {
    use super::*;
    use solite::NavigationAction;
    use solite::gpu::GpuContext;

    #[test]
    fn navigation_opens_nested_dialogs_and_restores_focus() {
        let gpu = pollster::block_on(GpuContext::headless()).expect("headless GPU");
        let source = solite::compile_component_source(
            std::path::Path::new("examples/controller_settings.tsx"),
            SETTINGS_TSX,
        )
        .expect("compile settings UI");
        let (mut instance, _) = Instance::new(
            InstanceConfig {
                width: 960,
                height: 720,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![SETTINGS_CSS.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: 1.0,
            },
            &source,
        )
        .expect("create settings UI");
        instance.tick();
        let _ = instance.render();

        assert_eq!(
            instance.state().get("focusedId"),
            Some(serde_json::json!("master-volume"))
        );
        instance
            .dispatch_navigation(NavigationAction::Right)
            .unwrap();
        assert_eq!(
            instance.state().get("volumeValue"),
            Some(serde_json::json!(73))
        );

        for _ in 0..8 {
            if instance.state().get("focusedId") == Some(serde_json::json!("display-settings")) {
                break;
            }
            instance
                .dispatch_navigation(NavigationAction::Next)
                .unwrap();
        }
        assert_eq!(
            instance.state().get("focusedId"),
            Some(serde_json::json!("display-settings"))
        );
        instance
            .dispatch_navigation(NavigationAction::Submit)
            .unwrap();
        assert_eq!(
            instance.state().get("demoDialog"),
            Some(serde_json::json!("display"))
        );

        for _ in 0..8 {
            if instance.state().get("focusedId") == Some(serde_json::json!("advanced-open")) {
                break;
            }
            instance
                .dispatch_navigation(NavigationAction::Next)
                .unwrap();
        }
        assert_eq!(
            instance.state().get("focusedId"),
            Some(serde_json::json!("advanced-open"))
        );
        instance
            .dispatch_navigation(NavigationAction::Submit)
            .unwrap();
        assert_eq!(
            instance.state().get("demoDialog"),
            Some(serde_json::json!("advanced"))
        );

        instance
            .dispatch_navigation(NavigationAction::Cancel)
            .unwrap();
        assert_eq!(
            instance.state().get("demoDialog"),
            Some(serde_json::json!("display"))
        );
        assert_eq!(
            instance.state().get("focusedId"),
            Some(serde_json::json!("advanced-open"))
        );
        instance
            .dispatch_navigation(NavigationAction::Cancel)
            .unwrap();
        assert_eq!(
            instance.state().get("demoDialog"),
            Some(serde_json::json!(""))
        );
        assert_eq!(
            instance.state().get("focusedId"),
            Some(serde_json::json!("display-settings"))
        );
    }
}
