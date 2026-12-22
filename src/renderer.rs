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

#[derive(Debug, Clone, Copy)]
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

/// Renderer: blitz-dom layout + paint via the platform-selected backend.
pub(crate) struct Painter {
    width: u32,
    height: u32,
    #[cfg(not(target_os = "ios"))]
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
            #[cfg(not(target_os = "ios"))]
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
        #[cfg(target_os = "ios")] target: &wgpu::Texture,
        #[cfg(not(target_os = "ios"))] view: &wgpu::TextureView,
    ) {
        if self.width == 0 || self.height == 0 {
            return;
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
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        // The output texture is reallocated by the caller.
        self.width = width;
        self.height = height;
    }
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
