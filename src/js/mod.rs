use blitz_dom::NodeId;
use blitz_dom::UserAgentStylesheet;
mod bridge;
mod console;
mod outbox;
#[cfg(test)]
mod pointer_tests;
mod state;

pub(crate) use bridge::{DomBridge, HandlerMap};

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use blitz_dom::BaseDocument;
use relative_path::{RelativePath, RelativePathBuf};
use rquickjs::loader::{BuiltinLoader, BuiltinResolver, FileResolver, Loader};
use rquickjs::{Context, Ctx, Error, Function, Module, Object, Persistent, Runtime, Value};
use tokio::sync::mpsc::UnboundedSender;
use url::Url;

use std::{fmt, io};

use crate::events::{Event, KeyboardEvent, PointerEvent, PointerKind, PointerPhase};
use crate::state::StateHandle;
#[cfg(feature = "jsx-compiler")]
use solite_build as compiler;

const SOLID_RUNTIME: &str = include_str!("../../js/dist/runtime.js");
const SOLID_JS_RUNTIME: &str = r#"export { createEffect, createMemo, createSignal, createStore, Errored, flush, For, Loading, Match, onCleanup, Repeat, Reveal, Show, Switch, VirtualGrid, VirtualList, untrack } from "solite-runtime";"#;

const DEFAULT_JOB_BUDGET: u32 = 256;
const MODULE_PATTERNS: [&str; 6] = ["{}.js", "{}.mjs", "{}.jsx", "{}.ts", "{}.tsx", "{}.css"];
const ENTRYPOINTS: [&str; 15] = [
    "index.tsx",
    "app.tsx",
    "main.tsx",
    "index.jsx",
    "app.jsx",
    "main.jsx",
    "index.ts",
    "app.ts",
    "main.ts",
    "index.js",
    "app.js",
    "main.js",
    "index.mjs",
    "app.mjs",
    "main.mjs",
];

/// Install the small host hooks used by NodeHandle measurement and scrolling.
/// These operate directly on Blitz's document and do not retain node wrappers.
fn install_layout_bridges(ctx: Ctx<'_>, doc: Rc<RefCell<BaseDocument>>) -> rquickjs::Result<()> {
    let globals = ctx.globals();
    let measure_doc = Rc::clone(&doc);
    globals.set(
        "__sol_measure",
        rquickjs::function::Func::from(move |JsNodeId(node_id): JsNodeId| -> Vec<f64> {
            node_measurement(&measure_doc.borrow(), node_id).to_vec()
        }),
    )?;

    let scroll_doc = Rc::clone(&doc);
    globals.set(
        "__sol_scroll_to",
        rquickjs::function::Func::from(
            move |JsNodeId(node_id): JsNodeId, x: f64, y: f64| -> bool {
                scroll_node_to(&mut scroll_doc.borrow_mut(), node_id, x, y)
            },
        ),
    )?;

    globals.set(
        "__sol_scroll_into_view",
        rquickjs::function::Func::from(move |JsNodeId(node_id): JsNodeId| {
            crate::navigation::reveal(&mut doc.borrow_mut(), node_id);
        }),
    )?;
    Ok(())
}

// The JS runtime exposes numeric handles. Reject IDs outside the safe integer
// range so a recycled Blitz slot can never round to another live node.
#[derive(Clone, Copy, Debug)]
struct JsNodeId(NodeId);

impl<'js> rquickjs::IntoJs<'js> for JsNodeId {
    fn into_js(self, ctx: &rquickjs::Ctx<'js>) -> rquickjs::Result<rquickjs::Value<'js>> {
        let raw = self.0.as_u64();
        if raw >= (1 << 53) {
            return Err(rquickjs::Error::new_into_js("NodeId", "number"));
        }
        raw.into_js(ctx)
    }
}

impl<'js> rquickjs::FromJs<'js> for JsNodeId {
    fn from_js(ctx: &rquickjs::Ctx<'js>, value: rquickjs::Value<'js>) -> rquickjs::Result<Self> {
        let raw = f64::from_js(ctx, value)?;
        if !(0.0..(1u64 << 53) as f64).contains(&raw) || raw.fract() != 0.0 {
            return Err(rquickjs::Error::new_from_js("number", "NodeId"));
        }
        let raw = raw as u64;
        // SlotMap normalizes even versions when decoding raw keys.
        if raw >> 32 & 1 == 0 {
            return Err(rquickjs::Error::new_from_js("number", "NodeId"));
        }
        Ok(Self(NodeId::from_u64(raw)))
    }
}

/// NodeHandle measurement tuple: x, y, width, height, client width/height,
/// scroll width/height, scroll top/left.
fn node_measurement(doc: &BaseDocument, node_id: NodeId) -> [f64; 10] {
    let Some(node) = doc
        .get_node(node_id)
        .filter(|node| node.element_data().is_some())
    else {
        return [0.0; 10];
    };
    let Some(rect) = doc.get_client_bounding_rect(node_id) else {
        return [0.0; 10];
    };
    let layout = node.final_layout();
    let client_width = layout.content_box_width() + layout.padding.left + layout.padding.right;
    let client_height = layout.content_box_height() + layout.padding.top + layout.padding.bottom;
    [
        rect.x + node.scroll_offset().x,
        rect.y + node.scroll_offset().y,
        rect.width,
        rect.height,
        f64::from(client_width),
        f64::from(client_height),
        f64::from(layout.scroll_width() + client_width),
        f64::from(layout.scroll_height() + client_height),
        node.scroll_offset().y,
        node.scroll_offset().x,
    ]
}

fn scroll_node_to(doc: &mut BaseDocument, node_id: NodeId, x: f64, y: f64) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    let Some(node) = doc
        .get_node(node_id)
        .filter(|node| node.element_data().is_some())
    else {
        return false;
    };
    let dx = node.scroll_offset().x - x;
    let dy = node.scroll_offset().y - y;
    if dx == 0.0 && dy == 0.0 {
        return false;
    }
    doc.scroll_node_by_has_changed(node_id, dx, dy)
}

#[derive(Debug, Clone)]
pub struct VirtualSourceFile {
    pub path: String,
    pub source: String,
}

#[derive(Debug, Clone)]
pub enum JsContextError {
    RuntimeInit(String),
    ContextInit(String),
    MountError(String),
}

impl fmt::Display for JsContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeInit(err) => write!(f, "failed to create JS runtime: {err}"),
            Self::ContextInit(err) => write!(f, "failed to create JS context: {err}"),
            Self::MountError(err) => write!(f, "failed to mount component: {err}"),
        }
    }
}

impl std::error::Error for JsContextError {}

// Resolve rquickjs-sys's host clock symbol at link time, so wasm-bindgen
// hosts don't need a separate "env" module.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
extern "C" fn __rquickjs_host_now_us() -> f64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as f64
}

fn new_runtime() -> Result<Runtime, JsContextError> {
    let runtime = Runtime::new().map_err(|err| JsContextError::RuntimeInit(err.to_string()))?;
    // QuickJS's default 1 MiB limit would wrap on the Wasm shadow stack.
    #[cfg(target_arch = "wasm32")]
    runtime.set_max_stack_size(256 * 1024);
    Ok(runtime)
}

fn configure_file_module_loader<R, L>(runtime: &Runtime, resolver: R, loader: L)
where
    R: rquickjs::loader::Resolver + 'static,
    L: Loader + 'static,
{
    runtime.set_loader(
        (
            BuiltinResolver::default()
                .with_module("solite-runtime")
                .with_module("solid-js"),
            resolver,
        ),
        (
            BuiltinLoader::default()
                .with_module("solite-runtime", SOLID_RUNTIME)
                .with_module("solid-js", SOLID_JS_RUNTIME),
            loader,
            CssLoader,
        ),
    );
}

fn configure_virtual_module_loader<R, L>(runtime: &Runtime, resolver: R, loader: L)
where
    R: rquickjs::loader::Resolver + 'static,
    L: Loader + 'static,
{
    runtime.set_loader(
        (
            BuiltinResolver::default()
                .with_module("solite-runtime")
                .with_module("solid-js"),
            resolver,
        ),
        (
            BuiltinLoader::default()
                .with_module("solite-runtime", SOLID_RUNTIME)
                .with_module("solid-js", SOLID_JS_RUNTIME),
            loader,
        ),
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn resolve_component_entrypoint(component_path: &Path) -> std::path::PathBuf {
    let component_path = component_path
        .canonicalize()
        .unwrap_or_else(|_| component_path.to_path_buf());

    if !component_path.is_dir() {
        return component_path;
    }

    for entrypoint in ENTRYPOINTS {
        let candidate = component_path.join(entrypoint);
        if candidate.is_file() {
            return candidate.canonicalize().unwrap_or(candidate);
        }
    }

    component_path
}

pub(crate) fn resolve_virtual_entrypoint(files: &[VirtualSourceFile]) -> String {
    let mut best: Option<(usize, usize, usize, String)> = None;

    for (index, file) in files.iter().enumerate() {
        let path = Path::new(&file.path);
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(entrypoint_index) = ENTRYPOINTS
            .iter()
            .position(|entrypoint| *entrypoint == file_name)
        else {
            continue;
        };

        let depth = path.components().count();
        let candidate = (entrypoint_index, depth, index, file.path.clone());
        match &best {
            Some(current) if *current <= candidate => {}
            _ => best = Some(candidate),
        }
    }

    best.map(|(_, _, _, path)| path).unwrap_or_else(|| {
        files
            .first()
            .map(|file| file.path.clone())
            .unwrap_or_default()
    })
}

fn compile_module_source_text(path: &Path, source: &str) -> rquickjs::Result<String> {
    #[cfg(feature = "jsx-compiler")]
    {
        if compiler::is_compilable_module(path) {
            compiler::compile_module_source(path, source)
                .map_err(|err| Error::new_loading_message(path.to_string_lossy(), err.to_string()))
        } else {
            Ok(source.to_string())
        }
    }

    #[cfg(not(feature = "jsx-compiler"))]
    {
        if is_jsx_or_ts_module(path) {
            Err(Error::new_loading_message(
                path.to_string_lossy(),
                "JSX/TSX/TS module loading requires the `jsx-compiler` feature",
            ))
        } else {
            Ok(source.to_string())
        }
    }
}

/// Returned by [`JsContext::tick`] and [`JsContext::dispatch_event`] so the
/// host knows whether to call `render()` and whether to tick again soon.
#[derive(Debug, Clone, Copy, Default)]
pub struct TickResult {
    pub needs_paint: bool,
    pub jobs_pending: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PointerResponse {
    pub result: TickResult,
    pub consumed: bool,
    pub default_prevented: bool,
    pub capture: Option<Option<NodeId>>,
}

pub(crate) struct JsContext {
    // Field order matters for drop order (first declared ⟹ first dropped).
    // Persistent<Function> values must be freed while the Runtime is alive.
    // Clearing handlers inside context.with() ensures the GC is valid.
    runtime: Runtime,
    context: Context,
    doc: Rc<RefCell<BaseDocument>>,
    /// Persistent handler functions keyed by (node_id, event_name).
    pub(crate) handlers: Rc<RefCell<HandlerMap>>,
    /// Native-input state. Cloned into the bridge so attribute writes
    /// (`value`, `placeholder`, `type`, `readonly`) can update the input,
    /// and accessed by the [`Instance`] when dispatching key events.
    pub(crate) inputs: crate::input::InputRegistry,
    /// Native-select state. Cloned into the bridge so attribute writes
    /// and option mutations can update the select, and accessed by the
    /// [`Instance`] when dispatching key events.
    pub(crate) selects: crate::select::SelectRegistry,
    /// `<img>` lifecycle tracker. Shared with the bridge so attribute
    /// writes can register fresh src URLs, and with the [`Instance`] so
    /// `tick()` can dispatch `load` / `error` to JS.
    pub(crate) img_watcher: crate::img::ImgWatcherHandle,
    /// Base URL for resolving relative `<img src>` / CSS `url(...)` paths.
    /// Mutated by [`Instance::set_base_url`].
    pub(crate) base_url: Rc<RefCell<Url>>,
    /// Imported CSS modules keyed by resolved module path.
    pub(crate) imported_stylesheets: Rc<RefCell<HashMap<String, UserAgentStylesheet>>>,
    /// Most recent boundary error from host-facing JS bridges.
    pub(crate) last_send_event_error: Arc<Mutex<Option<String>>>,
    node_generations: Rc<RefCell<HashMap<NodeId, u64>>>,
    pub(crate) focus_request: Rc<std::cell::Cell<Option<(NodeId, bool)>>>,
}

impl Drop for JsContext {
    fn drop(&mut self) {
        // Free all Persistent<Function> values while the JS context and runtime
        // are still alive, avoiding the QuickJS "gc_obj_list not empty" abort.
        self.context.with(|_ctx| {
            self.handlers.borrow_mut().clear();
        });
    }
}

impl JsContext {
    pub(crate) fn node_generation(&self, id: NodeId) -> u64 {
        *self.node_generations.borrow().get(&id).unwrap_or(&0)
    }

    pub(crate) fn dispatch_pointer_event(
        &self,
        target: NodeId,
        name: &str,
        event: PointerEvent,
        captured: Option<NodeId>,
    ) -> PointerResponse {
        let capture_name = format!("{name}:capture");
        // Snapshot the route and callbacks. A handler can synchronously detach
        // its own subtree or register new callbacks without borrowing conflicts.
        let calls = {
            let doc = self.doc.borrow();
            let handlers = self.handlers.borrow();
            let mut path = Vec::new();
            let mut current = Some(target);
            while let Some(id) = current {
                path.push(id);
                current = doc.get_node(id).and_then(|n| n.parent);
            }
            let bubbles = !matches!(name, "pointerenter" | "pointerleave");
            let mut calls = Vec::new();
            for (&id, key) in path
                .iter()
                .rev()
                .map(|id| (id, capture_name.as_str()))
                .chain(
                    path.iter()
                        .take(if bubbles { path.len() } else { 1 })
                        .map(|id| (id, name)),
                )
            {
                if let Some(handler) = handlers.get(&(id, key.to_owned())) {
                    let phase = if id == target {
                        2
                    } else if key == name {
                        3
                    } else {
                        1
                    };
                    calls.push((id, phase, handler.clone()));
                }
            }
            calls
        };
        let mut response = PointerResponse {
            consumed: captured.is_some(),
            ..Default::default()
        };
        if calls.is_empty() {
            return response;
        }
        response.result.needs_paint = true;
        self.context.with(|ctx| {
            let dispatch = || -> rquickjs::Result<(bool, bool, Option<Option<NodeId>>)> {
                let ev = make_mouse_event(&ctx, name, event.x, event.y, target, target, None)?;
                enrich_with_input(&ev, &self.inputs, target)?;
                ev.set("clientX", event.x)?;
                ev.set("clientY", event.y)?;
                ev.set(
                    "pointerId",
                    if event.id == PointerEvent::MOUSE_ID {
                        -1.
                    } else {
                        event.id as f64
                    },
                )?;
                ev.set(
                    "pointerType",
                    match event.kind {
                        PointerKind::Mouse => "mouse",
                        PointerKind::Pen => "pen",
                        PointerKind::Touch => "touch",
                    },
                )?;
                ev.set(
                    "phase",
                    match event.phase {
                        PointerPhase::Down => "down",
                        PointerPhase::Move => "move",
                        PointerPhase::Up => "up",
                        PointerPhase::Cancel => "cancel",
                    },
                )?;
                ev.set("buttons", event.buttons.0)?;
                ev.set(
                    "button",
                    match event.button {
                        Some(crate::MouseButton::Left) => 0,
                        Some(crate::MouseButton::Middle) => 1,
                        Some(crate::MouseButton::Right) => 2,
                        None => -1,
                    },
                )?;
                ev.set("pressure", event.pressure.unwrap_or(0.0))?;
                ev.set("isCaptured", captured.is_some())?;
                let make_target: Function = ctx.globals().get("__sol_pointerEvent")?;
                let set_target: Function = make_target.call((ev.clone(),))?;
                for (id, phase, handler) in calls {
                    ev.set("eventPhase", phase)?;
                    let (x, y, w, h) = {
                        let doc = self.doc.borrow();
                        let scroll = doc.viewport_scroll();
                        let Some(node) = doc.get_node(id) else {
                            continue;
                        };
                        let pos = node.absolute_position(
                            node.scroll_offset().x as f32,
                            node.scroll_offset().y as f32,
                        );
                        let size = node.final_layout().size;
                        (
                            pos.x - scroll.x as f32,
                            pos.y - scroll.y as f32,
                            size.width,
                            size.height,
                        )
                    };
                    set_target.call::<_, ()>((JsNodeId(id), x, y, w, h))?;
                    let func = handler.restore(&ctx)?;
                    if let Err(err) = func.call::<_, ()>((ev.clone(),)) {
                        if err.is_exception() {
                            let caught = ctx.catch();
                            eprintln!("Solite {name} handler failed: {caught:?}");
                        } else {
                            eprintln!("Solite {name} handler failed: {err}");
                        }
                    }
                    if ev.get::<_, bool>("__stopped")? {
                        break;
                    }
                }
                let capture = if ev.contains_key("__capture")? {
                    Some(ev.get::<_, Option<JsNodeId>>("__capture")?.map(|id| id.0))
                } else {
                    None
                };
                Ok((ev.get("__consumed")?, ev.get("defaultPrevented")?, capture))
            };
            match dispatch() {
                Ok((consumed, prevented, capture)) => {
                    response.consumed |= consumed;
                    response.default_prevented = prevented;
                    response.capture = capture;
                }
                Err(err) => {
                    if err.is_exception() {
                        ctx.catch();
                    }
                    eprintln!("Solite could not dispatch {name}: {err}");
                }
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
            }
        });
        response.result.jobs_pending = self.runtime.is_job_pending();
        response
    }

    pub fn new(
        doc: Rc<RefCell<BaseDocument>>,
        base_url: Rc<RefCell<Url>>,
    ) -> Result<Self, JsContextError> {
        Self::new_with_module_base(doc, None, base_url)
    }

    pub fn new_with_module_base(
        doc: Rc<RefCell<BaseDocument>>,
        module_base: Option<&Path>,
        base_url: Rc<RefCell<Url>>,
    ) -> Result<Self, JsContextError> {
        let runtime = new_runtime()?;
        let mut file_resolver = FileResolver::default();
        for pattern in MODULE_PATTERNS {
            file_resolver = file_resolver.with_pattern(pattern);
        }
        if let Some(module_base) = module_base.and_then(|path| path.parent()) {
            file_resolver = file_resolver.with_path(module_base.to_string_lossy().as_ref());
        }

        configure_file_module_loader(&runtime, file_resolver, SoliteModuleLoader);
        let context =
            Context::full(&runtime).map_err(|err| JsContextError::ContextInit(err.to_string()))?;
        let handlers = Rc::new(RefCell::new(HandlerMap::new()));
        let inputs = crate::input::new_registry();
        let selects = crate::select::new_registry();
        let img_watcher = crate::img::new_handle();
        let imported_stylesheets = Rc::new(RefCell::new(HashMap::new()));
        let last_send_event_error = Arc::new(Mutex::new(None));
        Ok(Self {
            runtime,
            context,
            doc,
            handlers,
            inputs,
            selects,
            img_watcher,
            base_url,
            imported_stylesheets,
            last_send_event_error,
            node_generations: Rc::new(RefCell::new(HashMap::new())),
            focus_request: Default::default(),
        })
    }

    pub(crate) fn new_with_virtual_files(
        doc: Rc<RefCell<BaseDocument>>,
        files: Vec<VirtualSourceFile>,
        base_url: Rc<RefCell<Url>>,
    ) -> Result<Self, JsContextError> {
        let runtime = new_runtime()?;
        let modules = Rc::new(VirtualModules::new(files));
        configure_virtual_module_loader(
            &runtime,
            VirtualModuleResolver::new(Rc::clone(&modules)),
            VirtualModuleLoader::new(modules),
        );
        let context =
            Context::full(&runtime).map_err(|err| JsContextError::ContextInit(err.to_string()))?;
        let handlers = Rc::new(RefCell::new(HandlerMap::new()));
        let inputs = crate::input::new_registry();
        let selects = crate::select::new_registry();
        let img_watcher = crate::img::new_handle();
        let imported_stylesheets = Rc::new(RefCell::new(HashMap::new()));
        let last_send_event_error = Arc::new(Mutex::new(None));
        Ok(Self {
            runtime,
            context,
            doc,
            handlers,
            inputs,
            selects,
            img_watcher,
            base_url,
            imported_stylesheets,
            last_send_event_error,
            node_generations: Rc::new(RefCell::new(HashMap::new())),
            focus_request: Default::default(),
        })
    }

    pub(crate) fn reload_imported_stylesheet(&self, path: &Path) -> io::Result<bool> {
        let css = std::fs::read_to_string(path)?;
        let canonical = path.canonicalize().ok();
        let direct = path.to_string_lossy().to_string();

        let key = {
            let imported = self.imported_stylesheets.borrow();
            if imported.contains_key(&direct) {
                Some(direct.clone())
            } else {
                imported.keys().find_map(|key| {
                    let key_path = Path::new(key);
                    (key_path == path
                        || canonical
                            .as_ref()
                            .and_then(|canonical| {
                                key_path.canonicalize().ok().map(|k| k == *canonical)
                            })
                            .unwrap_or(false))
                    .then(|| key.clone())
                })
            }
        };

        let Some(key) = key else {
            return Ok(false);
        };

        let mut imported = self.imported_stylesheets.borrow_mut();
        let css = UserAgentStylesheet::parse(&css);
        let Some(old) = imported.insert(key, css.clone()) else {
            return Ok(false);
        };
        let mut doc = self.doc.borrow_mut();
        doc.remove_user_agent_stylesheet(&old);
        doc.add_user_agent_stylesheet(css);
        Ok(true)
    }

    pub fn mount(
        &self,
        component_source: &str,
        container_id: NodeId,
        state: &StateHandle,
        initial_state: Option<serde_json::Value>,
        event_tx: UnboundedSender<Event>,
    ) -> Result<(), JsContextError> {
        self.mount_with_module_path(
            "app",
            component_source,
            container_id,
            state,
            initial_state,
            event_tx,
        )
    }

    pub(crate) fn mount_with_module_path(
        &self,
        module_path: &str,
        component_source: &str,
        container_id: NodeId,
        state: &StateHandle,
        initial_state: Option<serde_json::Value>,
        event_tx: UnboundedSender<Event>,
    ) -> Result<(), JsContextError> {
        let bridge = DomBridge::new(
            Rc::clone(&self.doc),
            Rc::clone(&self.handlers),
            Rc::clone(&self.inputs),
            Rc::clone(&self.selects),
            Rc::clone(&self.img_watcher),
            Rc::clone(&self.base_url),
            Rc::clone(&self.imported_stylesheets),
            Rc::clone(&self.node_generations),
        );

        self.context.with(|ctx| {
            bridge
                .install(ctx.clone())
                .map_err(|err| JsContextError::MountError(err.to_string()))?;

            install_layout_bridges(ctx.clone(), Rc::clone(&self.doc))
                .map_err(|err| JsContextError::MountError(err.to_string()))?;

            let focus_request = Rc::clone(&self.focus_request);
            ctx.globals().set("__sol_requestFocus", rquickjs::function::Func::from(move |JsNodeId(id): JsNodeId, focused: bool| {
                focus_request.set(Some((id, focused)));
            })).map_err(|err| JsContextError::MountError(err.to_string()))?;
            state::install(ctx.clone(), state)
                .map_err(|err| JsContextError::MountError(err.to_string()))?;

            console::install(ctx.clone())
                .map_err(|err| JsContextError::MountError(err.to_string()))?;

            outbox::install(
                ctx.clone(),
                event_tx,
                Arc::clone(&self.last_send_event_error),
            )
            .map_err(|err| JsContextError::MountError(err.to_string()))?;

            if let Some(initial_state) = initial_state {
                let seed = serde_json::to_string(&initial_state)
                    .map_err(|err| JsContextError::MountError(format!("failed to serialize initial state: {err}")))?;
                let seed_code = format!(
                    r#"globalThis.__SOL_INITIAL_STATE = {seed};"#,
                );
                let _: rquickjs::Value = ctx
                    .eval(seed_code)
                    .unwrap_or(rquickjs::Value::new_null(ctx.clone()));
            }

            ctx.globals()
                .set("__SOL_ROOT__", JsNodeId(container_id))
                .map_err(|err| JsContextError::MountError(err.to_string()))?;

            let bytes = format!("import \"solite-runtime\";\n{component_source}").into_bytes();
            let module = Module::declare(ctx.clone(), module_path, bytes)
                .map_err(|err| {
                    let caught = ctx.catch();
                    let detail = caught
                        .as_exception()
                        .and_then(|e| e.message())
                        .unwrap_or_else(|| format!("{:?}", caught));
                    JsContextError::MountError(format!(
                        "failed to declare module '{module_path}': {err} [caught: {detail}]",
                    ))
                })?;

            let (module, _promise) = module.eval().map_err(|err| {
                JsContextError::MountError(format!(
                    "failed to evaluate module '{module_path}': {err}",
                ))
            })?;

            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
            }

            let component: Function = module.get("default").map_err(|err| {
                JsContextError::MountError(format!(
                    "entry module '{module_path}' must default export a component function: {err}",
                ))
            })?;
            let mount: Function = ctx
                .globals()
                .get("__sol_mount_default")
                .map_err(|err| JsContextError::MountError(err.to_string()))?;
            mount
                .call::<_, ()>((component, JsNodeId(container_id)))
                .map_err(|err| {
                    let caught = ctx.catch();
                    let detail = caught
                        .as_exception()
                        .and_then(|exception| exception.message())
                        .unwrap_or_else(|| format!("{caught:?}"));
                    JsContextError::MountError(format!(
                        "failed to mount default export from '{module_path}': {err} [caught: {detail}]",
                    ))
                })?;

            let init_state =
                serde_json::to_string(&state.snapshot()).unwrap_or_else(|_| "{}".into());
            let init_code = format!(
                r#"
                if (typeof __sol_state !== 'undefined' && typeof __sol_state.__init === 'function') {{
                    __sol_state.__init({init_state});
                }}
                "#,
            );
            ctx.eval::<rquickjs::Value, _>(init_code)
                .map_err(|err| JsContextError::MountError(format!("failed to initialize state: {err}")))?;
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
            }
            Ok(())
        })
    }

    /// Pump the JS job queue, applying pending state patches first.
    pub fn tick(&self, state: &StateHandle, budget: u32) -> TickResult {
        let _span = crate::profile::span("javascript");
        let patches = state.drain_patches();
        let has_patches = !patches.is_empty();
        if has_patches {
            self.context.with(|ctx| {
                let Ok(apply) = ctx.globals().get::<_, Function>("__sol_apply_state_patch") else {
                    return;
                };
                for (path, value) in &patches {
                    if let Ok(value) = state::js_value(&ctx, value) {
                        let _ = apply.call::<_, ()>((path.as_str(), value));
                    }
                }
            });
        }

        let mut jobs_ran = 0u32;
        self.context.with(|ctx| {
            for _ in 0..budget {
                if !ctx.execute_pending_job() {
                    break;
                }
                jobs_ran += 1;
            }
        });

        TickResult {
            needs_paint: has_patches || jobs_ran > 0,
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    /// Refresh only live JavaScript layout subscriptions after the host has
    /// resolved layout. Returns true when a subscriber observed changed
    /// geometry or scroll offsets and may have dirtied UI state.
    pub(crate) fn notify_layout(&self) -> bool {
        self.context.with(|ctx| {
            let Ok(function) = ctx.globals().get::<_, Function>("__sol_notify_layout") else {
                return false;
            };
            function.call::<(), bool>(()).unwrap_or(false)
        })
    }

    #[cfg(test)]
    pub(crate) fn heap_bytes(&self) -> i64 {
        self.runtime.run_gc();
        self.runtime.memory_usage().memory_used_size as i64
    }

    /// Replace the node IDs that currently own focus or pointer capture.
    /// `NodeHandle.hasInteraction()` checks these IDs through its subtree.
    pub(crate) fn set_interaction_nodes(&self, node_ids: &[NodeId]) {
        self.context.with(|ctx| {
            if let Ok(function) = ctx
                .globals()
                .get::<_, Function>("__sol_set_interaction_nodes")
            {
                let _ = function.call::<_, ()>((node_ids
                    .iter()
                    .copied()
                    .map(JsNodeId)
                    .collect::<Vec<_>>(),));
            }
        });
    }

    /// Bubble a navigation action from the focused node to registered
    /// `onNavigate` handlers. Returns the handler work result and whether a
    /// handler consumed the action.
    pub(crate) fn dispatch_navigation_event(
        &self,
        target_node_id: NodeId,
        action: &str,
    ) -> (TickResult, bool) {
        let route: Vec<(NodeId, Persistent<Function<'static>>)> = {
            let doc = self.doc.borrow();
            let handlers = self.handlers.borrow();
            let mut ids = Vec::new();
            let mut current = Some(target_node_id);
            while let Some(id) = current {
                if handlers.contains_key(&(id, "navigate".to_owned())) {
                    ids.push(id);
                }
                current = doc.get_node(id).and_then(|node| node.parent);
            }
            ids.into_iter()
                .filter_map(|id| {
                    handlers
                        .get(&(id, "navigate".to_owned()))
                        .cloned()
                        .map(|handler| (id, handler))
                })
                .collect()
        };
        if route.is_empty() {
            return (TickResult::default(), false);
        }

        let consumed = Rc::new(std::cell::Cell::new(false));
        self.context.with(|ctx| {
            for (node_id, persistent) in route {
                if let Ok(handler) = persistent.restore(&ctx) {
                    if let Ok(event) = Object::new(ctx.clone()) {
                        let _ = event.set("type", "navigate");
                        let _ = event.set("action", action);
                        let _ = event.set("target", JsNodeId(target_node_id));
                        let consumed_by_handler = Rc::clone(&consumed);
                        if let Ok(consume) = Function::new(ctx.clone(), move || {
                            consumed_by_handler.set(true);
                        }) {
                            let _ = event.set("consume", consume);
                        }
                        if let Err(error) = handler.call::<(Value,), ()>((event.into_value(),)) {
                            if error.is_exception() {
                                ctx.catch();
                            }
                            eprintln!(
                                "Solite onNavigate handler on node {node_id} failed: {error}"
                            );
                        }
                    }
                }
                for _ in 0..DEFAULT_JOB_BUDGET {
                    if !ctx.execute_pending_job() {
                        break;
                    }
                }
                if consumed.get() {
                    break;
                }
            }
        });
        (
            TickResult {
                needs_paint: true,
                jobs_pending: self.runtime.is_job_pending(),
            },
            consumed.get(),
        )
    }

    pub(crate) fn publish_keyboard_frame(&self, frame: crate::KeyboardFrame) {
        self.context.with(|ctx| {
            let Ok(publish) = ctx.globals().get::<_, Function>("__sol_publish_keyboard") else {
                return;
            };
            let bounds = frame
                .occlusion
                .map(|r| serde_json::json!({"x":r.x, "y":r.y, "width":r.width, "height":r.height}));
            let snapshot = serde_json::json!({"occlusion": bounds, "visible": frame.visible,
                "docked": frame.docked, "phase": frame.phase, "transition": frame.transition,
                "capabilities": frame.capabilities});
            if publish.call::<_, ()>((snapshot.to_string(),)).is_err() {
                ctx.catch();
            }
        });
    }

    pub(crate) fn publish_synced(
        &self,
        updates: &[crate::synced::SyncUpdate],
        source: &str,
    ) -> bool {
        if updates.is_empty() {
            return false;
        }
        self.context.with(|ctx| {
            let result = ctx
                .globals()
                .get::<_, rquickjs::Function>("__sol_publish_synced")
                .and_then(|publish| {
                    publish.call::<_, ()>((serde_json::to_string(updates).unwrap(), source))
                });
            if let Err(error) = result {
                eprintln!("Could not publish synced values: {error}");
                if error.is_exception() {
                    ctx.catch();
                }
            }
        });
        true
    }

    pub(crate) fn take_synced_writes(&self) -> Vec<(String, serde_json::Value)> {
        self.context.with(|ctx| {
            let result = ctx
                .globals()
                .get::<_, rquickjs::Function>("__sol_take_synced_writes")
                .and_then(|take| take.call::<_, Option<String>>(()));
            match result {
                Ok(Some(json)) => serde_json::from_str(&json).unwrap_or_default(),
                Ok(None) => Vec::new(),
                Err(error) => {
                    eprintln!("Could not read synced writes: {error}");
                    if error.is_exception() {
                        ctx.catch();
                    }
                    Vec::new()
                }
            }
        })
    }

    pub(crate) fn synced_work_pending(&self) -> bool {
        self.runtime.is_job_pending()
            || self.context.with(|ctx| {
                ctx.globals()
                    .get::<_, rquickjs::Function>("__sol_has_synced_writes")
                    .and_then(|pending| pending.call::<_, bool>(()))
                    .unwrap_or(false)
            })
    }

    // ── Event dispatch ────────────────────────────────────────────────────────

    /// Dispatch a custom event from Rust into the JS runtime.
    ///
    /// Dispatch to the callbacks registered by the typed JS bridge.
    pub(crate) fn dispatch_runtime_event(
        &self,
        event_name: &str,
        payload: &serde_json::Value,
    ) -> TickResult {
        let mut listener_count = 0u32;
        let mut jobs_ran = 0u32;
        self.context.with(|ctx| {
            if let Ok(dispatch) = ctx
                .globals()
                .get::<_, Function>("__sol_dispatch_runtime_event")
                && let Ok(value) = state::js_value(&ctx, payload)
            {
                listener_count = dispatch.call::<_, u32>((event_name, value)).unwrap_or(0);
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
                jobs_ran += 1;
            }
        });

        TickResult {
            needs_paint: listener_count > 0 || jobs_ran > 0,
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    pub(crate) fn take_send_event_error(&self) -> Option<String> {
        self.last_send_event_error
            .lock()
            .ok()
            .and_then(|mut error| error.take())
    }

    /// Walk the ancestor chain of `start_id` looking for a registered handler
    /// for `event_name`. Returns the first matching node_id, or `None`.
    pub fn find_handler_up(
        &self,
        doc: &BaseDocument,
        start_id: NodeId,
        event_name: &str,
    ) -> Option<NodeId> {
        let handlers = self.handlers.borrow();
        let mut id = start_id;
        loop {
            if handlers.contains_key(&(id, event_name.to_string())) {
                return Some(id);
            }
            id = doc.get_node(id)?.parent?;
            if id == doc.root_node().id {
                break; // reached document root
            }
        }
        None
    }

    /// Call the stored handler for `(node_id, event_name)` (if any), then
    /// pump the job queue. Returns `TickResult` so the caller knows whether to
    /// repaint.
    pub fn dispatch_event(&self, node_id: NodeId, event_name: &str, x: f32, y: f32) -> TickResult {
        let Some(id) = self.find_handler_up(&self.doc.borrow(), node_id, event_name) else {
            return TickResult::default();
        };
        self.dispatch_event_at_with_target(id, event_name, x, y, node_id, None)
    }

    /// Call the stored keyboard handler for `(node_id, event_name)` (if any),
    /// then pump the job queue. Returns a [`TickResult`] so callers know whether
    /// to repaint.
    pub(crate) fn dispatch_key_event(
        &self,
        node_id: NodeId,
        event_name: &str,
        event: &KeyboardEvent,
    ) -> TickResult {
        let Some(id) = self.find_handler_up(&self.doc.borrow(), node_id, event_name) else {
            return TickResult::default();
        };
        self.dispatch_key_event_at_with_target(id, event_name, event, node_id, None)
    }

    /// Like [`dispatch_event`], but with an explicit related target payload.
    pub(crate) fn dispatch_event_with_related(
        &self,
        node_id: NodeId,
        event_name: &str,
        x: f32,
        y: f32,
        target_node_id: NodeId,
        related_node_id: Option<NodeId>,
    ) -> TickResult {
        let Some(id) = self.find_handler_up(&self.doc.borrow(), node_id, event_name) else {
            return TickResult::default();
        };
        self.dispatch_event_at_with_target(id, event_name, x, y, target_node_id, related_node_id)
    }

    /// Dispatch to a specific node without bubbling.
    pub(crate) fn dispatch_event_at(
        &self,
        node_id: NodeId,
        event_name: &str,
        x: f32,
        y: f32,
    ) -> TickResult {
        self.dispatch_event_at_with_target(node_id, event_name, x, y, node_id, None)
    }

    /// Dispatch keyboard event to a specific node without bubbling.
    pub(crate) fn dispatch_event_at_with_target(
        &self,
        node_id: NodeId,
        event_name: &str,
        x: f32,
        y: f32,
        target_node_id: NodeId,
        related_node_id: Option<NodeId>,
    ) -> TickResult {
        let persistent = self
            .handlers
            .borrow()
            .get(&(node_id, event_name.to_string()))
            .cloned();

        let Some(p) = persistent else {
            return TickResult::default();
        };

        let mut jobs_ran = 0u32;
        self.context.with(|ctx| {
            if let Ok(func) = p.restore(&ctx) {
                // Build a DOM-like event object: { type, x, y, target,
                // currentTarget, relatedTarget }
                if let Ok(ev) = make_mouse_event(
                    &ctx,
                    event_name,
                    x,
                    y,
                    target_node_id,
                    node_id,
                    related_node_id,
                ) {
                    let _ = enrich_with_input(&ev, &self.inputs, target_node_id);
                    let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                } else {
                    let _ = func.call::<(), ()>(());
                }
            }
            // Pump microtasks that the handler may have queued (state updates, etc.)
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
                jobs_ran += 1;
            }
        });

        TickResult {
            needs_paint: true, // handler ran → DOM likely mutated
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    pub(crate) fn dispatch_key_event_at_with_target(
        &self,
        node_id: NodeId,
        event_name: &str,
        event: &KeyboardEvent,
        target_node_id: NodeId,
        related_node_id: Option<NodeId>,
    ) -> TickResult {
        let persistent = self
            .handlers
            .borrow()
            .get(&(node_id, event_name.to_string()))
            .cloned();

        let Some(p) = persistent else {
            return TickResult::default();
        };

        let mut jobs_ran = 0u32;
        self.context.with(|ctx| {
            if let Ok(func) = p.restore(&ctx) {
                // Build a DOM-like keyboard event object.
                if let Ok(ev) = make_key_event(
                    &ctx,
                    event_name,
                    event,
                    target_node_id,
                    node_id,
                    related_node_id,
                ) {
                    let _ = enrich_with_input(&ev, &self.inputs, target_node_id);
                    let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                } else {
                    let _ = func.call::<(), ()>(());
                }
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
                jobs_ran += 1;
            }
        });

        TickResult {
            needs_paint: true, // handler ran → DOM likely mutated
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    /// Dispatch an `"input"` event to the registered handler on `node_id` (or
    /// an ancestor with one), carrying the current value of the input field.
    /// Called by [`Instance`] after every keystroke that mutated the field.
    pub(crate) fn dispatch_input_event(
        &self,
        node_id: NodeId,
        value: &str,
        checked: bool,
        selection_start: usize,
        selection_end: usize,
    ) -> TickResult {
        let Some(id) = self.find_handler_up(&self.doc.borrow(), node_id, "input") else {
            return TickResult::default();
        };
        let persistent = self
            .handlers
            .borrow()
            .get(&(id, "input".to_string()))
            .cloned();
        let Some(p) = persistent else {
            return TickResult::default();
        };
        self.context.with(|ctx| {
            if let Ok(func) = p.restore(&ctx) {
                if let Ok(ev) = make_input_event(
                    &ctx,
                    node_id,
                    id,
                    value,
                    checked,
                    selection_start,
                    selection_end,
                ) {
                    let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                }
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
            }
        });
        TickResult {
            needs_paint: true,
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    pub(crate) fn dispatch_select_change_event(
        &self,
        node_id: NodeId,
        value: &str,
        selected_index: Option<usize>,
    ) -> TickResult {
        let Some(id) = self.find_handler_up(&self.doc.borrow(), node_id, "change") else {
            return TickResult::default();
        };
        let persistent = self
            .handlers
            .borrow()
            .get(&(id, "change".to_string()))
            .cloned();
        let Some(p) = persistent else {
            return TickResult::default();
        };
        self.context.with(|ctx| {
            if let Ok(func) = p.restore(&ctx) {
                if let Ok(ev) = make_select_change_event(&ctx, node_id, id, value, selected_index) {
                    let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                }
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
            }
        });
        TickResult {
            needs_paint: true,
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    pub(crate) fn dispatch_wheel_event(
        &self,
        node_id: NodeId,
        event_name: &str,
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
        target_node_id: NodeId,
        related_node_id: Option<NodeId>,
        scroll_left: f64,
        scroll_top: f64,
    ) -> TickResult {
        let persistent = self
            .handlers
            .borrow()
            .get(&(node_id, event_name.to_string()))
            .cloned();

        let Some(p) = persistent else {
            return TickResult::default();
        };

        let mut jobs_ran = 0u32;
        self.context.with(|ctx| {
            if let Ok(func) = p.restore(&ctx) {
                if let Ok(ev) = make_wheel_event(
                    &ctx,
                    event_name,
                    x,
                    y,
                    delta_x,
                    delta_y,
                    target_node_id,
                    node_id,
                    related_node_id,
                    scroll_left,
                    scroll_top,
                ) {
                    let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                } else {
                    let _ = func.call::<(), ()>(());
                }
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
                jobs_ran += 1;
            }
        });

        TickResult {
            needs_paint: true,
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    /// Test-only escape hatch: evaluate arbitrary JS in the runtime. Used
    /// by integration tests that need to mutate component state from Rust
    /// without going through a real input event.
    #[cfg(test)]
    pub(crate) fn eval_test_code(&self, code: &str) {
        self.context.with(|ctx| {
            let _: rquickjs::Value = ctx
                .eval(code)
                .unwrap_or(rquickjs::Value::new_null(ctx.clone()));
        });
    }

    /// Test-only: run a closure with the live `Ctx<'_>`. Useful for tests
    /// that need to read or mutate JS state.
    #[cfg(test)]
    pub(crate) fn context_with<F: for<'js> FnOnce(rquickjs::Ctx<'js>)>(&self, f: F) {
        self.context.with(|ctx| f(ctx));
    }

    /// Dispatch a synthetic `load` or `error` event to a node. The event
    /// object mirrors the browser's `Event` shape: `{type, target,
    /// currentTarget}`. Bubbles up the tree like other events so a parent
    /// `onLoad={...}` on a wrapper component still fires.
    pub(crate) fn dispatch_image_event(&self, node_id: NodeId, event_name: &str) -> TickResult {
        let Some(id) = self.find_handler_up(&self.doc.borrow(), node_id, event_name) else {
            return TickResult::default();
        };
        let persistent = self
            .handlers
            .borrow()
            .get(&(id, event_name.to_string()))
            .cloned();
        let Some(p) = persistent else {
            return TickResult::default();
        };
        self.context.with(|ctx| {
            if let Ok(func) = p.restore(&ctx) {
                if let Ok(ev) = make_resource_event(&ctx, event_name, node_id, id) {
                    let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                } else {
                    let _ = func.call::<(), ()>(());
                }
            }
            for _ in 0..DEFAULT_JOB_BUDGET {
                if !ctx.execute_pending_job() {
                    break;
                }
            }
        });
        TickResult {
            needs_paint: true,
            jobs_pending: self.runtime.is_job_pending(),
        }
    }

    pub(crate) fn dispatch_scroll_event(
        &self,
        node_id: NodeId,
        x: f32,
        y: f32,
        scroll_left: f64,
        scroll_top: f64,
    ) -> TickResult {
        let mut result = TickResult::default();
        let node_id = if self
            .handlers
            .borrow()
            .contains_key(&(node_id, "scroll".to_string()))
        {
            node_id
        } else if let Some(scroll_ancestor) =
            self.find_handler_up(&self.doc.borrow(), node_id, "scroll")
        {
            // Target a bubbling ancestor with a registered listener.
            scroll_ancestor
        } else {
            return result;
        };

        if let Some(p) = self
            .handlers
            .borrow()
            .get(&(node_id, "scroll".to_string()))
            .cloned()
        {
            self.context.with(|ctx| {
                if let Ok(func) = p.restore(&ctx) {
                    if let Ok(ev) =
                        make_scroll_event(&ctx, x, y, node_id, node_id, scroll_left, scroll_top)
                    {
                        let _ = func.call::<(rquickjs::Value,), ()>((ev.into_value(),));
                    } else {
                        let _ = func.call::<(), ()>(());
                    }
                }
                for _ in 0..DEFAULT_JOB_BUDGET {
                    if !ctx.execute_pending_job() {
                        break;
                    }
                }
            });

            result.needs_paint = true;
            result.jobs_pending = self.runtime.is_job_pending();
        }

        result
    }
}

/// Build a DOM-like event object as a rquickjs `Object`:
/// `{ type, x, y, target, currentTarget, relatedTarget }`.
fn make_mouse_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    event_name: &str,
    x: f32,
    y: f32,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
    related_target_node_id: Option<NodeId>,
) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(ctx.clone())?;
    obj.set("type", event_name)?;
    obj.set("x", x)?;
    obj.set("y", y)?;
    obj.set("target", JsNodeId(target_node_id))?;
    obj.set("currentTarget", JsNodeId(current_target_node_id))?;
    match related_target_node_id {
        Some(id) => obj.set("relatedTarget", JsNodeId(id))?,
        None => obj.set("relatedTarget", Value::new_null(ctx.clone()))?,
    }
    Ok(obj)
}

/// Attach `value`, `selectionStart`, `selectionEnd` to the event object when
/// `target_node_id` refers to a registered `<input>`. Lets JS handlers read
/// `event.value` from any event on an input — mirroring the DOM where
/// `event.target.value` is always available on input events.
fn enrich_with_input<'js>(
    obj: &Object<'js>,
    inputs: &crate::input::InputRegistry,
    target_node_id: NodeId,
) -> rquickjs::Result<()> {
    let map = inputs.borrow();
    let Some(state) = map.get(&target_node_id) else {
        return Ok(());
    };
    obj.set("value", state.value())?;
    obj.set("checked", state.checked())?;
    obj.set("selectionStart", state.selection_start())?;
    obj.set("selectionEnd", state.selection_end())?;
    Ok(())
}

/// Build a DOM-like `InputEvent`:
/// `{ type: "input", target, currentTarget, value, selectionStart, selectionEnd }`.
fn make_input_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
    value: &str,
    checked: bool,
    selection_start: usize,
    selection_end: usize,
) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(ctx.clone())?;
    obj.set("type", "input")?;
    obj.set("target", JsNodeId(target_node_id))?;
    obj.set("currentTarget", JsNodeId(current_target_node_id))?;
    obj.set("relatedTarget", Value::new_null(ctx.clone()))?;
    obj.set("value", value)?;
    obj.set("checked", checked)?;
    obj.set("selectionStart", selection_start)?;
    obj.set("selectionEnd", selection_end)?;
    Ok(obj)
}

fn make_select_change_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
    value: &str,
    selected_index: Option<usize>,
) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(ctx.clone())?;
    obj.set("type", "change")?;
    obj.set("target", JsNodeId(target_node_id))?;
    obj.set("currentTarget", JsNodeId(current_target_node_id))?;
    obj.set("relatedTarget", Value::new_null(ctx.clone()))?;
    obj.set("value", value)?;
    obj.set("selectedIndex", selected_index.unwrap_or(0))?;
    Ok(obj)
}

fn make_wheel_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    event_name: &str,
    x: f32,
    y: f32,
    delta_x: f32,
    delta_y: f32,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
    related_target_node_id: Option<NodeId>,
    scroll_left: f64,
    scroll_top: f64,
) -> rquickjs::Result<Object<'js>> {
    let obj = make_mouse_event(
        ctx,
        event_name,
        x,
        y,
        target_node_id,
        current_target_node_id,
        related_target_node_id,
    )?;
    obj.set("deltaX", delta_x)?;
    obj.set("deltaY", delta_y)?;
    obj.set("scrollX", scroll_left)?;
    obj.set("scrollY", scroll_top)?;
    obj.set("scrollLeft", scroll_left)?;
    obj.set("scrollTop", scroll_top)?;
    Ok(obj)
}

fn make_scroll_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    x: f32,
    y: f32,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
    scroll_left: f64,
    scroll_top: f64,
) -> rquickjs::Result<Object<'js>> {
    let obj = make_mouse_event(
        ctx,
        "scroll",
        x,
        y,
        target_node_id,
        current_target_node_id,
        None,
    )?;
    obj.set("scrollX", scroll_left)?;
    obj.set("scrollY", scroll_top)?;
    obj.set("scrollLeft", scroll_left)?;
    obj.set("scrollTop", scroll_top)?;
    Ok(obj)
}

/// Build a minimal DOM-like event object for resource lifecycle events
/// (`load`, `error`): `{ type, target, currentTarget }`.
fn make_resource_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    event_name: &str,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(ctx.clone())?;
    obj.set("type", event_name)?;
    obj.set("target", JsNodeId(target_node_id))?;
    obj.set("currentTarget", JsNodeId(current_target_node_id))?;
    Ok(obj)
}

fn make_key_event<'js>(
    ctx: &rquickjs::Ctx<'js>,
    event_name: &str,
    event: &KeyboardEvent,
    target_node_id: NodeId,
    current_target_node_id: NodeId,
    related_target_node_id: Option<NodeId>,
) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(ctx.clone())?;
    obj.set("type", event_name)?;
    obj.set("key", event.key.clone())?;
    obj.set("code", event.code.clone())?;
    obj.set("keyCode", event.key_code)?;
    obj.set("repeat", event.repeat)?;
    obj.set("shiftKey", event.shift_key)?;
    obj.set("ctrlKey", event.ctrl_key)?;
    obj.set("altKey", event.alt_key)?;
    obj.set("metaKey", event.meta_key)?;
    obj.set("x", 0.0)?;
    obj.set("y", 0.0)?;
    obj.set("target", JsNodeId(target_node_id))?;
    obj.set("currentTarget", JsNodeId(current_target_node_id))?;
    match related_target_node_id {
        Some(id) => obj.set("relatedTarget", JsNodeId(id))?,
        None => obj.set("relatedTarget", Value::new_null(ctx.clone()))?,
    }
    Ok(obj)
}

#[derive(Debug)]
struct SoliteModuleLoader;

impl Loader for SoliteModuleLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        path: &str,
        _attributes: Option<rquickjs::loader::ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js>> {
        if path.ends_with(".css") {
            let css_text = std::fs::read_to_string(path)
                .map_err(|err| Error::new_loading_message(path, err.to_string()))?;
            return declare_css_module(ctx, path, &css_text);
        }

        let path_ref = Path::new(path);
        let source = std::fs::read_to_string(path_ref)
            .map_err(|err| Error::new_loading_message(path, err.to_string()))?;
        let output = compile_module_source_text(path_ref, &source)?;
        Module::declare(ctx.clone(), path, output.as_bytes())
    }
}

#[cfg(not(feature = "jsx-compiler"))]
fn is_jsx_or_ts_module(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "jsx" | "tsx" | "ts"))
}

#[derive(Debug)]
struct CssLoader;

impl Loader for CssLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        path: &str,
        _attributes: Option<rquickjs::loader::ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js>> {
        if !path.ends_with(".css") {
            return Err(Error::new_loading(path));
        }

        let css_text = std::fs::read_to_string(path)
            .map_err(|err| Error::new_loading_message(path, err.to_string()))?;
        declare_css_module(ctx, path, &css_text)
    }
}

fn declare_css_module<'js>(
    ctx: &Ctx<'js>,
    path: &str,
    css_text: &str,
) -> rquickjs::Result<Module<'js>> {
    let path_literal = serde_json::to_string(path).unwrap_or_else(|_| "\"\"".into());
    let literal = serde_json::to_string(css_text).unwrap_or_else(|_| "\"\"".into());
    // Side effect of import: auto-register with the document.
    let source = format!(
        "const __sol_css = {literal};\n\
         if (typeof __sol_register_stylesheet === 'function') {{\n\
             __sol_register_stylesheet({path_literal}, __sol_css);\n\
         }}\n\
         export {{}};\n"
    );
    Module::declare(ctx.clone(), path, source.as_bytes())
}

#[derive(Debug)]
struct VirtualModules {
    files: Rc<HashMap<RelativePathBuf, String>>,
}

impl VirtualModules {
    fn new(files: Vec<VirtualSourceFile>) -> Self {
        let mut map = HashMap::new();
        for file in files {
            map.insert(RelativePathBuf::from(file.path), file.source);
        }
        Self {
            files: Rc::new(map),
        }
    }
}

#[derive(Debug, Clone)]
struct VirtualModuleResolver {
    modules: Rc<VirtualModules>,
}

impl VirtualModuleResolver {
    fn new(modules: Rc<VirtualModules>) -> Self {
        Self { modules }
    }

    fn resolve_candidate(&self, path: &RelativePath) -> Option<RelativePathBuf> {
        if let Some(extension) = path.extension() {
            if self.modules.files.contains_key(path) {
                return Some(path.to_relative_path_buf());
            }
            if extension == "css" {
                return None;
            }
            return None;
        }

        let file_name = path.file_name()?;
        MODULE_PATTERNS.iter().find_map(|pattern| {
            let candidate = pattern.replace("{}", file_name);
            let candidate = path.with_file_name(candidate);
            self.modules
                .files
                .contains_key(candidate.as_relative_path())
                .then_some(candidate)
        })
    }
}

impl rquickjs::loader::Resolver for VirtualModuleResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<rquickjs::loader::ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        let resolved = if !name.starts_with('.') {
            None
        } else {
            let base = RelativePath::new(base);
            let candidate = if let Some(dir) = base.parent() {
                dir.join_normalized(name)
            } else {
                RelativePathBuf::from(name)
            };
            self.resolve_candidate(candidate.as_ref())
        };

        resolved
            .map(|path| path.to_string())
            .ok_or_else(|| Error::new_resolving(base, name))
    }
}

#[derive(Debug, Clone)]
struct VirtualModuleLoader {
    modules: Rc<VirtualModules>,
}

impl VirtualModuleLoader {
    fn new(modules: Rc<VirtualModules>) -> Self {
        Self { modules }
    }
}

impl Loader for VirtualModuleLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        path: &str,
        _attributes: Option<rquickjs::loader::ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js>> {
        let path_ref = RelativePath::new(path);
        let Some(source) = self.modules.files.get(path_ref) else {
            return Err(Error::new_loading(path));
        };

        if path.ends_with(".css") {
            return declare_css_module(ctx, path, source);
        }

        #[cfg(not(feature = "jsx-compiler"))]
        let output = if is_jsx_or_ts_module(Path::new(path)) {
            source.to_string()
        } else {
            compile_module_source_text(Path::new(path), source)?
        };
        #[cfg(feature = "jsx-compiler")]
        let output = compile_module_source_text(Path::new(path), source)?;
        Module::declare(ctx.clone(), path, output.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blitz_dom::{BaseDocument, DocumentConfig, LocalName, QualName, ns};
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::sync::mpsc;

    fn unique_tmp_dir(prefix: &str) -> std::path::PathBuf {
        // Write under `target/test-tmp/` so a test that panics before its
        // `remove_dir_all` cleanup doesn't leave an `solite-<prefix>-…`
        // directory in the project root. `target/` is gitignored, and
        // rquickjs's `FileResolver` resolves all paths relative to the
        // current working directory (see `is_file` in
        // rquickjs-core/src/loader/file_resolver.rs), so using
        // `std::env::temp_dir()` would yield absolute paths that the
        // resolver can't find. Stay under cwd.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let mut dir = std::path::PathBuf::from("target");
        dir.push("test-tmp");
        dir.push(format!("solite-{prefix}-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn module_resolver_prefers_js_over_tsx_for_extensionless_imports() {
        let root = unique_tmp_dir("resolver-js-over-tsx");
        let module_path = root.join("main.js");
        let js_child = root.join("child.js");
        let tsx_child = root.join("child.tsx");

        std::fs::write(
            &module_path,
            r#"
                        import { tag } from "./child";
            globalThis.__resolved_module = tag;
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode(globalThis.__resolved_module), null);
              return d;
            }
            export default App;
            "#,
        )
        .expect("write main");
        std::fs::write(&js_child, "export const tag = \"js\";").expect("write js child");
        std::fs::write(&tsx_child, "export const tag = \"tsx\";").expect("write tsx child");

        let doc = Rc::new(RefCell::new(BaseDocument::new(DocumentConfig::default())));
        let container_id = {
            let mut d = doc.borrow_mut();
            let cid = d.mutate().create_element(
                QualName::new(None, ns!(html), LocalName::from("div")),
                vec![],
            );
            let root = d.root_node().id;
            d.mutate().append_children(root, &[cid]);
            cid
        };
        let js = JsContext::new_with_module_base(
            Rc::clone(&doc),
            Some(std::path::Path::new(&module_path)),
            test_base_url(),
        )
        .expect("create JS context");
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();

        let module_source = std::fs::read_to_string(&module_path).expect("read main");
        let _ = js.mount_with_module_path(
            &module_path.to_string_lossy(),
            &module_source,
            container_id,
            &state,
            None,
            tx,
        );

        let resolved: String = js
            .context
            .with(|ctx| ctx.eval("__resolved_module"))
            .expect("resolved module");
        assert_eq!(resolved, "js");
    }

    #[cfg(feature = "jsx-compiler")]
    #[test]
    fn explicit_tsx_import_is_compiled_by_loader() {
        let root = unique_tmp_dir("resolver-tsx-compile");
        let module_path = root.join("main.js");
        let tsx_child = root.join("child.tsx");

        std::fs::write(
            &module_path,
            r#"
                        import { tag } from "./child.tsx";
            globalThis.__resolved_module = tag;
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode(globalThis.__resolved_module), null);
              return d;
            }
            export default App;
            "#,
        )
        .expect("write main");
        std::fs::write(&tsx_child, "export const tag: string = \"tsx\";").expect("write tsx child");

        let (doc, _, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();
        let source = std::fs::read_to_string(&module_path).expect("read main");
        let js =
            JsContext::new_with_module_base(Rc::clone(&doc), Some(&module_path), test_base_url())
                .expect("create JS context");
        let _ = js.mount_with_module_path(
            module_path.to_string_lossy().as_ref(),
            &source,
            container_id,
            &state,
            None,
            tx,
        );
        let d = doc.borrow();
        let container = d.get_node(container_id).expect("container");
        assert!(!container.children.is_empty(), "tsx import should mount");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn css_import_auto_registers_stylesheet() {
        let root = unique_tmp_dir("resolver-css-auto-register");
        let module_path = root.join("main.js");
        let css_path = root.join("styles.css");

        std::fs::write(&css_path, ".tagged { color: rgb(12, 34, 56); }").expect("write css");
        std::fs::write(
            &module_path,
            r#"
                        import "./styles.css";
            function App() {
              const d = __sol_createElement("div");
              __sol_setProperty(d, "class", "tagged");
              __sol_setProperty(d, "style", "display:block; width:40px; height:40px;");
              return d;
            }
            export default App;
            "#,
        )
        .expect("write main");

        let (doc, _, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();
        let source = std::fs::read_to_string(&module_path).expect("read main");
        let js =
            JsContext::new_with_module_base(Rc::clone(&doc), Some(&module_path), test_base_url())
                .expect("create JS context");
        let _ = js.mount_with_module_path(
            module_path.to_string_lossy().as_ref(),
            &source,
            container_id,
            &state,
            None,
            tx,
        );

        // Drive a style resolve so the imported stylesheet matches against the
        // mounted node and produces a computed color.
        doc.borrow_mut()
            .resolve_frame(blitz_traits::time::Timestamp::ZERO);

        let (r, g, b) = {
            let d = doc.borrow();
            let child_id = d
                .get_node(container_id)
                .and_then(|c| c.children.first().copied())
                .expect("child");
            let styles = d
                .get_node(child_id)
                .and_then(|n| n.primary_styles())
                .expect("styles");
            let srgb = styles
                .get_inherited_text()
                .color
                .to_color_space(::style::color::ColorSpace::Srgb);
            let c = srgb.components;
            let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            (to_u8(c.0), to_u8(c.1), to_u8(c.2))
        };
        assert_eq!((r, g, b), (12, 34, 56));
        drop(js);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn directory_entrypoint_prefers_index_over_app() {
        let root = unique_tmp_dir("resolver-entrypoint-dir");
        let index = root.join("index.tsx");
        let app = root.join("app.tsx");

        std::fs::write(&app, "export const tag = \"app\";").expect("write app");
        std::fs::write(&index, "export const tag = \"index\";").expect("write index");

        let resolved = resolve_component_entrypoint(&root);
        assert_eq!(resolved, index.canonicalize().expect("canonical index"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn virtual_modules_support_relative_imports_and_solid_js() {
        let doc = Rc::new(RefCell::new(BaseDocument::new(DocumentConfig::default())));
        let container_id = {
            let mut d = doc.borrow_mut();
            let cid = d.mutate().create_element(
                QualName::new(None, ns!(html), LocalName::from("div")),
                vec![],
            );
            let root = d.root_node().id;
            d.mutate().append_children(root, &[cid]);
            cid
        };

        let files = vec![
            VirtualSourceFile {
                path: "app.tsx".to_string(),
                source: r#"
                                import { createEffect, createSignal } from "solid-js";
                import { label } from "./child";

                globalThis.__label = label;
                globalThis.__count = -1;

                function App() {
                  const [count, setCount] = createSignal(1);
                  globalThis.__setCount = setCount;
                  createEffect(() => count(), (value) => {
                    globalThis.__count = value;
                  });
                  const d = __sol_createElement("div");
                  __sol_insertNode(d, __sol_createTextNode(label), null);
                  return d;
                }

                export default App;
                "#
                .to_string(),
            },
            VirtualSourceFile {
                path: "child.tsx".to_string(),
                source: "export const label = \"virtual-child\";".to_string(),
            },
        ];

        let js = JsContext::new_with_virtual_files(Rc::clone(&doc), files, test_base_url())
            .expect("create JS context");
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();

        let mount_result = js.mount_with_module_path(
            "app.tsx",
            r#"
                        import { createEffect, createSignal } from "solid-js";
            import { label } from "./child";

            globalThis.__label = label;
            globalThis.__count = -1;

            function App() {
              const [count, setCount] = createSignal(1);
              globalThis.__setCount = setCount;
              createEffect(() => count(), (value) => {
                globalThis.__count = value;
              });
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode(label), null);
              return d;
            }

            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );
        assert!(
            mount_result.is_ok(),
            "virtual Solid mount failed: {mount_result:?}"
        );

        let label: String = js.context.with(|ctx| ctx.eval("__label")).expect("label");
        let count: i32 = js.context.with(|ctx| ctx.eval("__count")).expect("count");
        assert_eq!(label, "virtual-child");
        assert_eq!(count, 1);

        js.context
            .with(|ctx| ctx.eval::<(), _>("__setCount(7)"))
            .expect("set count");
        let _ = js.tick(&state, 256);

        let next_count: i32 = js
            .context
            .with(|ctx| ctx.eval("__count"))
            .expect("next count");
        assert_eq!(next_count, 7);
    }

    #[test]
    fn extract_event_name_supports_key_aliases() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const d = __sol_createElement("div");
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let mapped_key_down: String = js
            .context
            .with(|ctx| ctx.eval("__sol_extractEventName('onKeyDown')"))
            .expect("extract onKeyDown");
        let mapped_key_up: String = js
            .context
            .with(|ctx| ctx.eval("__sol_extractEventName('onKeyUp')"))
            .expect("extract onKeyUp");
        assert_eq!(mapped_key_down, "keydown");
        assert_eq!(mapped_key_up, "keyup");
    }

    #[test]
    fn dispatch_key_event_payload_includes_keyboard_data() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const btn = __sol_createElement("button");
              __sol_setProperty(btn, "onKeyDown", (event) => {
                __sol_send_event("down", JSON.stringify(event));
              });
              return btn;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let btn_id = {
            let d = doc.borrow();
            d.get_node(container_id).unwrap().children[0]
        };

        let result = js.dispatch_key_event(
            btn_id,
            "keydown",
            &KeyboardEvent {
                key: "A".to_owned(),
                code: "KeyA".to_owned(),
                key_code: 65,
                repeat: true,
                shift_key: false,
                ctrl_key: false,
                alt_key: true,
                meta_key: false,
            },
        );
        assert!(result.needs_paint);

        let payload = rx
            .try_recv()
            .expect("keydown event should send payload")
            .payload;
        assert_eq!(payload["type"], json!("keydown"));
        assert_eq!(payload["target"], json!(btn_id.as_u64()));
        assert_eq!(payload["key"], json!("A"));
        assert_eq!(payload["code"], json!("KeyA"));
        assert_eq!(payload["keyCode"], json!(65));
        assert_eq!(payload["repeat"], json!(true));
        assert_eq!(payload["altKey"], json!(true));
    }

    #[test]
    fn dispatch_wheel_event_payload_includes_wheel_data() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const btn = __sol_createElement("button");
              __sol_setProperty(btn, "onWheel", (event) => {
                __sol_send_event("wheel", JSON.stringify(event));
              });
              return btn;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        // Resolve mounted button id from document container children.
        let btn_id = {
            let d = doc.borrow();
            d.get_node(container_id)
                .and_then(|node| node.children.first().copied())
                .expect("button should be mounted")
        };

        let result = js.dispatch_wheel_event(
            btn_id, "wheel", 12.0, 18.0, 2.5, -3.0, btn_id, None, 0.0, 10.0,
        );
        assert!(result.needs_paint);

        let payload = rx
            .try_recv()
            .expect("wheel event should send payload")
            .payload;
        assert_eq!(payload["type"], json!("wheel"));
        assert_eq!(payload["target"], json!(btn_id.as_u64()));
        assert_eq!(payload["deltaX"], json!(2.5));
        assert_eq!(payload["deltaX"].as_f64(), Some(2.5));
        assert_eq!(payload["deltaY"].as_f64(), Some(-3.0));
        assert_eq!(payload["scrollTop"].as_f64(), Some(10.0));
        assert_eq!(payload["scrollLeft"].as_f64(), Some(0.0));
    }

    #[test]
    fn dispatch_scroll_event_payload_and_bubbles_to_ancestor() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const parent = __sol_createElement("div");
              const child = __sol_createElement("div");
              __sol_setProperty(parent, "onScroll", (event) => {
                __sol_send_event("scroll", JSON.stringify(event));
                globalThis.state.hit = (globalThis.state.hit || 0) + 1;
              });
              __sol_insertNode(parent, child, null);
              return parent;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let parent_id = {
            let d = doc.borrow();
            d.get_node(container_id)
                .and_then(|node| node.children.first().copied())
                .expect("parent should be mounted")
        };
        let child_id = {
            let d = doc.borrow();
            d.get_node(parent_id)
                .and_then(|node| node.children.first().copied())
                .expect("child should be mounted")
        };

        let result = js.dispatch_scroll_event(child_id, 8.0, 6.0, 12.0, 34.0);
        assert!(result.needs_paint);

        assert_eq!(state.get("hit"), Some(json!(1)));
        let payload = rx
            .try_recv()
            .expect("scroll event should send payload")
            .payload;
        assert_eq!(payload["type"], json!("scroll"));
        assert_eq!(payload["target"], json!(parent_id.as_u64()));
        assert_eq!(payload["currentTarget"], json!(parent_id.as_u64()));
        assert_eq!(payload["scrollTop"].as_f64(), Some(34.0));
        assert_eq!(payload["scrollLeft"].as_f64(), Some(12.0));
    }

    // Diagnostic: show what the handler map contains after a full Solid mount.
    #[test]
    fn print_handler_map_after_solid_mount() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const btn = __sol_createElement("button");
              __sol_setProperty(btn, "onClick", () => {});
              return btn;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let keys: Vec<String> = js
            .handlers
            .borrow()
            .keys()
            .map(|(id, ev)| format!("{id}:{ev}"))
            .collect();
        let children: Vec<NodeId> = doc
            .borrow()
            .get_node(container_id)
            .map(|n| n.children.to_vec())
            .unwrap_or_default();
        // Print for diagnosis (will show in --nocapture output).
        println!("container_id={container_id}, children={children:?}, handler_keys={keys:?}");
        // The test just asserts they're non-empty to give us info.
        assert!(!children.is_empty(), "no children rendered");
    }

    // Diagnostic: trace node IDs during Solid render to find the ID mismatch.
    #[test]
    fn trace_node_ids_during_solid_render() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        // Component that records which node_id it gets for the button.
        let _ = js.mount(
            r#"
                        globalThis.__btn_id = null;
            function App() {
              const btn = __sol_createElement("button");
              globalThis.__btn_id = btn;
              __sol_setProperty(btn, "onClick", () => {});
              return btn;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        // Read back __btn_id from JS (may be either raw number or {__solId: number}).
        let btn_id_from_js: Option<u64> = js.context.with(|ctx| {
            if let Ok(id) = ctx.eval::<u64, _>("__btn_id.__solId") {
                return Some(id);
            }
            ctx.eval("__btn_id").ok()
        });
        let container_children = doc
            .borrow()
            .get_node(container_id)
            .unwrap()
            .children
            .clone();
        let handler_keys: Vec<String> = js
            .handlers
            .borrow()
            .keys()
            .map(|(id, ev)| format!("{id}:{ev}"))
            .collect();

        println!(
            "btn_id_from_js={btn_id_from_js:?}, container_children={container_children:?}, handler_keys={handler_keys:?}"
        );
        // Expect btn_id_from_js == container_children[0] and handler contains that id
        assert!(btn_id_from_js.is_some(), "btn_id was not set by App()");
        let expected_btn = NodeId::from_u64(btn_id_from_js.unwrap() as u64);
        assert_eq!(
            container_children,
            vec![expected_btn],
            "container has wrong node"
        );
        assert!(handler_keys.contains(&format!("{expected_btn}:click")));
    }

    // Diagnostic: directly exercise __sol_setProperty via Module eval (not Solid).
    #[test]
    fn set_property_via_module_eval_no_solid() {
        let doc = Rc::new(RefCell::new(BaseDocument::new(DocumentConfig::default())));
        let js = JsContext::new(Rc::clone(&doc), test_base_url()).expect("create JS context");
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        let root = doc.borrow().root_node().id;
        // Mount without a real component — just set up bridge globals.
        // We use a minimal component that exercises __sol_setProperty with a function.
        let _ = js.mount(
            r#"
            // No solid import — call bridge directly
            const btn = __sol_createElement("button");
            __sol_setProperty(btn, "onClick", function() { return 42; });
            __sol_insertNode(__SOL_ROOT__, btn, null);
            "#,
            root, // document root as container
            &state,
            None,
            tx,
        );

        let keys: Vec<String> = js
            .handlers
            .borrow()
            .keys()
            .map(|(id, ev)| format!("{id}:{ev}"))
            .collect();
        assert!(
            !keys.is_empty(),
            "handler map is empty after direct setProperty call; all keys: {keys:?}"
        );
        assert!(
            js.handlers.borrow().values().count() > 0,
            "should have at least one handler"
        );
    }

    fn make_setup() -> (Rc<RefCell<BaseDocument>>, JsContext, NodeId) {
        let doc = Rc::new(RefCell::new(BaseDocument::new(DocumentConfig::default())));
        let container_id = {
            let mut d = doc.borrow_mut();
            let cid = d.mutate().create_element(
                QualName::new(None, ns!(html), LocalName::from("div")),
                vec![],
            );
            let root = d.root_node().id;
            d.mutate().append_children(root, &[cid]);
            cid
        };
        let js = JsContext::new(Rc::clone(&doc), test_base_url()).expect("create JS context");
        (doc, js, container_id)
    }

    fn test_base_url() -> Rc<RefCell<Url>> {
        Rc::new(RefCell::new(Url::parse("file:///").expect("base url")))
    }

    #[test]
    fn mount_static_component() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();
        let _ = js.mount(
            r#"
                        function App() {
              const d = __sol_createElement("div");
              __sol_setProperty(d, "style", "color:white");
              const t = __sol_createTextNode("hello");
              __sol_insertNode(d, t, null);
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );
        let d = doc.borrow();
        let container = d.get_node(container_id).unwrap();
        assert!(
            !container.children.is_empty(),
            "container has no children after render"
        );
    }

    #[test]
    fn tick_is_noop_when_idle() {
        let (_doc, js, _cid) = make_setup();
        let state = StateHandle::new(json!({}));
        let res = js.tick(&state, 256);
        assert!(!res.jobs_pending);
    }

    #[test]
    fn rust_state_set_flows_to_js_state_proxy() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({"counter": 0}));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        globalThis.__read_counter = () => globalThis.state.counter;
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode("state bridge"), null);
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let before: Option<i32> = js.context.with(|ctx| ctx.eval("__read_counter()")).unwrap();
        assert_eq!(
            before,
            Some(0),
            "initial state should mirror Rust snapshot at mount"
        );

        state.set("counter", json!(17));
        let tick = js.tick(&state, 256);
        assert!(tick.needs_paint);
        let after: i32 = js.context.with(|ctx| ctx.eval("__read_counter()")).unwrap();
        assert_eq!(after, 17);
    }

    #[test]
    fn js_state_proxy_write_updates_rust_handle() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        globalThis.__write_state = () => {
              globalThis.state.counter = 42;
              globalThis.state.items = [];
              globalThis.state.items[0] = "first";
              globalThis.state.rows = [];
              globalThis.state.rows[2] = "leaf";
            };
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode("proxy"), null);
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        assert!(
            state.drain_patches().is_empty(),
            "state updates from JS must mirror only and not queue patches"
        );
        js.context
            .with(|ctx| ctx.eval::<(), _>("__write_state()"))
            .unwrap();

        assert_eq!(state.get("counter"), Some(json!(42)));
        assert_eq!(state.get("items.0"), Some(json!("first")));
        assert_eq!(state.get("rows.2"), Some(json!("leaf")));
        assert_eq!(
            state.drain_patches(),
            vec![],
            "JS writes should remain unqueued"
        );
        state.set("counter", json!(43));
        assert_eq!(state.drain_patches().len(), 1);
        assert_eq!(state.drain_patches(), vec![]);
    }

    #[test]
    #[ignore = "local release timing"]
    fn measure_state_bridge() {
        let (_doc, js, container) = make_setup();
        let state = StateHandle::new(json!({"idle":true}));
        let (tx, _rx) = mpsc::unbounded_channel();
        js.mount(
            r#"export default function App() { return __sol_createElement("div"); }"#,
            container,
            &state,
            None,
            tx,
        )
        .unwrap();
        for count in [1, 100, 1000] {
            let mut dispatch = Vec::new();
            let mut search = Vec::new();
            for run in 0..105 {
                for i in 0..count {
                    state.set("score", json!(run * count + i));
                }
                let start = web_time::Instant::now();
                state.set("idle", json!(true));
                let queued = start.elapsed();
                let start = web_time::Instant::now();
                js.tick(&state, 256);
                let elapsed = start.elapsed();
                if run >= 5 {
                    search.push(queued);
                    dispatch.push(elapsed);
                }
            }
            let value = js
                .context
                .with(|ctx| ctx.eval::<i32, _>("state.score"))
                .unwrap();
            assert_eq!(value, 105 * count - 1);
            for (name, mut samples) in [("dispatch", dispatch), ("duplicate search", search)] {
                samples.sort_unstable();
                eprintln!(
                    "{count} patches {name}: p50 {:?} p95 {:?} p99 {:?}",
                    samples[49], samples[94], samples[98]
                );
            }
        }
    }

    #[test]
    fn patches_preserve_json_types_and_unicode() {
        let (_doc, js, container) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();
        js.mount(
            r#"export default function App() { return __sol_createElement("div"); }"#,
            container,
            &state,
            None,
            tx,
        )
        .unwrap();
        // Inspect the real bridge argument before the store wraps collections
        // in path proxies (whose targets are always plain objects).
        js.context
            .with(|ctx| {
                ctx.eval::<(), _>(
                    r#"
            const apply = globalThis.__sol_apply_state_patch;
            globalThis.__sol_apply_state_patch = (path, value) => {
                globalThis.received = value;
                apply(path, value);
            };
        "#,
                )
            })
            .unwrap();
        for value in [
            json!("null"),
            json!("007"),
            json!("true"),
            json!("[1]"),
            json!("☀🌍"),
            json!(false),
            json!(42.5),
            json!({"kids":[true, "🐿"]}),
            json!([1, 2]),
            json!(null),
        ] {
            state.set("prop", value.clone());
            js.tick(&state, 256);
            if value.is_object() {
                assert!(
                    js.context
                        .with(|ctx| ctx.eval::<bool, _>("state.prop.kids[1] === '🐿'"))
                        .unwrap()
                );
            }
            let encoded = js
                .context
                .with(|ctx| ctx.eval::<String, _>("JSON.stringify(received)"))
                .unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&encoded).unwrap(),
                value
            );
        }
    }

    #[test]
    fn rust_state_set_apply_order_is_visible_to_js_apply_patch() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        const originalApply = globalThis.__sol_apply_state_patch;
            globalThis.__patchLog = [];
            if (typeof originalApply === "function") {
              globalThis.__sol_apply_state_patch = (path, value) => {
                globalThis.__patchLog.push([path, value]);
                return originalApply(path, value);
              };
            }
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode("patch-order"), null);
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        state.set("counter", json!(1));
        state.set("counter", json!(2));
        state.set("items.0", json!("first"));
        state.set("items.0", json!("latest"));
        state.set("list.2", json!(3));

        let tick = js.tick(&state, 256);
        assert!(tick.needs_paint);

        let log_json: String = js
            .context
            .with(|ctx| ctx.eval("JSON.stringify(globalThis.__patchLog)"))
            .unwrap();
        let log: Vec<(String, serde_json::Value)> =
            serde_json::from_str(&log_json).expect("patch log should be JSON pairs");

        assert_eq!(
            log.len(),
            5,
            "all queued patches should be applied in order"
        );
        assert_eq!(log[0].0, "counter");
        assert_eq!(log[1].0, "counter");
        assert_eq!(log[2].0, "items.0");
        assert_eq!(log[3].0, "items.0");
        assert_eq!(log[4].0, "list.2");
        assert_eq!(log[0].1, serde_json::json!(1));
        assert_eq!(log[1].1, serde_json::json!(2));
        assert_eq!(log[2].1, serde_json::json!("first"));
        assert_eq!(log[3].1, serde_json::json!("latest"));
        assert_eq!(log[4].1, serde_json::json!(3));
    }

    #[test]
    fn rust_runtime_event_reaches_js_listener() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
            import { createEventBridge } from "solite-runtime";
            const events = createEventBridge();
            events.on("host:ping", (payload) => {
              globalThis.state.lastMessage = payload.message;
              events.emit({ name: "seen", payload });
            });
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode("runtime events"), null);
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let result = js.dispatch_runtime_event("host:ping", &json!({ "message": "hello" }));

        assert!(result.needs_paint);
        assert_eq!(state.get("lastMessage"), Some(json!("hello")));
        let event = rx.try_recv().expect("JS listener should emit event");
        assert_eq!(event.name, "seen");
        assert_eq!(event.payload, json!({"message": "hello"}));
    }

    #[test]
    fn runtime_event_listener_can_be_removed() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
            import { createEventBridge } from "solite-runtime";
            const events = createEventBridge();
            globalThis.__runtimeEventCalls = 0;
            const listener = () => {
              globalThis.__runtimeEventCalls += 1;
            };
            const unsubscribe = events.on("host:remove", listener);
            unsubscribe();
            const keepListening = events.on("host:remove", listener);
            unsubscribe();
            function App() {
              const d = __sol_createElement("div");
              __sol_insertNode(d, __sol_createTextNode("runtime remove"), null);
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let result = js.dispatch_runtime_event("host:remove", &json!({ "ignored": true }));
        let calls: i32 = js
            .context
            .with(|ctx| ctx.eval("__runtimeEventCalls"))
            .unwrap();

        assert!(result.needs_paint);
        assert_eq!(calls, 1);
    }

    #[test]
    fn dispatch_event_on_click_updates_rust_state() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({ "count": 0 }));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const btn = __sol_createElement("button");
              __sol_setProperty(btn, "onClick", () => {
                globalThis.state.count = (globalThis.state.count || 0) + 1;
              });
              return btn;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let btn_id = {
            let d = doc.borrow();
            let container = d.get_node(container_id).unwrap();
            assert!(!container.children.is_empty(), "button was not rendered");
            container.children[0]
        };

        let result = js.dispatch_event(btn_id, "click", 4.0, 5.0);
        assert!(result.needs_paint);
        assert_eq!(state.get("count"), Some(json!(1)));

        let second = js.dispatch_event(btn_id, "click", 4.0, 5.0);
        assert!(second.needs_paint);
        assert_eq!(state.get("count"), Some(json!(2)));
    }

    #[test]
    fn extract_event_name_supports_hover_aliases() {
        let (_doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const d = __sol_createElement("div");
              return d;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let mapped_hover: String = js
            .context
            .with(|ctx| ctx.eval("__sol_extractEventName('onHover')"))
            .expect("extract onHover");
        let mapped_hover_enter: String = js
            .context
            .with(|ctx| ctx.eval("__sol_extractEventName('onHoverEnter')"))
            .expect("extract onHoverEnter");
        let mapped_hover_leave: String = js
            .context
            .with(|ctx| ctx.eval("__sol_extractEventName('onHoverLeave')"))
            .expect("extract onHoverLeave");

        assert_eq!(mapped_hover, "hover");
        assert_eq!(mapped_hover_enter, "hoverenter");
        assert_eq!(mapped_hover_leave, "hoverleave");
        assert_eq!(
            js.context
                .with(|ctx| ctx.eval::<String, _>("__sol_extractEventName('onMouseOver')"))
                .expect("extract onMouseOver"),
            "mouseover"
        );
    }

    #[test]
    fn dispatch_event_payload_includes_hover_related_targets() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const parent = __sol_createElement("div");
              const child = __sol_createElement("button");
              __sol_setProperty(parent, "onMouseOver", (event) => {
                __sol_send_event("over", JSON.stringify(event));
              });
              __sol_insertNode(parent, child, null);
              return parent;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let parent_id = {
            let d = doc.borrow();
            d.get_node(container_id).unwrap().children[0]
        };
        let child_id = {
            let d = doc.borrow();
            d.get_node(parent_id).unwrap().children[0]
        };

        let result = js.dispatch_event_with_related(
            child_id,
            "mouseover",
            1.0,
            2.0,
            child_id,
            Some(container_id),
        );
        assert!(result.needs_paint);

        let payload = rx
            .try_recv()
            .expect("mouseover event should send payload")
            .payload;

        assert_eq!(payload["type"], json!("mouseover"));
        assert_eq!(payload["target"], json!(child_id.as_u64()));
        assert_eq!(payload["currentTarget"], json!(parent_id.as_u64()));
        assert_eq!(payload["relatedTarget"], json!(container_id.as_u64()));
    }

    #[test]
    fn handler_stored_on_mount_and_callable() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const btn = __sol_createElement("button");
              __sol_setProperty(btn, "onClick", () => __sol_send_event("clicked", "{}"));
              return btn;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        // Button should be a child of the container.
        let btn_id = {
            let d = doc.borrow();
            let container = d.get_node(container_id).unwrap();
            assert!(!container.children.is_empty());
            container.children[0]
        };

        // Handler should be in the map.
        assert!(
            js.handlers
                .borrow()
                .contains_key(&(btn_id, "click".to_string())),
            "click handler not found for btn_id={btn_id}"
        );

        // Dispatch the event.
        let result = js.dispatch_event(btn_id, "click", 10.0, 20.0);
        assert!(result.needs_paint);

        // The handler should have sent an event.
        let ev = rx.try_recv().expect("event should have been sent");
        assert_eq!(ev.name, "clicked");
    }

    #[test]
    fn find_handler_up_walks_ancestors() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, _rx) = mpsc::unbounded_channel();

        // Build: container → parent_div → child_span (handler on parent_div)
        let _ = js.mount(
            r#"
                        function App() {
              const parent = __sol_createElement("div");
              __sol_setProperty(parent, "onClick", () => {});
              const child = __sol_createElement("span");
              __sol_insertNode(parent, child, null);
              return parent;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let (parent_id, child_id) = {
            let d = doc.borrow();
            let container = d.get_node(container_id).unwrap();
            let parent = container.children[0];
            let child = d.get_node(parent).unwrap().children[0];
            (parent, child)
        };

        let d = doc.borrow();
        // Clicking on child_id should bubble up to parent_id where the handler lives.
        let found = js.find_handler_up(&d, child_id, "click");
        assert_eq!(found, Some(parent_id), "should bubble up to parent");
    }

    #[test]
    fn dispatch_event_on_child_bubbles_to_parent_handler() {
        let (doc, js, container_id) = make_setup();
        let state = StateHandle::new(json!({}));
        let (tx, mut rx) = mpsc::unbounded_channel();

        let _ = js.mount(
            r#"
                        function App() {
              const parent = __sol_createElement("div");
              __sol_setProperty(parent, "onClick", () => __sol_send_event("parent_clicked", "{}"));
              const child = __sol_createElement("span");
              __sol_insertNode(parent, child, null);
              return parent;
            }
            export default App;
            "#,
            container_id,
            &state,
            None,
            tx,
        );

        let child_id = {
            let d = doc.borrow();
            let parent_id = d.get_node(container_id).unwrap().children[0];
            d.get_node(parent_id).unwrap().children[0]
        };

        // Find handler ancestor for the child.
        let handler_node = {
            let d = doc.borrow();
            js.find_handler_up(&d, child_id, "click")
        };
        assert!(handler_node.is_some(), "should find parent's handler");
        let result = js.dispatch_event(handler_node.unwrap(), "click", 5.0, 5.0);
        assert!(result.needs_paint);

        let ev = rx.try_recv().expect("parent handler should fire");
        assert_eq!(ev.name, "parent_clicked");
    }

    #[test]
    fn two_contexts_are_independent() {
        // Two JsContexts must not share handler maps or documents.
        let (doc1, js1, cid1) = make_setup();
        let (doc2, js2, cid2) = make_setup();
        let state = StateHandle::new(json!({}));

        let (tx1, _) = mpsc::unbounded_channel();
        let (tx2, _) = mpsc::unbounded_channel();

        let _ = js1.mount(
            r#"
                        function App() {
              const btn = __sol_createElement("button");
              __sol_setProperty(btn, "onClick", () => {});
              return btn;
            }
            export default App;
            "#,
            cid1,
            &state,
            None,
            tx1,
        );

        let _ = js2.mount(
            r#"
                        function App() {
              const t = __sol_createTextNode("other");
              return t;
            }
            export default App;
            "#,
            cid2,
            &state,
            None,
            tx2,
        );

        // js1 should have a click handler; js2 should not.
        let js1_has_click = js1.handlers.borrow().keys().any(|(_, e)| e == "click");
        let js2_has_click = js2.handlers.borrow().keys().any(|(_, e)| e == "click");
        assert!(js1_has_click, "js1 should have a click handler");
        assert!(!js2_has_click, "js2 should have no click handler");

        // Documents are separate.
        assert!(!Rc::ptr_eq(&doc1, &doc2));
    }
}
