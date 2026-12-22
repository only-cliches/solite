mod game;
mod hud;
mod renderer;

use std::sync::Arc;
use web_time::Instant;

use game::{CarState, InputState};
use hud::Hud;
use renderer::GameRenderer;
use solite::gpu::{BlitContext, BlitDraw, GpuError, WindowGpu, WindowSurfaceResize};
use solite::winit::WinitBridge;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

#[cfg(target_arch = "wasm32")]
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys};

type GpuReady = Result<WindowGpu, GpuError>;

struct App {
    gpu_ready: EventLoopProxy<GpuReady>,
    window: Option<Arc<Window>>,
    gpu: Option<WindowGpu>,
    surface_resize: WindowSurfaceResize,
    blit: Option<BlitContext>,
    renderer: Option<GameRenderer>,
    hud: Option<Hud>,
    #[cfg(target_arch = "wasm32")]
    web_keyboard: Option<solite::web_keyboard::WebKeyboard>,
    bridge: WinitBridge,
    input: InputState,
    car: CarState,
    last_frame: Instant,
    fps: f32,
    frame_ms: f32,
    occluded: bool,
    // HUD refresh throttling: the car scene renders at the full display rate,
    // but the telemetry HUD — whose per-frame Vello re-render dominates CPU
    // cost — only repaints `hud_refresh_hz` times/second, reusing the last
    // painted texture in between.
    hud_refresh_hz: f32,
    hud_accum_secs: f32,
    hud_draw_cache: Option<BlitDraw>,
}

impl App {
    fn new(gpu_ready: EventLoopProxy<GpuReady>) -> Self {
        Self {
            gpu_ready,
            window: None,
            gpu: None,
            surface_resize: WindowSurfaceResize::default(),
            blit: None,
            renderer: None,
            hud: None,
            #[cfg(target_arch = "wasm32")]
            web_keyboard: None,
            bridge: WinitBridge::new(),
            input: InputState::default(),
            car: CarState::default(),
            last_frame: Instant::now(),
            fps: 0.0,
            frame_ms: 0.0,
            occluded: false,
            // 30Hz: the per-frame Vello HUD re-render is the dominant CPU cost,
            // and the telemetry overlay doesn't need 60Hz. Tunable via
            // SOLITE_HUD_HZ (lower = cheaper but choppier HUD; the car scene
            // always runs at the full display rate regardless).
            hud_refresh_hz: std::env::var("SOLITE_HUD_HZ")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(30.0),
            hud_accum_secs: 0.0,
            hud_draw_cache: None,
        }
    }

    fn request_redraw(&self) {
        if self.gpu.is_some()
            && !self.occluded
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if let Some(hud) = &mut self.hud {
            hud.pause_painting();
            let (logical_width, logical_height) = self.bridge.to_logical_size(width, height);
            hud.resize(logical_width, logical_height, self.bridge.scale_factor());
            hud.resume_painting();
        }
        // The HUD texture was reallocated; force a repaint next frame.
        self.hud_draw_cache = None;
    }

    fn handle_keyboard(&mut self, event_loop: &ActiveEventLoop, event: &winit::event::KeyEvent) {
        // Some browser keyboards supply a named key without a physical code.
        let code = match event.physical_key {
            PhysicalKey::Code(code) => code,
            PhysicalKey::Unidentified(_) => match event.logical_key {
                Key::Named(NamedKey::ArrowUp) => KeyCode::ArrowUp,
                Key::Named(NamedKey::ArrowDown) => KeyCode::ArrowDown,
                Key::Named(NamedKey::ArrowLeft) => KeyCode::ArrowLeft,
                Key::Named(NamedKey::ArrowRight) => KeyCode::ArrowRight,
                _ => return,
            },
        };
        if !cfg!(target_arch = "wasm32")
            && code == KeyCode::Escape
            && event.state == ElementState::Pressed
        {
            event_loop.exit();
            return;
        }
        if self.input.set_key(code, event.state) {
            self.request_redraw();
        }
    }

    fn redraw(&mut self) {
        if self.occluded {
            return;
        }

        let window = self.window.clone();
        let (Some(gpu), Some(renderer), Some(blit), Some(hud)) = (
            self.gpu.as_mut(),
            self.renderer.as_ref(),
            self.blit.as_ref(),
            self.hud.as_mut(),
        ) else {
            return;
        };

        #[cfg(target_arch = "wasm32")]
        if let Some(keyboard) = &mut self.web_keyboard {
            hud.sync_web_keyboard(keyboard);
        }
        let configured = (gpu.config.width, gpu.config.height);
        let size = window.as_ref().map_or(configured, |window| {
            let size = window.inner_size();
            (size.width, size.height)
        });
        if self.surface_resize.should_resize(configured, size) {
            hud.pause_painting();
            gpu.resize(size.0, size.1);
            hud.resume_painting();
        }

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        if dt > 0.0 {
            let instant_fps = 1.0 / dt;
            self.fps = if self.fps <= 0.0 {
                instant_fps
            } else {
                self.fps * 0.90 + instant_fps * 0.10
            };
        }

        // Time the actual per-frame work — simulation + HUD + command encoding
        // and submission — excluding the vsync-bound surface acquire and
        // present below. `update_state` shows the previous frame's measurement
        // (a one-frame lag), which is standard for an on-screen frame timer.
        let work_start = Instant::now();

        // Apply HUD input before stepping the simulation.
        #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
        let _ = hud.maybe_reload(self.car);
        hud.poll_events();
        self.car
            .update(hud.drive_input(self.input), dt, hud.max_speed_mps());

        // Repaint the HUD at most `hud_refresh_hz` times/second; reuse the last
        // painted texture in between. The first frame always paints.
        self.hud_accum_secs += dt;
        let hud_interval = 1.0 / self.hud_refresh_hz;
        let refresh_hud = self.hud_draw_cache.is_none() || self.hud_accum_secs >= hud_interval;

        if refresh_hud {
            self.hud_accum_secs = 0.0;
            hud.update_state(self.car, self.fps, self.frame_ms);
            hud.tick();
        }
        // Native draws collect the latest worker output. On the web a draw
        // paints synchronously, so reuse the texture between HUD updates.
        if refresh_hud || cfg!(not(target_arch = "wasm32")) {
            self.hud_draw_cache = Some(hud.draw());
        }
        let hud_draw = BlitDraw {
            width: gpu.config.width,
            height: gpu.config.height,
            ..self.hud_draw_cache.as_ref().unwrap().clone()
        };
        let cpu_pre = work_start.elapsed();

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout => {
                return;
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                self.occluded = true;
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                hud.pause_painting();
                gpu.reconfigure();
                hud.resume_painting();
                if let Some(window) = &window {
                    window.request_redraw();
                }
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => return,
        };

        let render_start = Instant::now();
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(frame_format(gpu)),
            ..Default::default()
        });
        let mut encoder =
            gpu.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("drive game frame encoder"),
                });

        renderer.render(
            &gpu.context.queue,
            &mut encoder,
            &view,
            size.0.max(1),
            size.1.max(1),
            self.car,
        );
        blit.encode_blit_to_view(
            &gpu.context.device,
            &mut encoder,
            &view,
            gpu.config.width,
            gpu.config.height,
            std::slice::from_ref(&hud_draw),
            wgpu::LoadOp::Load,
        );

        gpu.context.queue.submit([encoder.finish()]);

        // Total CPU work this frame: simulation/HUD + command encoding/submit.
        let instant_ms = (cpu_pre + render_start.elapsed()).as_secs_f32() * 1000.0;
        self.frame_ms = if self.frame_ms <= 0.0 {
            instant_ms
        } else {
            self.frame_ms * 0.90 + instant_ms * 0.10
        };

        gpu.context.queue.present(frame);
        if let Some(window) = &window {
            window.request_redraw();
        }
    }
}

// The scene shader outputs linear RGB. WebGPU canvas formats are UNORM,
// so use the corresponding sRGB view for the same conversion as on desktop.
fn frame_format(gpu: &WindowGpu) -> wgpu::TextureFormat {
    #[cfg(target_arch = "wasm32")]
    return gpu.config.format.add_srgb_suffix();
    #[cfg(not(target_arch = "wasm32"))]
    gpu.config.format
}

impl ApplicationHandler<GpuReady> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("Solite Drive Game");
        #[cfg(not(target_arch = "wasm32"))]
        let attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1280u32, 720u32));
        #[cfg(target_arch = "wasm32")]
        let attrs = attrs.with_append(true);
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));
        #[cfg(target_arch = "wasm32")]
        window.focus_window();
        self.window = Some(window.clone());

        let ready = self.gpu_ready.clone();
        let init = async move {
            let size = window.inner_size();
            let gpu = WindowGpu::new(window, size.width, size.height).await;
            let _ = ready.send_event(gpu);
        };
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(init);
        #[cfg(not(target_arch = "wasm32"))]
        pollster::block_on(init);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, ready: GpuReady) {
        let mut gpu = match ready {
            Ok(gpu) => gpu,
            Err(err) => {
                report_error(&err.to_string());
                event_loop.exit();
                return;
            }
        };
        let window = self.window.as_ref().unwrap();
        self.bridge.set_scale_factor(window.scale_factor());
        let size = window.inner_size();
        #[cfg(target_arch = "wasm32")]
        gpu.config.view_formats.push(frame_format(&gpu));
        if cfg!(target_arch = "wasm32")
            || (gpu.config.width, gpu.config.height) != (size.width, size.height)
        {
            gpu.resize(size.width, size.height);
        }
        let blit = BlitContext::new(&gpu.context.device, frame_format(&gpu));
        let renderer = GameRenderer::new(&gpu.context.device, frame_format(&gpu));
        let (logical_width, logical_height) = self.bridge.to_logical_size(size.width, size.height);
        let hud = match Hud::new(
            gpu.context.device.clone(),
            gpu.context.queue.clone(),
            logical_width,
            logical_height,
            self.bridge.scale_factor(),
            self.car,
        ) {
            Ok(hud) => hud,
            Err(err) => {
                report_error(&format!("failed to mount HUD: {err}"));
                event_loop.exit();
                return;
            }
        };

        self.gpu = Some(gpu);
        self.blit = Some(blit);
        self.renderer = Some(renderer);
        self.hud = Some(hud);
        #[cfg(target_arch = "wasm32")]
        {
            let canvas = web_sys::window()
                .unwrap()
                .document()
                .unwrap()
                .query_selector("canvas")
                .unwrap()
                .unwrap();
            let wake_window = window.clone();
            self.web_keyboard = Some(solite::web_keyboard::WebKeyboard::with_wake(
                &canvas,
                move || {
                    wake_window.request_redraw();
                },
            ));
        }
        self.last_frame = Instant::now();
        self.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.handle_keyboard(event_loop, event);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.bridge.set_scale_factor(*scale_factor);
                if let Some(window) = &self.window {
                    let size = window.inner_size();
                    self.resize(size.width, size.height);
                }
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = *occluded;
                if !*occluded {
                    self.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if *focused {
                    self.occluded = false;
                    self.request_redraw();
                } else {
                    self.input = InputState::default();
                }
            }
            WindowEvent::Resized(size) => {
                self.resize(size.width, size.height);
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Some(hud) = &mut self.hud {
                    self.bridge.handle(hud, &event);
                }
                self.redraw();
                return;
            }
            _ => {}
        }

        if let (Some(hud), Some(window)) = (&mut self.hud, &self.window) {
            let response = self.bridge.handle_for_window(window, hud, &event);
            #[cfg(target_arch = "wasm32")]
            if let Some(keyboard) = &mut self.web_keyboard {
                hud.sync_web_keyboard(keyboard);
            }
            if response.needs_redraw || response.jobs_pending {
                self.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        self.request_redraw();
    }
}

fn report_error(message: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::error_1(&message.into());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("[drive-game] {message}");
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    console_error_panic_hook::set_once();
    let event_loop = EventLoop::<GpuReady>::with_user_event()
        .build()
        .expect("event loop");
    let app = App::new(event_loop.create_proxy());
    #[cfg(target_arch = "wasm32")]
    event_loop.spawn_app(app);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut app = app;
        event_loop.run_app(&mut app).expect("run app");
    }
}
