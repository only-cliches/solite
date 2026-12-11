// Demonstrates runtime custom-font registration.
//
// Loads the Mozilla "bullet" OTF — a tiny (~5 KB) font bundled with blitz —
// and registers it under the family name "SoliteBullet". The rendered text
// uses CSS `font-family: 'SoliteBullet'` so all glyphs render from the
// registered file. The font has very few code points (mostly bullets and a
// box character `\u{2610}` we use here), but that's enough to demonstrate
// the registration round-trip without depending on system fonts.

use std::path::PathBuf;
use std::sync::Arc;

#[path = "common/gpu.rs"]
mod gpu;

#[cfg(feature = "jsx-compiler")]
use solite::compile_component_source;
use solite::{
    FontFormat, Instance, InstanceConfig,
    capture::{capture_path_from_cli, capture_texture_to_png},
    gpu::{BlitDraw, present_to_surface},
};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

/// The Mozilla bullet font shipped with blitz. The path is fixed in this
/// repo so we can include the bytes at compile time.
const BULLET_FONT_BYTES: &[u8] =
    include_bytes!("../vendor/blitz/packages/blitz-dom/assets/moz-bullet-font.otf");

const COMPONENT: &str = r#"

function App() {
  return (
    <div class="root">
      <p class="label">Glyphs from a host-registered font:</p>
      <p class="custom">• ‣ ◦ ■ ☐</p>
    </div>
  );
}

export default App;
"#;

const CSS: &str = r#"
.root { padding: 16px; background: #fafafa; }
.label { font-family: system-ui, sans-serif; font-size: 14px; color: #333; }
.custom { font-family: 'SoliteBullet'; font-size: 48px; color: #222; letter-spacing: 8px; }
"#;

struct AppState {
    redraw_proxy: winit::event_loop::EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    instance: Option<Instance>,
    gpu: Option<Gpu>,
    capture_path: Option<PathBuf>,
    capture_done: bool,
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
            .with_title("solite — custom font")
            .with_inner_size(winit::dpi::LogicalSize::new(480u32, 200u32));
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));
        let gpu = pollster::block_on(gpu::init_gpu(window.clone(), "solite-custom-font-device"));

        let component = compile_custom_font_component_source(COMPONENT);
        let (mut instance, _events) = Instance::new(
            InstanceConfig {
                width: 480,
                height: 200,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![CSS.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: window.scale_factor(),
            },
            &component,
        )
        .expect("create instance");

        // Register the font AFTER the instance is mounted. The synthetic
        // @font-face rule + NetProvider fetch resolve synchronously, and
        // the next `resolve()` (called from `render()`) reflows any text
        // that should now match it.
        let _id = instance.register_font_bytes(
            "SoliteBullet",
            BULLET_FONT_BYTES.to_vec(),
            FontFormat::Opentype,
        );

        let proxy = self.redraw_proxy.clone();
        instance.set_redraw_callback(move || {
            let _ = proxy.send_event(());
        });

        self.window = Some(window.clone());
        self.gpu = Some(gpu);
        self.instance = Some(instance);
        window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                let (Some(instance), Some(gpu)) = (self.instance.as_mut(), self.gpu.as_ref())
                else {
                    return;
                };
                let tick = instance.tick();
                if tick.needs_paint {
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
                if let (Some(instance), Some(gpu)) = (self.instance.as_mut(), self.gpu.as_mut()) {
                    gpu.config.width = size.width.max(1);
                    gpu.config.height = size.height.max(1);
                    gpu.surface.configure(&gpu.device, &gpu.config);
                    let scale_factor = self
                        .window
                        .as_ref()
                        .map_or(1.0, |window| window.scale_factor());
                    let (logical_width, logical_height) =
                        physical_to_logical_size(size.width, size.height, scale_factor);
                    instance.resize_with_scale_factor(logical_width, logical_height, scale_factor);
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }
}

fn physical_to_logical_size(width: u32, height: u32, scale_factor: f64) -> (u32, u32) {
    let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (
        ((width as f64) / scale_factor).round().max(1.0) as u32,
        ((height as f64) / scale_factor).round().max(1.0) as u32,
    )
}

#[cfg(feature = "jsx-compiler")]
fn compile_custom_font_component_source(component_source: &str) -> String {
    compile_component_source(std::path::Path::new("custom_font.jsx"), component_source)
        .expect("JSX compile failed")
}

#[cfg(not(feature = "jsx-compiler"))]
fn compile_custom_font_component_source(_component_source: &str) -> String {
    panic!("custom_font example requires the `jsx-compiler` feature");
}

fn main() {
    let event_loop = EventLoop::<()>::with_user_event()
        .build()
        .expect("event loop");
    let mut app = AppState {
        redraw_proxy: event_loop.create_proxy(),
        window: None,
        instance: None,
        gpu: None,
        capture_path: capture_path_from_cli(),
        capture_done: false,
    };
    event_loop.run_app(&mut app).expect("run");
}
