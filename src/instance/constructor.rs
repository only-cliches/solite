use blitz_dom::NodeId;
use blitz_dom::UserAgentStylesheet;
use std::cell::RefCell;
use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use blitz_dom::{BaseDocument, DocumentConfig, LocalName, QualName, ns};
use blitz_traits::shell::{ShellProvider, Viewport};
#[cfg(not(target_arch = "wasm32"))]
use notify::{self, RecursiveMode, Watcher};
use serde_json::json;
use tokio::sync::mpsc;
use url::Url;

use crate::fonts::{self, FontFormat};
use crate::js::{JsContext, VirtualSourceFile};
use crate::net::{self, SoliteNetProvider};
use crate::renderer::Painter;
use crate::viewport::ViewportEnvironment;

use super::{Event, InstanceConfig, InstanceError, StylesheetId};
#[cfg(not(target_arch = "wasm32"))]
use super::{FileWatch, RegisterFontError, RegisterImageError};
#[cfg(feature = "jsx-compiler")]
use solite_build as compiler;

#[cfg(not(feature = "jsx-compiler"))]
fn is_jsx_or_ts_module(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "jsx" | "tsx" | "ts"))
}

fn parse_base_url(base_url: &str) -> Result<Url, InstanceError> {
    Url::parse(base_url).map_err(|err| InstanceError::BaseUrl {
        value: base_url.to_string(),
        error: err.to_string(),
    })
}

fn create_document(environment: ViewportEnvironment) -> Rc<RefCell<BaseDocument>> {
    Rc::new(RefCell::new(BaseDocument::new(DocumentConfig {
        viewport: Some(Viewport {
            window_size: environment.physical_size(),
            hidpi_scale: environment.scale_factor as f32,
            zoom: 1.0,
            color_scheme: environment.color_scheme.to_blitz(),
        }),
        // WebAssembly has no system font discovery. Seed the generic CSS
        // families before layout, including when the host supplies no fonts.
        #[cfg(target_arch = "wasm32")]
        font_ctx: Some(blitz_dom::build_single_font_ctx(include_bytes!(
            "../../assets/FiraMono-Medium.ttf"
        ))),
        ..Default::default()
    })))
}

struct RenderTargets {
    painter: Painter,
    texture: wgpu::Texture,
    texture_view: wgpu::TextureView,
}

fn create_render_targets(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    width: u32,
    height: u32,
) -> RenderTargets {
    let (texture, texture_view) = create_output_texture(device, width, height);
    let painter = Painter::new(Arc::clone(device), Arc::clone(queue), width, height);

    RenderTargets {
        painter,
        texture,
        texture_view,
    }
}

pub(super) fn create_output_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("solite"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        // STORAGE_BINDING lets Vello paint into this texture directly via its
        // compute pipeline (see renderer::Painter). COPY_SRC supports the
        // capture/test readback helpers.
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, texture_view)
}

#[allow(dead_code)] // The public constructors are provided by the worker-backed handle.
impl super::InstanceCore {
    /// Create a new instance.
    ///
    /// `component_source` is evaluated as an ES module. Bridge globals
    /// (`__sol_createElement`, etc.) and the `solite-runtime` module are
    /// pre-installed so the component can import and use them.
    ///
    /// Returns the instance and a channel receiver for JS-emitted events.
    pub(crate) fn new_inner(
        config: InstanceConfig,
        component_source: &str,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        let InstanceConfig {
            width,
            height,
            scale_factor,
            stylesheets: initial_stylesheets,
            document_scroll,
            base_url: base_url_config,
            initial_state,
            registered_resources,
            device,
            queue,
        } = config;

        let viewport_environment = ViewportEnvironment::new(width, height, scale_factor);
        let (phys_w, phys_h) = viewport_environment.physical_size();

        // --- Document ---
        let doc = create_document(viewport_environment);

        // --- Resource provider (images, fonts) ---
        let net_provider = Arc::new(SoliteNetProvider::new());
        for (url, bytes) in registered_resources {
            net_provider.register(url, bytes);
        }
        let base_url_str = base_url_config.unwrap_or_else(net::default_base_url);
        let base_url = Rc::new(RefCell::new(parse_base_url(&base_url_str)?));
        {
            let mut d = doc.borrow_mut();
            d.set_net_provider(net_provider.clone() as Arc<dyn blitz_traits::net::NetProvider>);
            d.set_base_url(&base_url.borrow().to_string());
        }

        // Create a <body>-like container element directly under the document root.
        let container_id = {
            let mut d = doc.borrow_mut();
            create_container_element(&mut d, document_scroll)
        };

        apply_viewport_environment_styles(
            &doc,
            container_id,
            viewport_environment,
            document_scroll,
        );

        // --- Initial stylesheets (registered before mount so first paint is styled) ---
        let (stylesheets, next_stylesheet_id) =
            register_initial_stylesheets(&doc, &initial_stylesheets);

        let wake = Arc::new(tokio::sync::Notify::new());

        // --- State ---
        let initial_state = initial_state.unwrap_or_else(|| json!({}));
        let state = super::StateHandle::new_with_wake(initial_state.clone(), Arc::clone(&wake));

        // --- Events ---
        let (event_tx, event_rx) = mpsc::unbounded_channel::<Event>();

        // --- JS context ---
        let js = JsContext::new(Rc::clone(&doc), Rc::clone(&base_url))?;
        js.mount(
            component_source,
            container_id,
            &state,
            Some(initial_state),
            event_tx.clone(),
        )?;

        // --- render targets ---
        let render_targets = create_render_targets(&device, &queue, phys_w, phys_h);

        let instance = Self {
            width: viewport_environment.logical_width,
            height: viewport_environment.logical_height,
            scale_factor: viewport_environment.scale_factor,
            viewport: viewport_environment,
            keyboard_frame: None,
            text_input_session: 0,
            text_input_activation: 0,
            device,
            doc,
            js,
            painter: render_targets.painter,
            texture: Arc::new(render_targets.texture),
            texture_view: render_targets.texture_view,
            state,
            synced: Default::default(),
            event_tx,
            container_id,
            document_scroll,
            pointers: Default::default(),
            hovered_node_id: None,
            active_node_id: None,
            focused_node_id: None,
            focus: Default::default(),
            clipboard: None,
            editor_menu: None,
            host_text_context_menu: false,
            text_context_menu_request: None,
            editor_gesture: Default::default(),
            needs_paint: true,
            needs_layout: true,
            blink_only: false,
            document_revision: 0,
            #[cfg(test)]
            layout_passes: 0,
            animation_origin: web_time::Instant::now(),
            wake,
            stylesheets,
            next_stylesheet_id,
            scrollbars: Vec::new(),
            spinners: Vec::new(),
            momentum: None,
            scrollbar_theme: None,
            net_provider,
            base_url,
        };

        Ok((instance, event_rx))
    }

    /// Create a new instance.
    ///
    /// `component_source` is evaluated as an ES module. Bridge globals
    /// (`__sol_createElement`, etc.) and the `solite-runtime` module are
    /// pre-installed so the component can import and use them.
    ///
    /// Returns the instance and a channel receiver for JS-emitted events.
    #[cfg(not(test))]
    pub fn new(
        config: InstanceConfig,
        component_source: &str,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        Self::new_inner(config, component_source)
    }

    /// Create a new instance.
    ///
    /// `component_source` is evaluated as an ES module. Bridge globals
    /// (`__sol_createElement`, etc.) and the `solite-runtime` module are
    /// pre-installed so the component can import and use them.
    ///
    /// Returns the instance and a channel receiver for JS-emitted events.
    #[cfg(test)]
    pub fn new(
        config: InstanceConfig,
        component_source: &str,
    ) -> (Self, mpsc::UnboundedReceiver<Event>) {
        Self::new_inner(config, component_source).expect("instance initialization failed")
    }

    /// Create a new instance from a component file or source root directory.
    ///
    /// If `component_path` is a file, it is loaded directly. If it is a
    /// directory, the loader looks for `index.tsx`, `app.tsx`, or `main.tsx` (and the
    /// matching `.jsx`, `.ts`, `.js`, and `.mjs` variants) in that directory
    /// and mounts the first match.
    ///
    /// Returns the instance and a channel receiver for JS-emitted events.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn new_from_file_inner(
        config: InstanceConfig,
        component_path: &Path,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        let component_path = crate::js::resolve_component_entrypoint(component_path);

        let component_source = std::fs::read_to_string(&component_path)?;
        #[cfg(feature = "jsx-compiler")]
        let component_source =
            compiler::compile_component_source(&component_path, &component_source)?;
        #[cfg(not(feature = "jsx-compiler"))]
        if is_jsx_or_ts_module(&component_path) {
            return Err(InstanceError::UnsupportedJsxModule {
                path: component_path.to_string_lossy().to_string(),
            });
        }
        let component_path = component_path.to_string_lossy().to_string();

        let InstanceConfig {
            width,
            height,
            scale_factor,
            stylesheets: initial_stylesheets,
            document_scroll,
            base_url: base_url_config,
            initial_state,
            registered_resources,
            device,
            queue,
        } = config;

        let viewport_environment = ViewportEnvironment::new(width, height, scale_factor);
        let (phys_w, phys_h) = viewport_environment.physical_size();

        // --- Document ---
        let doc = create_document(viewport_environment);

        // --- Resource provider (images, fonts) ---
        let net_provider = Arc::new(SoliteNetProvider::new());
        for (url, bytes) in registered_resources {
            net_provider.register(url, bytes);
        }
        // When loading from a file, default the base URL to the file's parent
        // directory so sibling images/fonts referenced relatively (`<img
        // src="logo.png">` next to the component) resolve correctly.
        let base_url_str = base_url_config.unwrap_or_else(|| {
            std::path::Path::new(&component_path)
                .parent()
                .and_then(|parent| Url::from_directory_path(parent).ok())
                .map(|u| u.to_string())
                .unwrap_or_else(net::default_base_url)
        });
        let base_url = Rc::new(RefCell::new(parse_base_url(&base_url_str)?));
        {
            let mut d = doc.borrow_mut();
            d.set_net_provider(net_provider.clone() as Arc<dyn blitz_traits::net::NetProvider>);
            d.set_base_url(&base_url.borrow().to_string());
        }

        // Create a <body>-like container element directly under the document root.
        let container_id = {
            let mut d = doc.borrow_mut();
            create_container_element(&mut d, document_scroll)
        };

        apply_viewport_environment_styles(
            &doc,
            container_id,
            viewport_environment,
            document_scroll,
        );

        // --- Initial stylesheets (registered before mount so first paint is styled) ---
        let (stylesheets, next_stylesheet_id) =
            register_initial_stylesheets(&doc, &initial_stylesheets);

        let wake = Arc::new(tokio::sync::Notify::new());

        // --- State ---
        let initial_state = initial_state.unwrap_or_else(|| json!({}));
        let state = super::StateHandle::new_with_wake(initial_state.clone(), Arc::clone(&wake));

        // --- Events ---
        let (event_tx, event_rx) = mpsc::unbounded_channel::<Event>();

        // --- JS context ---
        let js = JsContext::new_with_module_base(
            Rc::clone(&doc),
            Some(std::path::Path::new(&component_path)),
            Rc::clone(&base_url),
        )?;
        js.mount_with_module_path(
            &component_path,
            &component_source,
            container_id,
            &state,
            Some(initial_state),
            event_tx.clone(),
        )?;

        // --- render targets ---
        let render_targets = create_render_targets(&device, &queue, phys_w, phys_h);

        let instance = Self {
            width: viewport_environment.logical_width,
            height: viewport_environment.logical_height,
            scale_factor: viewport_environment.scale_factor,
            viewport: viewport_environment,
            keyboard_frame: None,
            text_input_session: 0,
            text_input_activation: 0,
            device,
            doc,
            js,
            painter: render_targets.painter,
            texture: Arc::new(render_targets.texture),
            texture_view: render_targets.texture_view,
            state,
            synced: Default::default(),
            event_tx,
            container_id,
            document_scroll,
            pointers: Default::default(),
            hovered_node_id: None,
            active_node_id: None,
            focused_node_id: None,
            focus: Default::default(),
            clipboard: None,
            editor_menu: None,
            host_text_context_menu: false,
            text_context_menu_request: None,
            editor_gesture: Default::default(),
            needs_paint: true,
            needs_layout: true,
            blink_only: false,
            document_revision: 0,
            #[cfg(test)]
            layout_passes: 0,
            animation_origin: web_time::Instant::now(),
            wake,
            stylesheets,
            next_stylesheet_id,
            scrollbars: Vec::new(),
            spinners: Vec::new(),
            momentum: None,
            scrollbar_theme: None,
            net_provider,
            base_url,
        };

        Ok((instance, event_rx))
    }

    /// Create a new instance from a component file or source root directory.
    ///
    /// If `component_path` is a file, it is loaded directly. If it is a
    /// directory, the loader looks for `index.tsx`, `app.tsx`, or `main.tsx` (and the
    /// matching `.jsx`, `.ts`, `.js`, and `.mjs` variants) in that directory
    /// and mounts the first match.
    ///
    /// Returns the instance and a channel receiver for JS-emitted events.
    #[cfg(not(any(test, target_arch = "wasm32")))]
    pub fn new_from_file(
        config: InstanceConfig,
        component_path: &Path,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        Self::new_from_file_inner(config, component_path)
    }

    /// Create a new instance from a component file or source root directory.
    ///
    /// If `component_path` is a file, it is loaded directly. If it is a
    /// directory, the loader looks for `index.tsx`, `app.tsx`, or `main.tsx` (and the
    /// matching `.jsx`, `.ts`, `.js`, and `.mjs` variants) in that directory
    /// and mounts the first match.
    ///
    /// Returns the instance and a channel receiver for JS-emitted events.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn new_from_file(
        config: InstanceConfig,
        component_path: &Path,
    ) -> (Self, mpsc::UnboundedReceiver<Event>) {
        Self::new_from_file_inner(config, component_path).expect("instance initialization failed")
    }

    /// Create a new instance from a source root directory.
    #[cfg(not(any(test, target_arch = "wasm32")))]
    pub fn new_from_dir(
        config: InstanceConfig,
        source_dir: &Path,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        Self::new_from_file_inner(config, source_dir)
    }

    /// Create a new instance from a source root directory.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn new_from_dir(
        config: InstanceConfig,
        source_dir: &Path,
    ) -> (Self, mpsc::UnboundedReceiver<Event>) {
        Self::new_from_file(config, source_dir)
    }

    /// Create a new instance from a virtual file list.
    ///
    /// The file paths are resolved relative to the virtual project root. The
    /// loader looks for `index.tsx`, `app.tsx`, or `main.tsx` (and matching `.jsx`, `.ts`,
    /// `.js`, and `.mjs` variants) in the provided list and mounts the first
    /// match.
    pub(crate) fn new_from_virtual_files_inner(
        config: InstanceConfig,
        files: Vec<VirtualSourceFile>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        let component_path = crate::js::resolve_virtual_entrypoint(&files);
        let component_source = files
            .iter()
            .find(|file| file.path == component_path)
            .map(|file| file.source.clone())
            .ok_or_else(|| InstanceError::MissingVirtualEntrypoint {
                path: component_path.clone(),
            })?;
        let component_source = {
            #[cfg(feature = "jsx-compiler")]
            {
                compiler::compile_component_source(Path::new(&component_path), &component_source)?
            }
            #[cfg(not(feature = "jsx-compiler"))]
            {
                if is_jsx_or_ts_module(Path::new(&component_path)) {
                    return Err(InstanceError::UnsupportedJsxModule {
                        path: component_path,
                    });
                }
                component_source
            }
        };

        let InstanceConfig {
            width,
            height,
            scale_factor,
            stylesheets: initial_stylesheets,
            document_scroll,
            base_url: base_url_config,
            initial_state,
            registered_resources,
            device,
            queue,
        } = config;

        let viewport_environment = ViewportEnvironment::new(width, height, scale_factor);
        let (phys_w, phys_h) = viewport_environment.physical_size();

        // --- Document ---
        let doc = create_document(viewport_environment);

        // --- Resource provider (images, fonts) ---
        let net_provider = Arc::new(SoliteNetProvider::new());
        for (url, bytes) in registered_resources {
            net_provider.register(url, bytes);
        }
        let base_url_str = base_url_config.unwrap_or_else(net::default_base_url);
        let base_url = Rc::new(RefCell::new(parse_base_url(&base_url_str)?));
        {
            let mut d = doc.borrow_mut();
            d.set_net_provider(net_provider.clone() as Arc<dyn blitz_traits::net::NetProvider>);
            d.set_base_url(&base_url.borrow().to_string());
        }

        // Create a <body>-like container element directly under the document root.
        let container_id = {
            let mut d = doc.borrow_mut();
            create_container_element(&mut d, document_scroll)
        };

        apply_viewport_environment_styles(
            &doc,
            container_id,
            viewport_environment,
            document_scroll,
        );

        // --- Initial stylesheets (registered before mount so first paint is styled) ---
        let (stylesheets, next_stylesheet_id) =
            register_initial_stylesheets(&doc, &initial_stylesheets);

        let wake = Arc::new(tokio::sync::Notify::new());

        // --- State ---
        let initial_state = initial_state.unwrap_or_else(|| json!({}));
        let state = super::StateHandle::new_with_wake(initial_state.clone(), Arc::clone(&wake));

        // --- Events ---
        let (event_tx, event_rx) = mpsc::unbounded_channel::<Event>();

        // --- JS context ---
        let js = JsContext::new_with_virtual_files(Rc::clone(&doc), files, Rc::clone(&base_url))?;
        js.mount_with_module_path(
            &component_path,
            &component_source,
            container_id,
            &state,
            Some(initial_state),
            event_tx.clone(),
        )?;

        // --- render targets ---
        let render_targets = create_render_targets(&device, &queue, phys_w, phys_h);

        let instance = Self {
            width: viewport_environment.logical_width,
            height: viewport_environment.logical_height,
            scale_factor: viewport_environment.scale_factor,
            viewport: viewport_environment,
            keyboard_frame: None,
            text_input_session: 0,
            text_input_activation: 0,
            device,
            doc,
            js,
            painter: render_targets.painter,
            texture: Arc::new(render_targets.texture),
            texture_view: render_targets.texture_view,
            state,
            synced: Default::default(),
            event_tx,
            container_id,
            document_scroll,
            pointers: Default::default(),
            hovered_node_id: None,
            active_node_id: None,
            focused_node_id: None,
            focus: Default::default(),
            clipboard: None,
            editor_menu: None,
            host_text_context_menu: false,
            text_context_menu_request: None,
            editor_gesture: Default::default(),
            needs_paint: true,
            needs_layout: true,
            blink_only: false,
            document_revision: 0,
            #[cfg(test)]
            layout_passes: 0,
            animation_origin: web_time::Instant::now(),
            wake,
            stylesheets,
            next_stylesheet_id,
            scrollbars: Vec::new(),
            spinners: Vec::new(),
            momentum: None,
            scrollbar_theme: None,
            net_provider,
            base_url,
        };

        Ok((instance, event_rx))
    }

    /// Create a new instance from a virtual file list.
    ///
    /// The file paths are resolved relative to the virtual project root. The
    /// loader looks for `index.tsx`, `app.tsx`, or `main.tsx` (and matching `.jsx`, `.ts`,
    /// `.js`, and `.mjs` variants) in the provided list and mounts the first
    /// match.
    #[cfg(not(test))]
    pub fn new_from_virtual_files(
        config: InstanceConfig,
        files: Vec<VirtualSourceFile>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), InstanceError> {
        Self::new_from_virtual_files_inner(config, files)
    }

    /// Create a new instance from a virtual file list.
    ///
    /// The file paths are resolved relative to the virtual project root. The
    /// loader looks for `index.tsx`, `app.tsx`, or `main.tsx` (and matching `.jsx`, `.ts`,
    /// `.js`, and `.mjs` variants) in the provided list and mounts the first
    /// match.
    #[cfg(test)]
    pub fn new_from_virtual_files(
        config: InstanceConfig,
        files: Vec<VirtualSourceFile>,
    ) -> (Self, mpsc::UnboundedReceiver<Event>) {
        Self::new_from_virtual_files_inner(config, files).expect("instance initialization failed")
    }

    /// Set the document shell provider after construction.
    ///
    /// This is used by hosts that need clipboard / redraw hooks or other
    /// shell integration. Install a Solite clipboard with `set_clipboard`
    /// to enable paste in Solite's editors.
    pub fn set_shell_provider(&self, shell_provider: Arc<dyn ShellProvider>) {
        self.doc.borrow_mut().set_shell_provider(shell_provider);
    }

    /// Set the base URL used to resolve relative `<img src>` / CSS `url(...)`
    /// references.
    ///
    /// Returns `false` if `url` is not a valid absolute URL. Affects
    /// subsequent attribute writes only — previously-loaded images keep their
    /// cached bytes.
    pub fn set_base_url(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url) else {
            return false;
        };
        *self.base_url.borrow_mut() = parsed.clone();
        self.doc.borrow_mut().set_base_url(parsed.as_str());
        true
    }

    /// Register a custom font from raw bytes (TTF, OTF, WOFF, or WOFF2).
    ///
    /// `family` is the CSS-visible family name; subsequent `font-family:
    /// '<family>'` declarations in CSS or inline styles match this font.
    /// The font is installed by injecting a synthetic `@font-face` rule and
    /// serving the bytes through the document's NetProvider, so the rest of
    /// the rendering pipeline (parley shaping, blitz `@font-face`
    /// registration, inline-context invalidation) runs unchanged.
    ///
    /// Returns an opaque [`StylesheetId`] that identifies the synthetic
    /// `@font-face` stylesheet — pass it to [`Self::remove_stylesheet`] to
    /// drop the host-tracked entry. (Note: blitz's `parley` font collection
    /// itself does not currently support unregistering a font, so the bytes
    /// remain available to text layout for the rest of the document's
    /// lifetime.)
    pub fn register_font_bytes(
        &mut self,
        family: &str,
        bytes: Vec<u8>,
        format: FontFormat,
    ) -> StylesheetId {
        let registered = fonts::register(&self.net_provider, family, bytes, format);
        // Plumb the @font-face rule through a real <style> node so blitz's
        // `add_stylesheet_for_node` path runs and `fetch_font_face` is
        // called against our NetProvider — `add_user_agent_stylesheet` does
        // NOT fire the font-face fetch path.
        let id = StylesheetId(self.next_stylesheet_id);
        self.next_stylesheet_id += 1;
        {
            let mut doc = self.doc.borrow_mut();
            let style_id = doc
                .mutate()
                .create_element(font_face_style_qual(), Vec::new());
            let text_id = doc.create_text_node(&registered.css);
            doc.mutate().append_children(style_id, &[text_id]);
            doc.mutate().append_children(self.container_id, &[style_id]);
            doc.process_style_element(style_id);
        }
        self.stylesheets
            .insert(id, UserAgentStylesheet::parse(&registered.css));
        self.invalidate_layout();
        id
    }

    /// Register a custom font from a file on disk.
    ///
    /// The font format is inferred from the file extension (`.ttf`, `.otf`,
    /// `.woff`, `.woff2`); pass [`Self::register_font_bytes`] explicitly if
    /// you need to override.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn register_font_from_path(
        &mut self,
        family: &str,
        path: &Path,
    ) -> Result<StylesheetId, RegisterFontError> {
        let format = FontFormat::from_path(path).ok_or(RegisterFontError::UnknownFormat)?;
        let bytes = std::fs::read(path).map_err(RegisterFontError::Io)?;
        Ok(self.register_font_bytes(family, bytes, format))
    }

    /// Register raw image bytes under a URL the document's net provider will
    /// serve synchronously.
    ///
    /// After calling this, any `<img src="…">` (or CSS `url(…)`) that
    /// references `url` will be served from memory rather than hitting the
    /// filesystem or network. Use any URL scheme that does not conflict with
    /// `file://`, `data:`, `http://`, or `https://` — e.g.
    /// `"solite-image://my-icon"`.
    pub fn register_image_bytes(&self, url: impl Into<String>, bytes: Vec<u8>) {
        self.net_provider.register(url, bytes);
    }

    /// Register an image from a file on disk under `url`.
    ///
    /// Reads the file once and hands the bytes to [`Self::register_image_bytes`].
    /// After this call succeeds the file is no longer required at runtime.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn register_image_from_path(
        &self,
        url: impl Into<String>,
        path: &Path,
    ) -> Result<(), RegisterImageError> {
        let bytes = std::fs::read(path).map_err(RegisterImageError::Io)?;
        self.register_image_bytes(url, bytes);
        Ok(())
    }

    /// Start watching a component path and receive changed file paths.
    /// Keep the returned [`FileWatch`] alive; dropping it stops the watch.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn watch_files(component_path: &Path) -> notify::Result<FileWatch> {
        let component_path = component_path
            .canonicalize()
            .unwrap_or_else(|_| component_path.to_path_buf());
        let watch_root = if component_path.is_dir() {
            component_path.clone()
        } else {
            component_path.parent().map_or_else(
                || Path::new(".").to_path_buf(),
                |parent| parent.to_path_buf(),
            )
        };

        let (tx, rx) = std::sync::mpsc::channel::<PathBuf>();
        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(event) = res {
                    for path in event.paths {
                        let _ = tx.send(path);
                    }
                }
            })?;
        watcher.watch(&watch_root, RecursiveMode::Recursive)?;

        Ok(FileWatch {
            root: component_path,
            changed: rx,
            _watcher: watcher,
        })
    }
}

fn register_initial_stylesheets(
    doc: &Rc<RefCell<BaseDocument>>,
    sources: &[String],
) -> (
    std::collections::HashMap<StylesheetId, UserAgentStylesheet>,
    u64,
) {
    let mut map = std::collections::HashMap::new();
    let mut d = doc.borrow_mut();
    // Always register the select popup UA stylesheet first so host stylesheets
    // can override it. It is intentionally not tracked in the host-visible
    // stylesheet map.
    d.add_user_agent_stylesheet(UserAgentStylesheet::parse(crate::select::POPUP_UA_CSS));
    d.add_user_agent_stylesheet(UserAgentStylesheet::parse(
        r#"
        button, input[type="submit"], input[type="reset"], input[type="button"] {
            display: inline-flex;
            align-items: center;
            justify-content: center;
            cursor: pointer;
        }
        :where(button, [role="button"], input:is([type="button" i], [type="submit" i], [type="reset" i], [type="image" i])) {
            cursor: pointer;
        }
        :where(textarea, [role="textbox"], input:not([type="button" i], [type="submit" i], [type="reset" i], [type="image" i], [type="checkbox" i], [type="radio" i], [type="range" i], [type="color" i], [type="file" i], [type="hidden" i])) {
            cursor: text;
        }
        "#,
    ));
    for (i, css) in sources.iter().enumerate() {
        let sheet = UserAgentStylesheet::parse(css);
        d.add_user_agent_stylesheet(sheet.clone());
        map.insert(StylesheetId(i as u64), sheet);
    }
    (map, sources.len() as u64)
}

fn apply_viewport_environment_styles(
    doc: &Rc<RefCell<BaseDocument>>,
    container_id: NodeId,
    environment: ViewportEnvironment,
    document_scroll: bool,
) {
    let environment = environment.normalized();
    let mut doc = doc.borrow_mut();
    let mut m = doc.mutate();
    for (name, value) in environment.css_variables() {
        m.set_style_property(container_id, name, &value);
    }
    for (name, value) in environment.data_attributes() {
        m.set_attribute(container_id, attr_qual(name), value);
    }
    if document_scroll {
        m.set_style_property(
            container_id,
            "height",
            &format!("{}px", environment.logical_height),
        );
        m.set_style_property(container_id, "overflow-y", "auto");
    }
}

fn create_container_element(doc: &mut BaseDocument, document_scroll: bool) -> NodeId {
    let root = doc.root_node().id;
    let mut dom = doc.mutate();
    let container = dom.create_element(blitz_dom::qual_name!("div"), vec![]);
    let parent = if document_scroll {
        // Blitz propagates root overflow to the viewport. Keep Solite's
        // scroll container inside the root so it retains its own offset.
        let html = dom.create_element(blitz_dom::qual_name!("html"), vec![]);
        dom.append_children(root, &[html]);
        html
    } else {
        root
    };
    dom.append_children(parent, &[container]);
    container
}

fn font_face_style_qual() -> QualName {
    QualName::new(None, ns!(html), LocalName::from("style"))
}

fn attr_qual(name: &str) -> QualName {
    QualName::new(None, ns!(), LocalName::from(name))
}
