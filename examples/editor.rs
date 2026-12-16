//! Native multi-field editor demo for Solite's text input and IME bridge.
//!
//! Run with `cargo run --example editor --features 'winit jsx-compiler'`.
//! The winit bridge forwards Ime::Preedit / Ime::Commit and updates the native
//! candidate cursor after every focus, key, pointer, or composition event.

use std::sync::Arc;

#[path = "common/clipboard.rs"]
mod clipboard;

#[path = "common/gpu.rs"]
mod gpu;

use solite::{
    Instance, InstanceConfig,
    gpu::{BlitDraw, present_to_surface},
    winit::WinitBridge,
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

const SOURCE: &str = r#"
function App() {
  const setValue = (key, event) => { globalThis.state[key] = event.value; };
  return <div class="editor">
    <h1>Solite native text input</h1>
    <p>Click a field to type, or right-click for cut, copy, and paste.</p>
    <label>Player name
      <input class="field" type="text" value={globalThis.state.playerName || ""}
        placeholder="Name with emoji or native script" onInput={event => setValue("playerName", event)} />
    </label>
    <label>Login email
      <input class="field" type="email" value={globalThis.state.login || ""}
        placeholder="name@example.com" onInput={event => setValue("login", event)} />
    </label>
    <label>Password
      <input class="field" type="password" value={globalThis.state.password || ""}
        placeholder="Password input" onInput={event => setValue("password", event)} />
    </label>
    <label>Search
      <input class="field" type="search" value={globalThis.state.search || ""}
        placeholder="Search players or messages" onInput={event => setValue("search", event)} />
    </label>
    <label>Chat message
      <textarea class="field notes" value={globalThis.state.chat || ""}
        placeholder="Write a chat message" onInput={event => setValue("chat", event)} />
    </label>
    <label>Multiline notes
      <textarea class="field notes" value={globalThis.state.notes || ""}
        placeholder="Compose several lines here" onInput={event => setValue("notes", event)} />
    </label>
    <small>Text state uses UTF-8 byte offsets; native IME composition stays marked until committed.</small>
  </div>;
}
export default App;
"#;

const CSS: &str = r#"
.editor { width: 100%; height: 100%; box-sizing: border-box; overflow: auto; padding: 24px 32px; background: #171a25; color: #eef1ff; font: 16px system-ui; }
h1 { margin: 0 0 8px; font-size: 26px; }
p { color: #aeb6d2; margin: 0 0 20px; }
label { display: block; margin: 12px 0; color: #c6cee7; }
.field { display: block; box-sizing: border-box; width: 100%; margin-top: 6px; padding: 10px 12px; border: 1px solid #424960; border-radius: 7px; background: #232838; color: #fff; font: 16px system-ui; }
.field:focus { outline: 2px solid #81adff; }
.notes { min-height: 120px; resize: vertical; }
small { color: #8e98b7; }
"#;

struct Gpu(gpu::Gpu);

struct App {
    proxy: winit::event_loop::EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    instance: Option<Instance>,
    gpu: Option<Gpu>,
    bridge: WinitBridge,
}

impl ApplicationHandler<()> for App {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, (): ()) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Solite IME and editor demo")
                        .with_inner_size(winit::dpi::LogicalSize::new(900u32, 760u32)),
                )
                .expect("create window"),
        );
        let gpu = pollster::block_on(gpu::init_gpu(window.clone(), "solite-editor-device"));
        self.bridge.set_scale_factor(window.scale_factor());
        let (width, height) = self
            .bridge
            .to_logical_size(gpu.config.width, gpu.config.height);
        let source = solite::compile_component_source(std::path::Path::new("editor.tsx"), SOURCE)
            .expect("compile editor component");
        let (mut instance, _events) = Instance::new(
            InstanceConfig {
                width,
                height,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![CSS.to_owned()],
                document_scroll: false,
                base_url: None,
                initial_state: Some(serde_json::json!({ "playerName": "", "login": "", "password": "", "search": "", "chat": "", "notes": "" })),
                registered_resources: vec![],
                scale_factor: window.scale_factor(),
            },
            &source,
        ).expect("create Solite editor");
        clipboard::install(&mut instance);
        let proxy = self.proxy.clone();
        instance.set_redraw_callback(move || {
            let _ = proxy.send_event(());
        });

        self.window = Some(window);
        self.instance = Some(instance);
        self.gpu = Some(Gpu(gpu));
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let (Some(window), Some(instance), Some(gpu)) = (
            self.window.as_ref(),
            self.instance.as_mut(),
            self.gpu.as_mut(),
        ) else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested) {
            event_loop.exit();
            return;
        }

        let forwarded = self.bridge.handle(instance, &event);
        let showed_menu =
            clipboard::show_context_menu(window, &event, [([0., 0.], &mut *instance)]);
        if let Err(error) = self.bridge.sync_ime_window(window, instance) {
            eprintln!("IME sync failed: {error}");
        }
        if forwarded.needs_redraw || forwarded.jobs_pending || showed_menu {
            window.request_redraw();
        }

        match event {
            WindowEvent::Resized(size) => {
                gpu.0.config.width = size.width.max(1);
                gpu.0.config.height = size.height.max(1);
                gpu.0.surface.configure(&gpu.0.device, &gpu.0.config);
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let tick = instance.tick();
                if tick.needs_paint {
                    let view = instance.render().clone();
                    let redraw = present_to_surface(
                        &gpu.0.device,
                        &gpu.0.queue,
                        &gpu.0.surface,
                        &gpu.0.config,
                        &gpu.0.blit,
                        &[BlitDraw {
                            view,
                            x: 0,
                            y: 0,
                            width: gpu.0.config.width,
                            height: gpu.0.config.height,
                        }],
                    );
                    if redraw {
                        window.request_redraw();
                    }
                }
                if tick.jobs_pending {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let event_loop = EventLoop::<()>::with_user_event()
        .build()
        .expect("event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        proxy: event_loop.create_proxy(),
        window: None,
        instance: None,
        gpu: None,
        bridge: WinitBridge::new(),
    };
    event_loop.run_app(&mut app).expect("run editor demo");
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn headless_device() -> Option<(Arc<wgpu::Device>, Arc<wgpu::Queue>)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .ok()?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("solite-editor-test"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .ok()?;
        Some((Arc::new(device), Arc::new(queue)))
    }

    #[test]
    fn editor_component_compiles_and_mounts() {
        let compiled = solite::compile_component_source(std::path::Path::new("editor.tsx"), SOURCE)
            .expect("compile editor JSX");
        assert!(compiled.contains("textarea"));

        let Some((device, queue)) = pollster::block_on(headless_device()) else {
            eprintln!("skipping editor mount test: no headless wgpu adapter available");
            return;
        };
        let (mut editor, _) = Instance::new(
            InstanceConfig {
                width: 900,
                height: 760,
                device,
                queue,
                stylesheets: vec![CSS.to_owned()],
                document_scroll: false,
                base_url: None,
                initial_state: Some(serde_json::json!({
                    "playerName": "", "login": "", "password": "", "search": "", "chat": "", "notes": ""
                })),
                registered_resources: vec![],
                scale_factor: 1.0,
            },
            &compiled,
        ).expect("mount editor UI");
        let _ = editor.tick();
        assert!(
            editor
                .text_input_state()
                .expect("read initial editor focus")
                .is_none()
        );
    }
}
