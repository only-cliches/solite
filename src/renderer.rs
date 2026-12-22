use anyrender::PaintScene;
use blitz_dom::BaseDocument;
use kurbo::{Affine, Rect};
use peniko::Fill;
use std::sync::Arc;

use crate::scrollbar::{ScrollbarColors, ScrollbarRegion};
use crate::spinner::NumberSpinner;
#[cfg(not(target_os = "ios"))]
use crate::vello_scene::{TextureHandles, VelloScenePainter};
#[cfg(target_os = "ios")]
use anyrender_skia::{SkiaSceneCache, SkiaScenePainter};
#[cfg(target_os = "ios")]
use skia_safe::{AlphaType, Color, ColorType, ImageInfo, SurfaceProps, surfaces};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InputCaret {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: peniko::Color,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct InputSelection {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

struct CaretPatch {
    carets: Vec<InputCaret>,
    region: (u32, u32, u32, u32),
    texture: wgpu::Texture,
}

/// Renderer: blitz-dom layout + paint via the platform-selected backend.
pub(crate) struct Painter {
    width: u32,
    height: u32,
    previous_carets: Vec<InputCaret>,
    patches: Vec<CaretPatch>,
    #[cfg(test)]
    pub(crate) partial_paints: usize,
    #[cfg(all(not(target_os = "ios"), not(target_arch = "wasm32")))]
    schedule: Arc<crate::renderer_schedule::DeviceSchedule>,
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    #[cfg(not(target_os = "ios"))]
    vello: vello::Renderer,
    #[cfg(not(target_os = "ios"))]
    scene: vello::Scene,
    /// Vello image handles for any `<img>`/`background-image` textures
    /// registered while painting the scene.
    #[cfg(not(target_os = "ios"))]
    texture_handles: TextureHandles,
    #[cfg(target_os = "ios")]
    skia_cache: SkiaSceneCache,
    #[cfg(target_os = "ios")]
    pixels: Vec<u8>,
}

impl Painter {
    pub fn new(
        _device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        width: u32,
        height: u32,
    ) -> Self {
        #[cfg(not(target_os = "ios"))]
        let vello = vello::Renderer::new(
            &_device,
            vello::RendererOptions {
                use_cpu: false,
                num_init_threads: vello_init_threads(),
                antialiasing_support: vello::AaSupport::area_only(),
                pipeline_cache: None,
            },
        )
        .expect("create vello renderer on host device");
        Self {
            width,
            height,
            previous_carets: Vec::new(),
            patches: Vec::new(),
            #[cfg(test)]
            partial_paints: 0,
            #[cfg(all(not(target_os = "ios"), not(target_arch = "wasm32")))]
            schedule: crate::renderer_schedule::DeviceSchedule::for_device(&_device),
            device: _device,
            queue,
            #[cfg(not(target_os = "ios"))]
            vello,
            #[cfg(not(target_os = "ios"))]
            scene: vello::Scene::new(),
            #[cfg(not(target_os = "ios"))]
            texture_handles: TextureHandles::default(),
            #[cfg(target_os = "ios")]
            skia_cache: SkiaSceneCache::new(),
            #[cfg(target_os = "ios")]
            pixels: Vec::new(),
        }
    }

    /// The host queue, so the instance can read the rendered texture back.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn queue(&self) -> &Arc<wgpu::Queue> {
        &self.queue
    }

    /// Resolve document layout and paint directly into `target`.
    pub fn paint(
        &mut self,
        document: &mut BaseDocument,
        scrollbars: &[ScrollbarRegion],
        input_selections: &[InputSelection],
        input_carets: &[InputCaret],
        number_spinners: &[NumberSpinner],
        theme_override: Option<ScrollbarColors>,
        scale: f64,
        blink_only: bool,
        target: &wgpu::Texture,
        #[cfg(not(target_os = "ios"))] view: &wgpu::TextureView,
    ) {
        if self.width == 0 || self.height == 0 {
            return;
        }

        // Only blink-only paints can reuse bytes from previous frames. Both
        // states are captured from full paints to preserve backend pixel output.
        let region = blink_only
            .then(|| {
                caret_damage(
                    &self.previous_carets,
                    input_carets,
                    scale,
                    self.width,
                    self.height,
                )
            })
            .flatten();
        self.previous_carets.clear();
        self.previous_carets.extend_from_slice(input_carets);
        if let Some(region) = region {
            if let Some(patch) = self
                .patches
                .iter()
                .find(|patch| patch.region == region && patch.carets == input_carets)
            {
                let _span = crate::profile::span("caret_patch");
                let (surface, patch_copy, size) = patch_copies(target, patch);
                self.copy_pixels(patch_copy, surface, size);
                #[cfg(test)]
                {
                    self.partial_paints += 1;
                }
                return;
            }
        } else {
            self.patches.clear();
        }

        #[cfg(not(target_os = "ios"))]
        {
            // Build the Vello scene from the resolved document + overlays.
            {
                let _span = crate::profile::span("scene");
                let mut scene = VelloScenePainter::new(
                    &mut self.vello,
                    &mut self.texture_handles,
                    &mut self.scene,
                );
                blitz_paint::paint_scene(&mut scene, document, 1.0, self.width, self.height, 0, 0);
                paint_input_selections(&mut scene, input_selections, scale);
                paint_input_carets(&mut scene, input_carets, scale);
                crate::scrollbar::paint_scrollbars(
                    &mut scene,
                    document,
                    scrollbars,
                    scale,
                    theme_override,
                );
                crate::spinner::paint_number_spinners(&mut scene, number_spinners, scale);
            }

            // Rasterize straight into the host texture on the host device. No CPU
            // readback, no re-upload. `target` must be `Rgba8Unorm` with
            // `STORAGE_BINDING` (see `Instance` texture allocation).
            #[cfg(not(target_arch = "wasm32"))]
            let _permit = {
                let _wait = crate::profile::span("submission_wait");
                self.schedule.enter()
            };
            let _span = crate::profile::span("submission");
            self.vello
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    &self.scene,
                    view,
                    &vello::RenderParams {
                        base_color: peniko::Color::TRANSPARENT,
                        width: self.width,
                        height: self.height,
                        antialiasing_method: vello::AaConfig::Area,
                    },
                )
                .expect("vello render_to_texture");

            // Free the scene's retained geometry until the next frame.
            self.scene.reset();
        }

        #[cfg(target_os = "ios")]
        {
            let image_info = ImageInfo::new(
                (self.width as i32, self.height as i32),
                ColorType::RGBA8888,
                AlphaType::Premul,
                None,
            );
            self.pixels.resize(image_info.compute_min_byte_size(), 0);
            {
                let _span = crate::profile::span("skia");
                let mut surface = surfaces::wrap_pixels(
                    &image_info,
                    &mut self.pixels,
                    None,
                    Some(&SurfaceProps::default()),
                )
                .expect("create Skia CPU surface");
                surface.canvas().clear(Color::TRANSPARENT);
                let mut scene = SkiaScenePainter::new(surface.canvas(), &mut self.skia_cache);
                paint_document(
                    &mut scene,
                    document,
                    scrollbars,
                    input_selections,
                    input_carets,
                    number_spinners,
                    theme_override,
                    scale,
                    self.width,
                    self.height,
                );
            }
            // Skia's CPU surface stores premultiplied RGBA. Solite's public
            // texture and blit pipeline use straight alpha, so convert before
            // uploading to keep host-side composition over 3D content correct.
            let convert = crate::profile::span("alpha");
            unpremultiply_rgba(&mut self.pixels);
            drop(convert);
            let _upload = crate::profile::span("upload");
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &self.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.width * 4),
                    rows_per_image: Some(self.height),
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
            self.skia_cache.next_gen();
        }
        if let Some(region) = region {
            let (_, _, width, height) = region;
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("solite caret patch"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let patch = CaretPatch {
                carets: input_carets.to_vec(),
                region,
                texture,
            };
            let (surface, patch_copy, size) = patch_copies(target, &patch);
            self.copy_pixels(surface, patch_copy, size);
            if self.patches.len() == 2 {
                self.patches.remove(0);
            }
            self.patches.push(patch);
        }
    }

    fn copy_pixels(
        &self,
        source: wgpu::TexelCopyTextureInfo<'_>,
        destination: wgpu::TexelCopyTextureInfo<'_>,
        size: wgpu::Extent3d,
    ) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(source, destination, size);
        self.queue.submit([encoder.finish()]);
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        // The output texture is reallocated by the caller.
        self.patches.clear();
        self.previous_carets.clear();
        self.width = width;
        self.height = height;
    }
}

fn patch_copies<'a>(
    target: &'a wgpu::Texture,
    patch: &'a CaretPatch,
) -> (
    wgpu::TexelCopyTextureInfo<'a>,
    wgpu::TexelCopyTextureInfo<'a>,
    wgpu::Extent3d,
) {
    let (x, y, width, height) = patch.region;
    (
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..target.as_image_copy()
        },
        patch.texture.as_image_copy(),
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    )
}

fn caret_damage(
    previous: &[InputCaret],
    next: &[InputCaret],
    scale: f64,
    width: u32,
    height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let mut bounds: Option<Rect> = None;
    for caret in previous.iter().chain(next) {
        let [x, y, w, h] = [caret.x, caret.y, caret.width, caret.height];
        if ![x, y, w, h].iter().all(|v| v.is_finite()) {
            return None;
        }
        let rect = Affine::scale(scale).transform_rect_bbox(Rect::new(
            x.into(),
            y.into(),
            (x + w).into(),
            (y + h).into(),
        ));
        bounds = Some(bounds.map_or(rect, |bounds| bounds.union(rect)));
    }
    let bounds = bounds?.inflate(1.0, 1.0);
    let x = bounds.x0.floor().clamp(0.0, width.into()) as u32;
    let y = bounds.y0.floor().clamp(0.0, height.into()) as u32;
    let w = bounds.x1.ceil().clamp(x.into(), width.into()) as u32 - x;
    let h = bounds.y1.ceil().clamp(y.into(), height.into()) as u32 - y;
    (w > 0 && h > 0 && u64::from(w) * u64::from(h) <= u64::from(width) * u64::from(height) / 8)
        .then_some((x, y, w, h))
}

#[cfg(any(target_os = "ios", test))]
fn unpremultiply_rgba(pixels: &mut [u8]) {
    for rgba in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(rgba[3]);
        if alpha == 255 {
            continue;
        }
        if alpha == 0 {
            rgba[..3].fill(0);
            continue;
        }
        for channel in &mut rgba[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

#[cfg(target_os = "ios")]
fn paint_document(
    scene: &mut impl PaintScene,
    document: &mut BaseDocument,
    scrollbars: &[ScrollbarRegion],
    input_selections: &[InputSelection],
    input_carets: &[InputCaret],
    number_spinners: &[NumberSpinner],
    theme_override: Option<ScrollbarColors>,
    scale: f64,
    width: u32,
    height: u32,
) {
    blitz_paint::paint_scene(scene, document, 1.0, width, height, 0, 0);
    paint_input_selections(scene, input_selections, scale);
    paint_input_carets(scene, input_carets, scale);
    crate::scrollbar::paint_scrollbars(scene, document, scrollbars, scale, theme_override);
    crate::spinner::paint_number_spinners(scene, number_spinners, scale);
}

/// Vello's recommended shader-init threading: single-threaded on macOS (a known
/// driver workaround), all cores elsewhere. Mirrors `anyrender_vello`.
#[cfg(not(target_os = "ios"))]
fn vello_init_threads() -> Option<std::num::NonZeroUsize> {
    #[cfg(target_os = "macos")]
    {
        std::num::NonZeroUsize::new(1)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn paint_input_selections<S: PaintScene>(scene: &mut S, selections: &[InputSelection], scale: f64) {
    let color = peniko::Color::from_rgba8(180, 213, 255, 150);
    for selection in selections {
        let rect = Rect::new(
            selection.x as f64,
            selection.y as f64,
            (selection.x + selection.width) as f64,
            (selection.y + selection.height) as f64,
        );
        scene.fill(
            Fill::NonZero,
            Affine::scale(scale),
            color,
            None,
            &rect,
            anyrender::AntiAliasing::Enabled,
        );
    }
}

fn paint_input_carets<S: PaintScene>(scene: &mut S, carets: &[InputCaret], scale: f64) {
    for caret in carets {
        let rect = Rect::new(
            caret.x as f64,
            caret.y as f64,
            (caret.x + caret.width) as f64,
            (caret.y + caret.height) as f64,
        );
        scene.fill(
            Fill::NonZero,
            Affine::scale(scale),
            caret.color,
            None,
            &rect,
            anyrender::AntiAliasing::Enabled,
        );
    }
}

#[test]
fn ios_conversion_preserves_opaque_pixels_and_unpremultiplies_translucency() {
    let mut bytes = [1, 2, 3, 255, 32, 64, 128, 128, 1, 1, 1, 0];
    unpremultiply_rgba(&mut bytes);
    assert_eq!(bytes, [1, 2, 3, 255, 64, 128, 255, 128, 0, 0, 0, 0]);
}
