use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use solite::gpu::{BlitContext, BlitDraw};
use solite::{Instance, InstanceConfig};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
#[cfg(feature = "desktop")]
use winit::keyboard::KeyCode;
use winit::keyboard::PhysicalKey;
#[cfg(not(feature = "desktop"))]
use winit::window::Fullscreen;
use winit::window::{Window, WindowId};

use crate::car_renderer::GameRenderer;
use crate::game::{CarState, InputState};
use crate::{
    COMPONENT_SOURCE, MobileDemoState, STYLE_SOURCE, apply_pending_platform_values,
    write_viewport_state,
};

const MAX_SPEED_MPS: f32 = 22.0;

pub(crate) fn run(event_loop: EventLoop<()>) {
    let mut app = MobileApp::default();
    #[cfg(feature = "desktop")]
    {
        app.display_handle = Some(event_loop.owned_display_handle());
    }
    event_loop.run_app(&mut app).expect("run driving demo");
}

#[derive(Default)]
struct MobileApp {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    instance: Option<Instance>,
    rendered_view: Option<wgpu::TextureView>,
    bridge: solite::winit::WinitBridge,
    demo: Option<MobileDemoState>,
    keyboard: InputState,
    touches: HashMap<u64, DriveControl>,
    mouse_control: Option<DriveControl>,
    mouse_pressed: bool,
    cursor_position: Option<(f32, f32)>,
    #[cfg(feature = "desktop")]
    display_handle: Option<winit::event_loop::OwnedDisplayHandle>,
    last_frame: Option<Instant>,
}

#[derive(Clone, Copy)]
enum DriveControl {
    Left,
    Right,
    Brake,
    Throttle,
}

struct Gpu {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    blit: BlitContext,
    game: GameRenderer,
}

impl MobileApp {
    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn ensure_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("Solite Driving Demo");
        #[cfg(feature = "desktop")]
        let attrs = attrs
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0))
            .with_resizable(true);
        #[cfg(not(feature = "desktop"))]
        let attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        self.window = Some(Arc::new(
            event_loop.create_window(attrs).expect("create demo window"),
        ));
    }

    fn ensure_renderer(&mut self) {
        if self.gpu.is_some() && self.instance.is_some() {
            return;
        }
        let Some(window) = self.window.as_ref().cloned() else {
            return;
        };
        #[cfg(feature = "desktop")]
        let display_handle = self
            .display_handle
            .as_ref()
            .map(|handle| Box::new(handle.clone()) as Box<dyn wgpu::wgt::WgpuHasDisplayHandle>);
        #[cfg(not(feature = "desktop"))]
        let display_handle = None;
        let gpu = pollster::block_on(init_gpu(window.clone(), display_handle));
        let scale_factor = window.scale_factor();
        let mut demo =
            MobileDemoState::from_physical_size(gpu.config.width, gpu.config.height, scale_factor);
        apply_pending_platform_values(demo.viewport_mut());
        let environment = demo.viewport().environment();
        self.bridge.set_scale_factor(environment.scale_factor);
        let (instance, _events) = Instance::new(
            InstanceConfig {
                width: environment.logical_width,
                height: environment.logical_height,
                scale_factor: environment.scale_factor,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![STYLE_SOURCE.to_string()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
            },
            COMPONENT_SOURCE,
        )
        .expect("create solite instance");
        write_viewport_state(&instance.state(), environment, demo.car());
        self.gpu = Some(gpu);
        self.instance = Some(instance);
        self.rendered_view = None;
        self.demo = Some(demo);
        self.last_frame = Some(Instant::now());
    }

    fn resize_surface(&mut self, width: u32, height: u32) {
        if self.gpu.is_none() {
            return;
        }
        if let Some(instance) = self.instance.as_mut() {
            instance.pause_painting();
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        gpu.config.width = width.max(1);
        gpu.config.height = height.max(1);
        gpu.surface.configure(&gpu.device, &gpu.config);
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| window.scale_factor());
        if let Some(demo) = self.demo.as_mut() {
            demo.viewport_mut()
                .set_physical_surface(gpu.config.width, gpu.config.height, scale);
        }
        if let Some(instance) = self.instance.as_mut() {
            instance.resume_painting();
        }
    }

    fn input(&self) -> InputState {
        let mut input = self.keyboard;
        for control in self.touches.values() {
            control.apply(&mut input);
        }
        if let Some(control) = self.mouse_control {
            control.apply(&mut input);
        }
        input
    }

    fn update_touch(&mut self, touch: Touch) {
        if touch.phase == TouchPhase::Ended || touch.phase == TouchPhase::Cancelled {
            self.touches.remove(&touch.id);
            return;
        }
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let scale = window.scale_factor().max(0.01) as f32;
        let x = touch.location.x as f32 / scale;
        let y = touch.location.y as f32 / scale;
        let size = window.inner_size();
        let width = size.width as f32 / scale;
        let height = size.height as f32 / scale;
        if let Some(control) = control_at(x, y, width, height) {
            self.touches.insert(touch.id, control);
        } else {
            self.touches.remove(&touch.id);
        }
    }

    fn update_mouse_control(&mut self) {
        let Some((x, y)) = self.cursor_position else {
            self.mouse_control = None;
            return;
        };
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let scale = window.scale_factor().max(0.01) as f32;
        let size = window.inner_size();
        self.mouse_control =
            control_at(x, y, size.width as f32 / scale, size.height as f32 / scale);
    }

    fn clear_controls(&mut self) {
        self.keyboard = InputState::default();
        self.touches.clear();
        self.mouse_control = None;
        self.mouse_pressed = false;
    }

    fn update_keyboard(&mut self, event: &winit::event::KeyEvent) -> bool {
        if let PhysicalKey::Code(code) = event.physical_key {
            self.keyboard.set_key(code, event.state)
        } else {
            false
        }
    }

    fn redraw(&mut self) {
        let input = self.input();
        let (Some(instance), Some(gpu), Some(demo)) = (
            self.instance.as_mut(),
            self.gpu.as_ref(),
            self.demo.as_mut(),
        ) else {
            return;
        };
        let now = Instant::now();
        let dt = self
            .last_frame
            .replace(now)
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
        demo.car_mut().update(input, dt, MAX_SPEED_MPS);

        apply_pending_platform_values(demo.viewport_mut());
        let viewport_changed = instance.sync_fullscreen_viewport(demo.viewport_mut());
        demo.sync_state(&instance.state());
        let tick = instance.tick();
        if tick.needs_paint || viewport_changed {
            self.rendered_view = Some(instance.render().clone());
        }
        if let Some(view) = self.rendered_view.as_ref() {
            let _ = present_frame(gpu, view, demo.car(), instance);
        }
        self.request_redraw();
    }
}

impl DriveControl {
    fn apply(self, input: &mut InputState) {
        match self {
            Self::Left => input.steer_left = true,
            Self::Right => input.steer_right = true,
            Self::Brake => input.brake = true,
            Self::Throttle => input.throttle = true,
        }
    }
}

fn control_at(x: f32, y: f32, width: f32, height: f32) -> Option<DriveControl> {
    let landscape = width > height;
    if landscape {
        // Landscape controls sit in the lower corners, leaving the center
        // of the wide view open for the road and car.
        if y < height * 0.58 {
            None
        } else if x < width * 0.34 {
            Some(if x < width * 0.17 {
                DriveControl::Left
            } else {
                DriveControl::Right
            })
        } else if x > width * 0.66 {
            Some(if x < width * 0.83 {
                DriveControl::Brake
            } else {
                DriveControl::Throttle
            })
        } else {
            None
        }
    } else if y < height * 0.70 {
        None
    } else if x < width * 0.52 {
        Some(if x < width * 0.26 {
            DriveControl::Left
        } else {
            DriveControl::Right
        })
    } else {
        Some(if x < width * 0.76 {
            DriveControl::Brake
        } else {
            DriveControl::Throttle
        })
    }
}

impl ApplicationHandler for MobileApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.ensure_window(event_loop);
        self.ensure_renderer();
        self.request_redraw();
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.instance = None;
        self.rendered_view = None;
        self.gpu = None;
        self.clear_controls();
        self.last_frame = None;
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self
            .window
            .as_ref()
            .is_some_and(|window| window.id() != window_id)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.resize_surface(size.width, size.height);
                self.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.bridge.set_scale_factor(scale_factor);
                if let Some(window) = &self.window {
                    let size = window.inner_size();
                    self.resize_surface(size.width, size.height);
                }
                self.request_redraw();
            }
            WindowEvent::Touch(touch) => {
                self.update_touch(touch);
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map_or(1.0, |window| window.scale_factor()) as f32;
                self.cursor_position = Some((position.x as f32 / scale, position.y as f32 / scale));
                if self.mouse_pressed {
                    self.update_mouse_control();
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.mouse_pressed = true;
                    self.update_mouse_control();
                } else {
                    self.mouse_pressed = false;
                    self.mouse_control = None;
                }
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                #[cfg(feature = "desktop")]
                if event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                    && event.state == ElementState::Pressed
                {
                    event_loop.exit();
                    return;
                }
                if self.update_keyboard(&event) {
                    self.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                self.clear_controls();
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {
                if let Some(instance) = self.instance.as_mut() {
                    let forwarded = self.bridge.handle(instance, &event);
                    if forwarded.close_requested {
                        event_loop.exit();
                    }
                    if forwarded.needs_redraw || forwarded.jobs_pending {
                        self.request_redraw();
                    }
                }
            }
        }
    }
}

fn present_frame(
    gpu: &Gpu,
    solite_view: &wgpu::TextureView,
    car: CarState,
    instance: &mut Instance,
) -> bool {
    let frame = match gpu.surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(frame)
        | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
        wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
            return true;
        }
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            instance.pause_painting();
            gpu.surface.configure(&gpu.device, &gpu.config);
            instance.resume_painting();
            return true;
        }
        wgpu::CurrentSurfaceTexture::Validation => return false,
    };
    let surface_view = frame
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("drive game and transparent Solite HUD"),
        });
    gpu.game.render(
        &gpu.queue,
        &mut encoder,
        &surface_view,
        gpu.config.width,
        gpu.config.height,
        car,
    );
    gpu.blit.encode_blit_to_view(
        &gpu.device,
        &mut encoder,
        &surface_view,
        gpu.config.width,
        gpu.config.height,
        &[BlitDraw {
            view: solite_view.clone(),
            x: 0,
            y: 0,
            width: gpu.config.width,
            height: gpu.config.height,
        }],
        wgpu::LoadOp::Load,
    );
    gpu.queue.submit([encoder.finish()]);
    gpu.queue.present(frame);
    false
}

async fn init_gpu(
    window: Arc<Window>,
    display_handle: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
) -> Gpu {
    let size = window.inner_size();
    let instance_descriptor = display_handle.map_or_else(
        wgpu::InstanceDescriptor::new_without_display_handle,
        wgpu::InstanceDescriptor::new_with_display_handle,
    );
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..instance_descriptor
    });
    let surface = instance.create_surface(window).expect("surface");
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .expect("adapter");
    let required_limits = adapter.limits();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("solite-mobile-demo-device"),
            required_features: wgpu::Features::empty(),
            required_limits,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::default(),
            trace: wgpu::Trace::Off,
        })
        .await
        .expect("device");
    let caps = surface.get_capabilities(&adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|format| format.is_srgb())
        .unwrap_or(caps.formats[0]);
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        alpha_mode: caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Opaque),
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&device, &config);
    let blit = BlitContext::new(&device, config.format);
    let game = GameRenderer::new(&device, config.format);
    Gpu {
        device: Arc::new(device),
        queue: Arc::new(queue),
        surface,
        config,
        blit,
        game,
    }
}
