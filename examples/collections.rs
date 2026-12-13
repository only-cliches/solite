//! Large data components demo: virtualized tree, inventory grid, leaderboard,
//! and a 100,000 row list.
//!
//! Run with `cargo run --example collections --features 'winit jsx-compiler'`.

use std::{path::Path, sync::Arc};

#[path = "common/gpu.rs"]
mod gpu;

use solite::{
    Instance, InstanceConfig,
    gpu::{BlitDraw, present_to_surface},
    winit::WinitBridge,
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

const SOURCE: &str = r#"
import { createSignal, DataGrid, Show, TreeView, VirtualList } from "solite-runtime";

const folders = Array.from({length: 40}, (_, project) => ({
  id: `project-${project}`, name: `Project ${String(project + 1).padStart(2, "0")}`,
  children: Array.from({length: 25}, (_, folder) => ({
    id: `project-${project}-folder-${folder}`, name: `Folder ${folder + 1}`,
    children: Array.from({length: 12}, (_, file) => ({
      id: `file-${project}-${folder}-${file}`,
      name: `asset_${String(file + 1).padStart(2, "0")}.${file % 3 === 0 ? "png" : "json"}`,
    })),
  })),
}));
const inventory = Array.from({length: 10000}, (_, i) => ({
  id: `item-${i}`, name: `Item ${String(i + 1).padStart(5, "0")}`,
  type: ["Weapon", "Armor", "Potion", "Material"][i % 4],
  level: (i * 17) % 100 + 1, quantity: (i * 13) % 99 + 1,
}));
const players = Array.from({length: 2500}, (_, i) => ({
  id: `player-${i}`, name: `Player${String(i + 1).padStart(4, "0")}`,
  score: (i * 7919) % 100000, wins: (i * 23) % 500, ping: 18 + ((i * 7) % 180),
}));
const longList = Array.from({length: 100000}, (_, i) => ({ id: i, label: `Record ${String(i + 1).padStart(6, "0")}` }));
const itemColumns = [
  {key:"name", title:"Item", width:180, sortable:true},
  {key:"type", title:"Type", width:110, sortable:true},
  {key:"level", title:"Level", width:80, sortable:true},
  {key:"quantity", title:"Qty", width:80, sortable:true},
];
const playerColumns = [
  {key:"name", title:"Player", width:190, sortable:true},
  {key:"score", title:"Score", width:110, sortable:true},
  {key:"wins", title:"Wins", width:90, sortable:true},
  {key:"ping", title:"Ping (ms)", width:100, sortable:true},
];

function App() {
  const [section, setSection] = createSignal("tree");
  const [filter, setFilter] = createSignal("");
  return <main class="app">
    <header><div><small>SOLITE / MILESTONE 5</small><h1>Collections at scale</h1></div>
      <nav>{[["tree","Files"],["inventory","Inventory"],["players","Leaderboard"],["records","100k list"]].map(([id,label]) =>
        <button class={() => section() === id ? "active" : ""} onClick={() => setSection(id)}>{label}</button>)}</nav>
    </header>
    <p class="intro">Virtualized collections keep mounted rows bounded while retaining keyboard focus, selection, and scroll position.</p>
    <Show when={section() === "tree"}>
      <section class="panel"><h2>Project files <small>12,000 nodes</small></h2>
        <TreeView items={folders} getKey={item => item.id} label={item => item.name}
          defaultExpandedKeys={["project-0", "project-0-folder-0"]} multiple
          aria-label="Project files" rowHeight={27} style={{height:"100%"}} />
      </section>
    </Show>
    <Show when={section() === "inventory"}>
      <section class="panel"><h2>Inventory <small>10,000 items</small></h2>
        <DataGrid rows={inventory} rowKey={item => item.id} columns={itemColumns} filterable
          defaultSort={{key:"level",direction:"desc"}} multiple aria-label="Inventory"
          style={{height:"100%"}} />
      </section>
    </Show>
    <Show when={section() === "players"}>
      <section class="panel"><h2>Multiplayer leaderboard <small>2,500 players · click a column to sort</small></h2>
        <DataGrid rows={players} rowKey={player => player.id} columns={playerColumns} filterable
          defaultSort={{key:"score",direction:"desc"}} multiple aria-label="Player leaderboard"
          style={{height:"100%"}} />
      </section>
    </Show>
    <Show when={section() === "records"}>
      <section class="panel"><h2>Large list <small>100,000 records</small></h2>
        <input class="filter" type="search" placeholder="Filter records…" value={filter()} onInput={event => setFilter(event.value)} />
        <VirtualList items={() => filter() ? longList.filter(item => item.label.toLowerCase().includes(filter().toLowerCase())) : longList}
          itemHeight={30} overscan={5} key={item => item.id} role="listbox" aria-label="One hundred thousand records"
          style={{height:"100%"}}>{(item, index) => <div class="record"><span>{item.label}</span><small>#{index + 1}</small></div>}</VirtualList>
      </section>
    </Show>
    <footer>Use arrow keys to move through rows. Sort, filter, resize columns, and expand folders.</footer>
  </main>;
}
export default App;
"#;

const CSS: &str = r#"
* { box-sizing: border-box; }
.app { width:100%; height:100%; padding:22px 28px; background:#10151e; color:#edf3ff; font:14px system-ui,sans-serif; display:flex; flex-direction:column; gap:12px; }
header { display:flex; justify-content:space-between; align-items:end; gap:20px; }
h1 { margin:3px 0 0; font-size:27px; } h2 { margin:0 0 10px; font-size:17px; }
small { color:#8da0bb; font-size:11px; } h2 small { margin-left:8px; font-weight:normal; }
header small { letter-spacing:2px; color:#70d7c3; }
nav { display:flex; gap:6px; flex-wrap:wrap; }
button { padding:8px 12px; color:#dce7f7; background:#202c3d; border:1px solid #3b4b62; border-radius:6px; }
button.active, button:hover { background:#24675f; border-color:#53b9a9; }
.intro, footer { margin:0; color:#a9b7ca; font-size:12px; }
.panel { flex:1 1 auto; min-height:0; display:flex; flex-direction:column; padding:14px; border:1px solid #334258; border-radius:9px; background:#171f2b; overflow:hidden; }
.filter { width:100%; margin-bottom:8px; padding:8px; color:#fff; background:#0f1722; border:1px solid #40516a; }
.record { display:flex; justify-content:space-between; padding:6px 9px; border-bottom:1px solid #283547; }
.record small { font-variant-numeric:tabular-nums; }
button:focus, input:focus, [tabindex]:focus { outline:2px solid #70d7c3; outline-offset:-2px; }
"#;

struct Gpu(gpu::Gpu);
struct App {
    proxy: winit::event_loop::EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    instance: Option<Instance>,
    gpu: Option<Gpu>,
    bridge: WinitBridge,
}

impl ApplicationHandler<()> for App {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, (): ()) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Solite virtualized data collections")
                        .with_inner_size(winit::dpi::LogicalSize::new(1180u32, 820u32)),
                )
                .expect("create window"),
        );
        let gpu = pollster::block_on(gpu::init_gpu(window.clone(), "solite-collections"));
        self.bridge.set_scale_factor(window.scale_factor());
        let (width, height) = self
            .bridge
            .to_logical_size(gpu.config.width, gpu.config.height);
        let source = solite::compile_component_source(Path::new("collections.tsx"), SOURCE)
            .expect("compile collections JSX");
        let (instance, _) = Instance::new(
            InstanceConfig {
                width,
                height,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stylesheets: vec![CSS.to_owned()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: window.scale_factor(),
            },
            &source,
        )
        .expect("mount collections demo");
        let proxy = self.proxy.clone();
        instance.set_redraw_callback(move || {
            let _ = proxy.send_event(());
        });
        self.window = Some(window);
        self.instance = Some(instance);
        self.gpu = Some(Gpu(gpu));
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let (Some(window), Some(instance), Some(gpu)) = (
            self.window.as_ref(),
            self.instance.as_mut(),
            self.gpu.as_mut(),
        ) else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested) {
            event_loop.exit();
            return;
        }
        let forwarded = self.bridge.handle(instance, &event);
        if forwarded.needs_redraw || forwarded.jobs_pending {
            window.request_redraw();
        }
        match event {
            WindowEvent::Resized(size) => {
                gpu.0.config.width = size.width.max(1);
                gpu.0.config.height = size.height.max(1);
                gpu.0.surface.configure(&gpu.0.device, &gpu.0.config);
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let tick = instance.tick();
                if tick.needs_paint {
                    let view = instance.render().clone();
                    let redraw = present_to_surface(
                        &gpu.0.device,
                        &gpu.0.queue,
                        &gpu.0.surface,
                        &gpu.0.config,
                        &gpu.0.blit,
                        &[BlitDraw {
                            view,
                            x: 0,
                            y: 0,
                            width: gpu.0.config.width,
                            height: gpu.0.config.height,
                        }],
                    );
                    if redraw {
                        window.request_redraw();
                    }
                }
                if tick.jobs_pending {
                    window.request_redraw();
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
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        proxy: event_loop.create_proxy(),
        window: None,
        instance: None,
        gpu: None,
        bridge: WinitBridge::new(),
    };
    event_loop.run_app(&mut app).expect("run collections demo");
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn headless_device() -> Option<(Arc<wgpu::Device>, Arc<wgpu::Queue>)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .ok()?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("solite-collections-test"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .ok()?;
        Some((Arc::new(device), Arc::new(queue)))
    }

    #[test]
    fn collections_compile_and_mount_large_datasets() {
        let compiled = solite::compile_component_source(Path::new("collections.tsx"), SOURCE)
            .expect("compile collections JSX");
        assert!(compiled.contains("DataGrid"));
        let Some((device, queue)) = pollster::block_on(headless_device()) else {
            eprintln!("skipping collections mount test: no headless wgpu adapter available");
            return;
        };
        let (mut app, _) = Instance::new(
            InstanceConfig {
                width: 1180,
                height: 820,
                device,
                queue,
                stylesheets: vec![CSS.to_owned()],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: 1.0,
            },
            &compiled,
        )
        .expect("mount collections demo");
        let _ = app.tick();
    }
}
