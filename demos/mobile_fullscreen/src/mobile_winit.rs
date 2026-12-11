use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use solite::gpu::{BlitContext, BlitDraw};
use solite::winit::WinitPrimaryButton;
use solite::{Instance, InstanceConfig};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, StartCause, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
#[cfg(feature = "desktop")]
use winit::keyboard::KeyCode;
use winit::keyboard::PhysicalKey;
#[cfg(not(feature = "desktop"))]
use winit::window::Fullscreen;
use winit::window::{Window, WindowId};

use crate::car_renderer::GameRenderer;
use crate::game::{CarState, InputState};
use crate::{
    COMPONENT_SOURCE, MobileDemoState, STYLE_SOURCE, apply_pending_platform_values, pad_bounds,
    write_viewport_state,
};

const MAX_SPEED_MPS: f32 = 22.0;
const FRAME_INTERVAL: Duration = Duration::from_micros(16_667);
const HUD_REFRESH_INTERVAL: Duration = Duration::from_millis(33);
const MIN_PRESS_FEEDBACK: Duration = Duration::from_millis(80);
#[cfg(target_os = "android")]
const MAX_SCENE_DIMENSION: u32 = 480;
#[cfg(not(target_os = "android"))]
const MAX_SCENE_DIMENSION: u32 = u32::MAX;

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
    bridge: solite::winit::WinitBridge,
    demo: Option<MobileDemoState>,
    keyboard: InputState,
    touches: HashMap<u64, DriveControl>,
    mouse_control: Option<DriveControl>,
    mouse_pressed: bool,
    primary_button: WinitPrimaryButton,
    pending_mouse_press: Option<DriveControl>,
    mouse_press_feedback: Option<(DriveControl, Instant)>,
    last_feedback: Option<(Option<DriveControl>, [bool; 4])>,
    cursor_position: Option<PhysicalPosition<f64>>,
    #[cfg(feature = "desktop")]
    display_handle: Option<winit::event_loop::OwnedDisplayHandle>,
    last_frame: Option<Instant>,
    last_hud_update: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
    scene_texture: wgpu::Texture,
    scene_view: wgpu::TextureView,
    scene_width: u32,
    scene_height: u32,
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
        self.last_feedback = None;
        self.demo = Some(demo);
        self.last_frame = Some(Instant::now());
        self.last_hud_update = None;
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
        let (scene_texture, scene_view, scene_width, scene_height) = create_scene_target(
            &gpu.device,
            gpu.config.format,
            gpu.config.width,
            gpu.config.height,
        );
        gpu.scene_texture = scene_texture;
        gpu.scene_view = scene_view;
        gpu.scene_width = scene_width;
        gpu.scene_height = scene_height;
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

    fn held_input(&self) -> InputState {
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
        if let Some(control) = self.control_at(touch.location) {
            self.touches.insert(touch.id, control);
        } else {
            self.touches.remove(&touch.id);
        }
    }

    fn control_at(&self, position: PhysicalPosition<f64>) -> Option<DriveControl> {
        let gpu = self.gpu.as_ref()?;
        let environment = self.demo.as_ref()?.viewport().environment();
        // The HUD is composited to the entire surface, even when DPI rounding
        // makes the texture a different size from the swapchain.
        let x = position.x as f32 * environment.logical_width as f32 / gpu.config.width as f32;
        let y = position.y as f32 * environment.logical_height as f32 / gpu.config.height as f32;
        pad_bounds(environment)
            .into_iter()
            .zip([
                DriveControl::Left,
                DriveControl::Right,
                DriveControl::Brake,
                DriveControl::Throttle,
            ])
            .find(|([left, top, width, height], _)| {
                x >= *left && x < left + width && y >= *top && y < top + height
            })
            .map(|(_, control)| control)
    }

    fn update_mouse_control(&mut self) {
        self.mouse_control = self
            .cursor_position
            .and_then(|position| self.control_at(position));
        if self
            .mouse_press_feedback
            .is_some_and(|(pressed, _)| Some(pressed) != self.mouse_control)
        {
            self.mouse_press_feedback = None;
        }
    }

    fn set_mouse_pressed(&mut self, pressed: bool) {
        if self.mouse_pressed == pressed {
            return;
        }
        self.mouse_pressed = pressed;
        if pressed {
            self.update_mouse_control();
            self.pending_mouse_press = self.mouse_control;
            self.mouse_press_feedback = self
                .mouse_control
                .map(|control| (control, Instant::now() + MIN_PRESS_FEEDBACK));
        } else {
            self.mouse_control = None;
        }
        self.update_pad_feedback();
    }

    #[cfg(target_os = "macos")]
    fn sample_mouse_button(&mut self) {
        let focused = self
            .window
            .as_ref()
            .is_some_and(|window| window.has_focus());
        let accepts_press = focused
            && self
                .cursor_position
                .is_some_and(|position| self.control_at(position).is_some());
        if let Some(state) = self.primary_button.poll(accepts_press) {
            self.set_mouse_pressed(state == ElementState::Pressed);
        }
    }

    fn clear_controls(&mut self) {
        self.keyboard = InputState::default();
        self.touches.clear();
        self.mouse_control = None;
        self.mouse_pressed = false;
        self.pending_mouse_press = None;
        self.mouse_press_feedback = None;
        self.primary_button.reset();
    }

    fn update_keyboard(&mut self, event: &winit::event::KeyEvent) -> bool {
        if let PhysicalKey::Code(code) = event.physical_key {
            self.keyboard.set_key(code, event.state)
        } else {
            false
        }
    }

    fn update_pad_feedback(&mut self) {
        let mut input = self.held_input();
        if let Some((pressed, _)) = self.mouse_press_feedback {
            pressed.apply(&mut input);
        }
        let hovered = self
            .cursor_position
            .and_then(|position| self.control_at(position));
        let pressed = [
            input.steer_left,
            input.steer_right,
            input.brake,
            input.throttle,
        ];
        if self.last_feedback == Some((hovered, pressed)) {
            return;
        }
        if let Some(instance) = self.instance.as_mut() {
            self.last_feedback = Some((hovered, pressed));
            let state = instance.state();
            state.set("padHover", json!(hovered.map(|pad| pad as usize)));
            state.set("padPressed", json!(pressed));
            instance.tick();
        }
    }

    fn redraw(&mut self) {
        #[cfg(target_os = "macos")]
        self.sample_mouse_button();
        self.update_pad_feedback();
        let mut input = self.held_input();
        if let Some(pressed) = self.pending_mouse_press.take()
            && self.mouse_control.is_none()
        {
            pressed.apply(&mut input);
        }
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
        let hud_due = self
            .last_hud_update
            .is_none_or(|last| now.duration_since(last) >= HUD_REFRESH_INTERVAL);
        if viewport_changed || hud_due {
            demo.sync_state(&instance.state());
            self.last_hud_update = Some(now);
        }
        instance.tick();
        let retry = present_frame(gpu, demo.car(), instance);
        if !retry
            && self
                .mouse_press_feedback
                .is_some_and(|(_, until)| Instant::now() >= until)
        {
            // Give a short press a chance to show even if acquiring a frame stalls.
            self.mouse_press_feedback = None;
            self.update_pad_feedback();
        }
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

impl ApplicationHandler for MobileApp {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let next = self.last_frame.map_or(ControlFlow::Wait, |last| {
            ControlFlow::WaitUntil(last + FRAME_INTERVAL)
        });
        event_loop.set_control_flow(next);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.ensure_window(event_loop);
        self.ensure_renderer();
        self.request_redraw();
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.instance = None;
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
                self.update_pad_feedback();
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_position = Some(position);
                if self.mouse_pressed {
                    self.update_mouse_control();
                }
                self.update_pad_feedback();
                self.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_position = None;
                self.update_mouse_control();
                self.update_pad_feedback();
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(state) = self.primary_button.handle(state) {
                    self.set_mouse_pressed(state == ElementState::Pressed);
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
                    self.update_pad_feedback();
                    self.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                self.clear_controls();
                self.cursor_position = None;
                self.update_pad_feedback();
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

fn present_frame(gpu: &Gpu, car: CarState, instance: &mut Instance) -> bool {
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
    // Use any HUD paint that finished while waiting for a surface frame.
    let solite_view = instance.render();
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
        &gpu.scene_view,
        gpu.scene_width,
        gpu.scene_height,
        car,
    );
    gpu.blit.encode_blit_to_view(
        &gpu.device,
        &mut encoder,
        &surface_view,
        gpu.config.width,
        gpu.config.height,
        &[
            BlitDraw {
                view: gpu.scene_view.clone(),
                x: 0,
                y: 0,
                width: gpu.config.width,
                height: gpu.config.height,
            },
            BlitDraw {
                view: solite_view,
                x: 0,
                y: 0,
                width: gpu.config.width,
                height: gpu.config.height,
            },
        ],
        wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
        // The HUD uses Vello compute shaders, which Android's GLES fallback
        // may not support.
        backends: if cfg!(target_os = "android") {
            wgpu::Backends::VULKAN
        } else {
            wgpu::Backends::all()
        },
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
        desired_maximum_frame_latency: 1,
    };
    surface.configure(&device, &config);
    let blit = BlitContext::new(&device, config.format);
    let game = GameRenderer::new(&device, config.format);
    let (scene_texture, scene_view, scene_width, scene_height) =
        create_scene_target(&device, config.format, config.width, config.height);
    Gpu {
        device: Arc::new(device),
        queue: Arc::new(queue),
        surface,
        config,
        scene_texture,
        scene_view,
        scene_width,
        scene_height,
        blit,
        game,
    }
}

fn create_scene_target(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView, u32, u32) {
    let scale = (MAX_SCENE_DIMENSION as f32 / width.max(height).max(1) as f32).min(1.0);
    let scene_width = ((width as f32 * scale).round() as u32).max(1);
    let scene_height = ((height as f32 * scale).round() as u32).max(1);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("driving demo ray-traced scene"),
        size: wgpu::Extent3d {
            width: scene_width,
            height: scene_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view, scene_width, scene_height)
}
