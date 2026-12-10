use std::sync::Arc;

use solite::gpu::{BlitContext, BlitDraw, present_to_surface};
use solite::{Event, Instance, InstanceConfig};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Fullscreen, Window, WindowId};

use crate::{
    COMPONENT_SOURCE, MobileDemoState, STYLE_SOURCE, apply_pending_platform_values,
    write_viewport_state,
};

pub(crate) fn run(event_loop: EventLoop<()>) {
    let mut app = MobileApp::default();
    event_loop.run_app(&mut app).expect("run mobile demo");
}

#[derive(Default)]
struct MobileApp {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    instance: Option<Instance>,
    events: Option<tokio::sync::mpsc::UnboundedReceiver<Event>>,
    bridge: solite::winit::WinitBridge,
    demo: Option<MobileDemoState>,
}

struct Gpu {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    blit: BlitContext,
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

        let attrs = Window::default_attributes()
            .with_title("Solite mobile fullscreen")
            .with_fullscreen(Some(Fullscreen::Borderless(None)));
        let window = Arc::new(event_loop.create_window(attrs).expect("mobile window"));
        self.window = Some(window);
    }

    fn ensure_renderer(&mut self) {
        if self.gpu.is_some() && self.instance.is_some() {
            return;
        }
        let Some(window) = self.window.as_ref().cloned() else {
            return;
        };

        let gpu = pollster::block_on(init_gpu(window.clone()));
        let scale_factor = window.scale_factor();
        let mut demo =
            MobileDemoState::from_physical_size(gpu.config.width, gpu.config.height, scale_factor);
        apply_pending_platform_values(demo.viewport_mut());
        let environment = demo.viewport().environment();
        self.bridge.set_scale_factor(environment.scale_factor);

        let (instance, events) = Instance::new(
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
        write_viewport_state(&instance.state(), environment, demo.tap_count());

        self.gpu = Some(gpu);
        self.instance = Some(instance);
        self.events = Some(events);
        self.demo = Some(demo);
    }

    fn resize_surface(&mut self, width: u32, height: u32) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        gpu.config.width = width.max(1);
        gpu.config.height = height.max(1);
        gpu.surface.configure(&gpu.device, &gpu.config);

        let scale_factor = self
            .window
            .as_ref()
            .map_or(1.0, |window| window.scale_factor());
        if let Some(demo) = self.demo.as_mut() {
            demo.viewport_mut().set_physical_surface(
                gpu.config.width,
                gpu.config.height,
                scale_factor,
            );
        }
    }

    fn redraw(&mut self) {
        let (Some(instance), Some(gpu), Some(demo)) = (
            self.instance.as_mut(),
            self.gpu.as_ref(),
            self.demo.as_mut(),
        ) else {
            return;
        };

        if let Some(events) = self.events.as_mut() {
            while let Ok(event) = events.try_recv() {
                if event.name == "tap" {
                    demo.record_tap();
                }
            }
        }

        apply_pending_platform_values(demo.viewport_mut());
        let viewport_changed = instance.sync_fullscreen_viewport(demo.viewport_mut());
        demo.sync_state(&instance.state());

        let tick = instance.tick();
        if tick.needs_paint || viewport_changed {
            let view = instance.render().clone();
            let needs_redraw = present_to_surface(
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
            if needs_redraw {
                self.request_redraw();
            }
        }

        if tick.jobs_pending {
            self.request_redraw();
        }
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
        self.events = None;
        self.gpu = None;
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

async fn init_gpu(window: Arc<Window>) -> Gpu {
    let size = window.inner_size();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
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

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("solite-mobile-demo-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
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
    let alpha_mode = caps
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Opaque);
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&device, &config);
    let blit = BlitContext::new(&device, config.format);

    Gpu {
        device: Arc::new(device),
        queue: Arc::new(queue),
        surface,
        config,
        blit,
    }
}
