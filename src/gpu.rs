//! GPU bootstrap helpers.
//!
//! Creating a wgpu device/queue — and, for windowed apps, a configured surface —
//! is the same boilerplate in every host. These helpers package it up. solite
//! always renders on the GPU (Vello on wgpu), so these are always available.
//!
//! Headless (offscreen rendering):
//!
//! ```no_run
//! # async fn run() -> Result<(), solite::gpu::GpuError> {
//! let gpu = solite::gpu::GpuContext::headless().await?;
//! // gpu.device / gpu.queue feed `InstanceConfig`.
//! # Ok(()) }
//! ```
//!
//! Windowed (drive `Instance` and present frames):
//!
//! ```ignore
//! let mut gpu = solite::gpu::WindowGpu::new(window /* Arc<winit::window::Window> */, 800, 600).await?;
//! // gpu.context.device / gpu.context.queue feed `InstanceConfig`;
//! // gpu.surface / gpu.config present frames; call gpu.resize(w, h) on resize.
//! ```

use std::error::Error;
use std::fmt;
use std::sync::Arc;

/// Keeps the current swapchain usable while macOS sends live resize events.
#[derive(Default)]
pub struct WindowSurfaceResize {
    #[cfg(target_os = "macos")]
    pending: Option<((u32, u32), web_time::Instant)>,
}

impl WindowSurfaceResize {
    /// Return whether to configure the requested size now. Hosts can keep
    /// presenting to the current surface and retry on their next redraw.
    pub fn should_resize(&mut self, current: (u32, u32), requested: (u32, u32)) -> bool {
        if current == requested || requested.0 == 0 || requested.1 == 0 {
            #[cfg(target_os = "macos")]
            {
                self.pending = None;
            }
            return false;
        }
        #[cfg(target_os = "macos")]
        {
            // Reconfiguring the Metal surface on each resize invalidates
            // drawables that Core Animation has not displayed yet.
            let now = web_time::Instant::now();
            match self.pending {
                Some((size, since)) if size == requested => {
                    now.duration_since(since) >= web_time::Duration::from_millis(100)
                }
                _ => {
                    self.pending = Some((requested, now));
                    false
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        true
    }
}

const BLIT_SHADER: &str = r#"
override COLOR_SPACE: u32 = 0u;
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    let positions = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );

    let uvs = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(1.0, 0.0),
    );

    return VsOut(
        vec4<f32>(positions[i], 0.0, 1.0),
        uvs[i],
    );
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let color = textureSample(tex, samp, in.uv);
    if COLOR_SPACE == 0u {
        return color;
    }
    let rgb = select(color.rgb / 12.92, pow((color.rgb + 0.055) / 1.055, vec3<f32>(2.4)), color.rgb > vec3<f32>(0.04045));
    if COLOR_SPACE == 1u {
        return vec4<f32>(rgb, color.a);
    }
    let lms = pow(vec3<f32>(
        dot(rgb, vec3<f32>(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(rgb, vec3<f32>(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(rgb, vec3<f32>(0.0883024619, 0.2817188376, 0.6299787005))
    ), vec3<f32>(1.0 / 3.0));
    return vec4<f32>(
        dot(lms, vec3<f32>(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(lms, vec3<f32>(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(lms, vec3<f32>(0.0259040371, 0.7827717662, -0.8086757660)),
        color.a
    );
}
"#;

// Vello stores sRGB values; Bevy's camera target may use a different space.
#[cfg(feature = "bevy")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BlitColorSpace {
    Srgb,
    Linear,
    Oklab,
}

/// Error raised while bootstrapping the GPU.
#[derive(Debug)]
pub enum GpuError {
    Surface(String),
    Adapter(String),
    Device(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Surface(err) => write!(f, "creating surface: {err}"),
            Self::Adapter(err) => write!(f, "requesting adapter: {err}"),
            Self::Device(err) => write!(f, "requesting device: {err}"),
        }
    }
}

impl Error for GpuError {}

/// A wgpu device and queue, plus the instance and adapter that produced them.
///
/// `device` and `queue` are the `Arc`s expected by
/// [`InstanceConfig`](crate::InstanceConfig).
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
}

impl GpuContext {
    /// Bootstrap a device and queue with no surface, for offscreen rendering.
    pub async fn headless() -> Result<Self, GpuError> {
        Self::request(new_instance(), None).await
    }

    async fn request(
        instance: wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, GpuError> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|err| GpuError::Adapter(err.to_string()))?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("solite device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|err| GpuError::Device(err.to_string()))?;

        Ok(Self {
            instance,
            adapter,
            device: Arc::new(device),
            queue: Arc::new(queue),
        })
    }
}

/// A windowed GPU context: a [`GpuContext`] plus a configured presentation
/// surface.
pub struct WindowGpu {
    pub context: GpuContext,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
}

impl WindowGpu {
    /// Bootstrap a device/queue and a surface for `window`, sized `width` x
    /// `height`. `window` is anything wgpu accepts as a surface target (e.g. an
    /// `Arc<winit::window::Window>`).
    pub async fn new(
        window: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        let instance = new_instance();
        let surface = instance
            .create_surface(window)
            .map_err(|err| GpuError::Surface(err.to_string()))?;
        let context = GpuContext::request(instance, Some(&surface)).await?;
        let config = surface_config(&surface, &context.adapter, width, height);
        surface.configure(&context.device, &config);
        Ok(Self {
            context,
            surface,
            config,
        })
    }

    /// Reconfigure the surface for a new size (clamped to a 1x1 minimum).
    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.context.device, &self.config);
    }

    /// Re-apply the current configuration, e.g. after a lost/outdated surface.
    pub fn reconfigure(&self) {
        self.surface.configure(&self.context.device, &self.config);
    }
}

/// Shared draw command and pipeline for a full-screen blit.
pub struct BlitContext {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

/// One output texture copy operation for a sub-rectangle.
#[derive(Clone)]
pub struct BlitDraw {
    pub view: wgpu::TextureView,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl BlitContext {
    /// Build the shared pipeline for a framebuffer texture format.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self::create(device, format, 0, Some(wgpu::BlendState::ALPHA_BLENDING))
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn for_color_space(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        color_space: BlitColorSpace,
    ) -> Self {
        let mode = match color_space {
            BlitColorSpace::Srgb => 0,
            BlitColorSpace::Linear => 1,
            BlitColorSpace::Oklab => 2,
        };
        Self::create(device, format, mode, Some(wgpu::BlendState::ALPHA_BLENDING))
    }

    #[cfg(feature = "bevy-world")]
    pub(crate) fn for_mipmaps(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        // The sRGB views handle color conversion. Each mip stores the filtered
        // texels directly so their alpha does not darken the next level.
        Self::create(device, format, 0, None)
    }

    fn create(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        color_space: u32,
        blend: Option<wgpu::BlendState>,
    ) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("solite blit bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("solite blit pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("solite blit shader"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("solite blit pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[("COLOR_SPACE", color_space as f64)],
                    ..Default::default()
                },
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..wgpu::SamplerDescriptor::default()
        });

        Self {
            pipeline,
            bind_group_layout,
            sampler,
        }
    }

    /// Copy one or more texture views into a target attachment.
    pub fn blit(
        &self,
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
        target: &wgpu::Texture,
        target_width: u32,
        target_height: u32,
        draws: &[BlitDraw],
    ) -> Result<(), String> {
        if draws.is_empty() {
            return Ok(());
        }

        let output_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("solite blit encoder"),
        });
        self.encode_blit_to_view(
            device,
            &mut encoder,
            &output_view,
            target_width,
            target_height,
            draws,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        );

        queue.submit([encoder.finish()]);
        Ok(())
    }

    /// Encode one or more texture draws into an existing target view.
    ///
    /// Use `wgpu::LoadOp::Load` to alpha-blend solite over content already
    /// rendered by the host, or `wgpu::LoadOp::Clear(...)` when solite owns the
    /// target for the frame.
    pub fn encode_blit_to_view(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_width: u32,
        target_height: u32,
        draws: &[BlitDraw],
        load: wgpu::LoadOp<wgpu::Color>,
    ) {
        if draws.is_empty() {
            return;
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("solite blit pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.pipeline);
        let max_size = device.limits().max_texture_dimension_2d;
        for draw in draws {
            let x = draw.x.min(target_width);
            let y = draw.y.min(target_height);
            let width = draw.width.min(target_width.saturating_sub(x));
            let height = draw.height.min(target_height.saturating_sub(y));
            if width == 0 || height == 0 {
                continue;
            }

            let allocation = crate::profile::span("bind_group");
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("solite blit bind group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&draw.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });

            drop(allocation);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_viewport(
                x as f32,
                y as f32,
                draw.width.min(max_size) as f32,
                draw.height.min(max_size) as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(x, y, width, height);
            pass.draw(0..6, 0..1);
        }
    }
}

/// Present one frame, with optional host-provided blits into the surface.
pub fn present_to_surface(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    surface: &wgpu::Surface<'static>,
    config: &wgpu::SurfaceConfiguration,
    blit: &BlitContext,
    draws: &[BlitDraw],
) -> bool {
    let frame = match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(frame) => frame,
        wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
        wgpu::CurrentSurfaceTexture::Timeout => return true,
        // Newly-created windows can briefly report occlusion before the
        // compositor starts presenting them. Ask the host to try again.
        wgpu::CurrentSurfaceTexture::Occluded => return true,
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            surface.configure(device, config);
            match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) => frame,
                wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                wgpu::CurrentSurfaceTexture::Timeout => return true,
                wgpu::CurrentSurfaceTexture::Occluded => return true,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    return true;
                }
                wgpu::CurrentSurfaceTexture::Validation => return false,
            }
        }
        wgpu::CurrentSurfaceTexture::Validation => return false,
    };

    if draws.is_empty() {
        queue.present(frame);
        return false;
    }

    if let Err(err) = blit.blit(
        device,
        queue,
        &frame.texture,
        config.width,
        config.height,
        draws,
    ) {
        // `blit` can fail only on command recording/resource creation issues.
        // Log and retry next frame if anything goes wrong.
        eprintln!("blit failed: {err}");
        return true;
    }

    queue.present(frame);
    false
}

fn new_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

fn surface_config(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    width: u32,
    height: u32,
) -> wgpu::SurfaceConfiguration {
    let caps = surface.get_capabilities(adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|format| format.is_srgb())
        .unwrap_or(caps.formats[0]);
    let alpha_mode = caps
        .alpha_modes
        .iter()
        .copied()
        .find(|mode| {
            matches!(
                mode,
                wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied
            )
        })
        .or_else(|| caps.alpha_modes.first().copied())
        .unwrap_or(wgpu::CompositeAlphaMode::Opaque);

    wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: width.max(1),
        height: height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn surface_resize_waits_until_the_latest_size_settles() {
        let mut resize = WindowSurfaceResize::default();
        let original = (800, 600);
        let intermediate = (900, 650);
        let final_size = (1000, 700);
        assert!(!resize.should_resize(original, intermediate));
        let earlier = web_time::Instant::now() - web_time::Duration::from_millis(110);
        resize.pending = Some((intermediate, earlier));
        assert!(!resize.should_resize(original, final_size));
        resize.pending = Some((final_size, earlier));
        assert!(resize.should_resize(original, final_size));
        assert!(!resize.should_resize(final_size, final_size));
        assert!(resize.pending.is_none());
    }

    #[test]
    fn clipped_blit_preserves_texture_scale() {
        let gpu = pollster::block_on(GpuContext::headless()).expect("headless GPU");
        let extent = |width| wgpu::Extent3d {
            width,
            height: 1,
            depth_or_array_layers: 1,
        };
        let texture = |width, usage| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: extent(width),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            })
        };
        let source = texture(
            4,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &source,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[
                255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255,
            ],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(1),
            },
            extent(4),
        );
        let target = texture(
            2,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let blit = BlitContext::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
        blit.blit(
            &gpu.device,
            &gpu.queue,
            &target,
            2,
            1,
            &[BlitDraw {
                view: source.create_view(&wgpu::TextureViewDescriptor::default()),
                x: 0,
                y: 0,
                width: 4,
                height: 1,
            }],
        )
        .expect("blit");
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            extent(2),
        );
        gpu.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.expect("map output"));
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll GPU");
        let pixels = slice.get_mapped_range().expect("read output");
        assert_eq!(&pixels[..8], &[255, 0, 0, 255, 255, 0, 0, 255]);
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn bevy_blit_converts_srgb_to_each_compositing_space() {
        let gpu = pollster::block_on(GpuContext::headless()).expect("headless GPU");
        let size = wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        };
        let texture = |format, usage| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let source = texture(
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        for (format, color_space) in [
            (wgpu::TextureFormat::Rgba8Unorm, BlitColorSpace::Srgb),
            (wgpu::TextureFormat::Rgba8UnormSrgb, BlitColorSpace::Linear),
            (wgpu::TextureFormat::Rgba16Float, BlitColorSpace::Oklab),
        ] {
            let alpha = if color_space == BlitColorSpace::Oklab {
                255
            } else {
                128
            };
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &source,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &[128, 128, 128, alpha],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                size,
            );
            let target = texture(
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            let blit = BlitContext::for_color_space(&gpu.device, format, color_space);
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            blit.encode_blit_to_view(
                &gpu.device,
                &mut encoder,
                &target.create_view(&wgpu::TextureViewDescriptor::default()),
                1,
                1,
                &[BlitDraw {
                    view: source.create_view(&wgpu::TextureViewDescriptor::default()),
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                }],
                wgpu::LoadOp::Clear(wgpu::Color {
                    r: 1.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                }),
            );
            gpu.queue.submit([encoder.finish()]);
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 256,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(1),
                    },
                },
                size,
            );
            gpu.queue.submit([encoder.finish()]);
            let slice = buffer.slice(..);
            slice.map_async(wgpu::MapMode::Read, |result| result.expect("map output"));
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll GPU");
            let pixels = slice.get_mapped_range().expect("read output");
            if color_space == BlitColorSpace::Oklab {
                let l = u16::from_le_bytes([pixels[0], pixels[1]]);
                assert!(
                    (0x38c0..=0x38d8).contains(&l),
                    "unexpected Oklab lightness {l:#x}"
                );
            } else if color_space == BlitColorSpace::Srgb {
                assert!(
                    (190..=193).contains(&pixels[0]) && (63..=65).contains(&pixels[1]),
                    "unexpected sRGB blend: {:?}",
                    &pixels[..4]
                );
            } else {
                assert!(
                    (203..=206).contains(&pixels[0]) && (91..=94).contains(&pixels[1]),
                    "unexpected linear blend: {:?}",
                    &pixels[..4]
                );
            }
        }
    }
}
