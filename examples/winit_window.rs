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

// Simple M1-style example: 200×200 Solid + Blitz rendering into a winit window.
const HELLO_COMPONENT: &str = r#"

function App() {
  return <div class="hello">Hello from Solid</div>;
}

export default App;
"#;

const HELLO_CSS: &str = r#"
.hello {
    width: 100%;
    height: 100%;
    background: #008000;
    color: #ffffff;
    padding: 12px;
    font-size: 24px;
    font-family: system-ui, sans-serif;
}
.hello:hover  { background: #006400; }
.hello:active { background: #003c00; }
"#;

struct App {
    redraw_proxy: winit::event_loop::EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    instance: Option<Instance>,
    gpu: Option<Gpu>,
    capture_path: Option<PathBuf>,
    capture_done: bool,
}

type Gpu = gpu::Gpu;

impl ApplicationHandler<()> for App {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, (): ()) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("solite: winit window")
            .with_inner_size(winit::dpi::LogicalSize::new(200u32, 200u32));
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));
        let gpu = pollster::block_on(gpu::init_gpu(window.clone(), "solite-winit-device"));
        let component = compile_winit_component_source(HELLO_COMPONENT);

        let (instance, _events) = Instance::new(
            InstanceConfig {
                width: 200,
                height: 200,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![HELLO_CSS.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: window.scale_factor(),
            },
            &component,
        )
        .expect("create instance");

        let proxy = self.redraw_proxy.clone();
        instance.set_redraw_callback(move || {
            let _ = proxy.send_event(());
        });

        self.window = Some(window);
        self.gpu = Some(gpu);
        self.instance = Some(instance);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                let (Some(instance), Some(gpu)) = (self.instance.as_mut(), self.gpu.as_ref())
                else {
                    return;
                };
                let capture_path = self.capture_path.take();
                let tick = instance.tick();
                if tick.needs_paint {
                    let view = instance.render().clone();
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

fn main() {
    let event_loop = EventLoop::<()>::with_user_event()
        .build()
        .expect("event loop");
    let mut app = App {
        redraw_proxy: event_loop.create_proxy(),
        window: None,
        instance: None,
        gpu: None,
        capture_path: capture_path_from_cli(),
        capture_done: false,
    };
    event_loop.run_app(&mut app).expect("run");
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
fn compile_winit_component_source(component_source: &str) -> String {
    compile_component_source(std::path::Path::new("App.jsx"), component_source)
        .expect("JSX compile failed")
}

#[cfg(not(feature = "jsx-compiler"))]
fn compile_winit_component_source(_component_source: &str) -> String {
    panic!("winit_window example requires the `jsx-compiler` feature");
}
