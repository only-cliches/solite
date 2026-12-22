// Demonstrates `<img>` loading: static image, broken image with `onError`,
// and a dynamic `src` swap driven by a JS button.
//
// Test PNGs are synthesised in memory via the `image` crate (a dev-dep) and
// registered with `Instance::register_image_bytes` so they never touch the
// filesystem. Run with `cargo run --example images --features winit,capture,jsx-compiler`.

use std::path::PathBuf;
use std::sync::Arc;

#[path = "common/gpu.rs"]
mod gpu;

#[cfg(feature = "jsx-compiler")]
use solite::compile_component_source;
use solite::{
    Instance, InstanceConfig,
    capture::{capture_path_from_cli, capture_texture_to_png},
    gpu::{BlitDraw, present_to_surface},
};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

// The component:
//   - a "valid" img registered in memory via register_image_bytes
//   - a "broken" img with onError that swaps a label to "load failed"
//   - a "dynamic" img whose src is toggled by a button between red and blue
//
// Images use the `solite-image://` scheme so they're served from the
// in-memory registry without touching the filesystem.
const VALID_URL: &str = "solite-image://valid";
const RED_URL: &str = "solite-image://red";
const BLUE_URL: &str = "solite-image://blue";
const BROKEN_URL: &str = "solite-image://broken"; // intentionally never registered

#[derive(serde::Deserialize)]
#[serde(tag = "name", content = "payload", rename_all = "camelCase")]
enum ImageEvent {
    Loaded { which: String },
    Failed { which: String },
}

impl solite::FromUiEvent for ImageEvent {}

const COMPONENT: &str = r#"
import { createEventBridge } from "solite-runtime";
const events = createEventBridge();

function App() {
  globalThis.state = globalThis.state || {};
  const showRed = Boolean(globalThis.state.showRed);
  const labelText = globalThis.state.labelText || "waiting…";

  return (
    <div class="root">
      <img
        class="tile"
        src={globalThis.__OX_VALID_URL}
        onLoad={() => {
          events.emit({ name: "loaded", payload: { which: "valid" } });
        }}
      />

      <img
        class="tile broken"
        src={globalThis.__OX_BROKEN_URL}
        onError={() => {
          events.emit({ name: "failed", payload: { which: "broken" } });
          globalThis.state.labelText = "load failed";
        }}
      />

      <div class="label">{labelText}</div>

      <img
        class="tile"
        src={showRed ? globalThis.__OX_RED_URL : globalThis.__OX_BLUE_URL}
        onLoad={() => {
          events.emit({ name: "loaded", payload: { which: "dynamic" } });
        }}
      />

      <button
        class="swap"
        onClick={() => {
          globalThis.state.showRed = !showRed;
        }}
      >
        Swap colour
      </button>
    </div>
  );
}

export default App;
"#;

const CSS: &str = r#"
.root { display: flex; flex-direction: row; align-items: center; gap: 16px; padding: 16px; }
.tile { width: 64px; height: 64px; border: 2px solid #444; background: #ddd; }
.tile.broken { border-color: #c33; }
.label { font-family: system-ui, sans-serif; font-size: 14px; color: #333; }
.swap { padding: 4px 10px; }
"#;

fn synth_png_bytes(rgba: [u8; 4]) -> Vec<u8> {
    use image::{ImageBuffer, Rgba};
    let img = ImageBuffer::from_fn(64, 64, |_, _| Rgba(rgba));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode PNG");
    buf.into_inner()
}

struct AppState {
    redraw_proxy: winit::event_loop::EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    instance: Option<Instance>,
    /// Library-provided winit translation layer. Forwards every
    /// `WindowEvent` straight into the instance — keyboard, mouse,
    /// wheel, modifier tracking, cursor tracking are all handled.
    bridge: solite::winit::WinitBridge,
    events: Option<tokio::sync::mpsc::UnboundedReceiver<solite::Event>>,
    gpu: Option<Gpu>,
    capture_path: Option<PathBuf>,
    capture_done: bool,
    valid_png: Vec<u8>,
    red_png: Vec<u8>,
    blue_png: Vec<u8>,
}

type Gpu = gpu::Gpu;

impl ApplicationHandler<()> for AppState {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, (): ()) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("solite — images")
            .with_inner_size(winit::dpi::LogicalSize::new(400u32, 200u32));
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));

        let gpu = pollster::block_on(gpu::init_gpu(window.clone(), "solite-images-device"));
        // Let the bridge own the scale factor so pointer events and resizes are
        // converted physical→logical in the library, not here.
        self.bridge.set_scale_factor(window.scale_factor());

        // Bake the URL constants into JS globals before the component evals.
        let preamble = format!(
            "globalThis.__OX_VALID_URL = {VALID_URL:?};\n\
             globalThis.__OX_RED_URL = {RED_URL:?};\n\
             globalThis.__OX_BLUE_URL = {BLUE_URL:?};\n\
             globalThis.__OX_BROKEN_URL = {BROKEN_URL:?};\n"
        );
        let component_source = format!("{preamble}\n{COMPONENT}");
        let component = compile_image_component_source(&component_source);

        // Register in-memory PNGs before mount so the fetch triggered during
        // component construction finds them. The broken URL is intentionally
        // omitted so the img element triggers its onError handler.
        let (instance, events) = Instance::new(
            InstanceConfig {
                width: 400,
                height: 200,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![CSS.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![
                    (VALID_URL.to_string(), self.valid_png.clone()),
                    (RED_URL.to_string(), self.red_png.clone()),
                    (BLUE_URL.to_string(), self.blue_png.clone()),
                ],
                scale_factor: self.bridge.scale_factor(),
            },
            &component,
        )
        .expect("create instance");

        let proxy = self.redraw_proxy.clone();
        instance.set_redraw_callback(move || {
            let _ = proxy.send_event(());
        });

        self.window = Some(window.clone());
        self.gpu = Some(gpu);
        self.instance = Some(instance);
        self.events = Some(events);
        window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                let (Some(instance), Some(gpu)) = (self.instance.as_mut(), self.gpu.as_mut())
                else {
                    return;
                };

                // Drain JS-emitted events so onLoad / onError outcomes
                // print to stdout.
                if let Some(rx) = self.events.as_mut() {
                    while let Ok(ev) = rx.try_recv() {
                        match ev.decode::<ImageEvent>() {
                            Ok(ImageEvent::Loaded { which }) => {
                                println!("[js event] loaded {which}")
                            }
                            Ok(ImageEvent::Failed { which }) => {
                                println!("[js event] failed {which}")
                            }
                            Err(error) => eprintln!("Invalid image event: {error}"),
                        }
                    }
                }

                let resizing = self
                    .window
                    .as_ref()
                    .is_some_and(|window| gpu.resize_for_frame(window));
                let tick = instance.tick();
                if tick.needs_paint || resizing {
                    let view = instance.render().clone();
                    let capture_path = self.capture_path.take();
                    if let Some(path) = capture_path {
                        match capture_texture_to_png(
                            &gpu.device,
                            &gpu.queue,
                            &instance.texture(),
                            &path,
                        ) {
                            Ok(()) => {
                                println!("Captured frame to {}", path.display());
                                self.capture_done = true;
                            }
                            Err(err) => {
                                eprintln!("Failed to capture frame: {err}");
                                self.capture_path = Some(path);
                            }
                        }
                    }
                    let need_redraw = present_to_surface(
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
                    );
                    if need_redraw {
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                }
                if tick.jobs_pending {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                if self.capture_done {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(window) = self.window.as_ref() {
                    self.bridge.set_scale_factor(window.scale_factor());
                }
                let (logical_w, logical_h) = self.bridge.to_logical_size(size.width, size.height);
                if let Some(instance) = self.instance.as_mut() {
                    instance.resize_with_scale_factor(
                        logical_w,
                        logical_h,
                        self.bridge.scale_factor(),
                    );
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(instance) = self.instance.as_mut() {
                    use winit::event::ElementState;
                    let btn = match button {
                        winit::event::MouseButton::Left => solite::MouseButton::Left,
                        winit::event::MouseButton::Right => solite::MouseButton::Right,
                        _ => return,
                    };
                    let ev = match state {
                        ElementState::Pressed => solite::MouseEvent::Down {
                            x: 220.0,
                            y: 130.0,
                            button: btn,
                        },
                        ElementState::Released => solite::MouseEvent::Up {
                            x: 220.0,
                            y: 130.0,
                            button: btn,
                        },
                    };
                    let _ = instance.dispatch_mouse(220.0, 130.0, ev);
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            other => {
                if let (Some(instance), Some(window)) =
                    (self.instance.as_mut(), self.window.as_ref())
                {
                    let bridge_result = self.bridge.handle_for_window(window, instance, &other);
                    if bridge_result.needs_redraw || bridge_result.jobs_pending {
                        window.request_redraw();
                    }
                    if bridge_result.close_requested {
                        event_loop.exit();
                    }
                }
            }
        }
    }
}

fn main() {
    let event_loop = EventLoop::<()>::with_user_event()
        .build()
        .expect("event loop");
    let mut app = AppState {
        redraw_proxy: event_loop.create_proxy(),
        window: None,
        instance: None,
        bridge: solite::winit::WinitBridge::new(),
        events: None,
        gpu: None,
        capture_path: capture_path_from_cli(),
        capture_done: false,
        valid_png: synth_png_bytes([0x33, 0xaa, 0x33, 0xff]),
        red_png: synth_png_bytes([0xcc, 0x33, 0x33, 0xff]),
        blue_png: synth_png_bytes([0x33, 0x66, 0xcc, 0xff]),
    };
    event_loop.run_app(&mut app).expect("run");
}

#[cfg(feature = "jsx-compiler")]
fn compile_image_component_source(component_source: &str) -> String {
    compile_component_source(std::path::Path::new("App.jsx"), component_source)
        .expect("JSX compile failed")
}

#[cfg(not(feature = "jsx-compiler"))]
fn compile_image_component_source(_component_source: &str) -> String {
    panic!("images example requires the `jsx-compiler` feature");
}
