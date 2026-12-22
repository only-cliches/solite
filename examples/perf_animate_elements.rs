//! Performance benchmark: animate many elements from a single shared state
//! mutation in a tight loop.
//!
//! This drives `globalThis.state.phase` from Rust each frame and lets the
//! Solid component derive every child's position/color from that one value.
//! The worker may publish intermediate frames. Use SOLITE_WAIT_GPU=1 to
//! wait for device idle after each composite instead of pipelining frames.
//! SOLITE_WORKLOAD selects animate (default), text, forms, static or patches.
//! SOLITE_INSTANCES sets the number of independent panels. SOLITE_ACTIVE
//! limits how many update each frame while all panels are composited.
//!
//! Usage:
//! `cargo run --example perf_animate_elements --release --features jsx-compiler -- <elements> <frames> <width> <height> <warmup_frames>`
//! Defaults: `4000 600 1200 900 30`.

#[cfg(feature = "jsx-compiler")]
use std::path::Path;
use std::time::{Duration, Instant};

#[path = "common/headless.rs"]
mod headless;

use serde_json::json;
#[cfg(feature = "jsx-compiler")]
use solite::compile_component_source;
use solite::{Instance, InstanceConfig};
use wgpu;

fn parse_arg(index: usize, default: usize) -> usize {
    let mut args = std::env::args().skip(1);
    let value = args.nth(index).and_then(|s| s.parse::<usize>().ok());
    value.unwrap_or(default)
}

fn bench_stats(label: &str, samples: &[Duration], measured_ms: f64) -> String {
    if samples.is_empty() {
        return format!("{label}: no samples");
    }
    let mut samples_us = samples.iter().map(Duration::as_micros).collect::<Vec<_>>();
    samples_us.sort_unstable();
    let sum: f64 = samples_us.iter().map(|v| *v as f64).sum();
    let min = samples_us[0] as f64 / 1000.0;
    let max = samples_us[samples_us.len() - 1] as f64 / 1000.0;
    let mean = sum / samples_us.len() as f64 / 1000.0;
    let median = samples_us[samples_us.len() / 2] as f64 / 1000.0;
    let p95_idx = ((samples_us.len() as f64) * 0.95).floor() as usize;
    let p95_idx = p95_idx.min(samples_us.len() - 1);
    let p99_idx = ((samples_us.len() as f64) * 0.99).floor() as usize;
    let p99_idx = p99_idx.min(samples_us.len() - 1);
    let p95 = samples_us[p95_idx] as f64 / 1000.0;
    let p99 = samples_us[p99_idx] as f64 / 1000.0;
    let fps = if measured_ms > 0.0 {
        samples.len() as f64 / (measured_ms / 1000.0)
    } else {
        0.0
    };

    format!(
        "{label}: min={min:.3}ms p50={median:.3}ms p95={p95:.3}ms p99={p99:.3}ms max={max:.3}ms mean={mean:.3}ms ({fps:.1} fps)"
    )
}

fn build_component(item_count: usize, width: usize, height: usize) -> String {
    let x_limit = (width.saturating_sub(12)).max(1);
    let y_limit = (height.saturating_sub(12)).max(1);
    let component = r#"

import { createEffect } from "solite-runtime";
const ITEM_COUNT = __ITEM_COUNT__;
const ITEMS = Array.from({ length: ITEM_COUNT }, (_, i) => i);

function style(i) {
    const phase = Number(globalThis.state.phase || 0);
    const size = 6 + i % 8;
    return "position:absolute;left:" + ((i*19+phase*11)%__X_LIMIT__) +
        "px;top:" + ((i*31+phase*7)%__Y_LIMIT__) +
        "px;width:" + size + "px;height:" + size +
        "px;background:hsl(" + ((phase*3+i*17)%360) + ",85%,62%)";
}

function App() {
    createEffect(() => globalThis.state.phase, phase => {
        if (phase != null) __sol_state_set("applied", String(phase));
    });
    return <div style="position:relative;width:__WIDTH__px;height:__HEIGHT__px;overflow:hidden;background:#091021;">
        {ITEMS.map(i => __ITEM__)}
    </div>;
}

export default App;
"#;
    let item = match std::env::var("SOLITE_WORKLOAD")
        .as_deref()
        .unwrap_or("animate")
    {
        "forms" => r#"<input value="example" />"#,
        "text" => {
            r#"<div><p style="width:120px">Wrapped text for scrollbar measurement.</p></div>"#
        }
        "static" | "patches" => "<div />",
        "animate" => "<div style={style(i)} />",
        name => panic!("unknown workload {name}"),
    };
    component
        .replace("__ITEM__", item)
        .replace("__ITEM_COUNT__", &item_count.to_string())
        .replace("__WIDTH__", &width.to_string())
        .replace("__HEIGHT__", &height.to_string())
        .replace("__X_LIMIT__", &x_limit.to_string())
        .replace("__Y_LIMIT__", &y_limit.to_string())
}

fn run_benchmark(
    element_count: usize,
    width: usize,
    height: usize,
    frames: usize,
    warmup_frames: usize,
) -> std::io::Result<()> {
    let (device, queue) = pollster::block_on(headless::init_headless_device(
        "solite-perf-bench",
        wgpu::PowerPreference::HighPerformance,
    ));
    let patches = std::env::var("SOLITE_WORKLOAD").as_deref() == Ok("patches");
    let count = std::env::var("SOLITE_INSTANCES")
        .map_or(1, |s| s.parse::<usize>().unwrap())
        .max(1);
    let active = std::env::var("SOLITE_ACTIVE")
        .map_or(count, |s| s.parse::<usize>().unwrap())
        .min(count);
    let wait = std::env::var_os("SOLITE_WAIT_GPU").is_some();
    let component_source = compile_component_source_or_identity(&build_component(
        if patches { 1 } else { element_count },
        width,
        height,
    ))?;
    let init = Instant::now();
    let mut panels = Vec::new();
    for _ in 0..count {
        let (instance, _rx) = Instance::new(
            InstanceConfig {
                width: width as u32,
                height: height as u32,
                device: device.clone(),
                queue: queue.clone(),
                stylesheets: vec![],
                document_scroll: false,
                base_url: None,
                initial_state: None,
                registered_resources: vec![],
                scale_factor: 1.0,
            },
            &component_source,
        )
        .expect("create instance");
        let (tx, rx) = std::sync::mpsc::channel();
        let applied = instance.state();
        instance.set_redraw_callback(move || {
            let now = Instant::now();
            let sequence = applied.get("applied").and_then(|v| v.as_u64());
            let _ = tx.send((sequence, now));
        });
        panels.push((instance.state(), instance, rx));
    }
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let blit = solite::gpu::BlitContext::new(&device, format);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("benchmark output"),
        size: wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let drain = || device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    drain();
    println!(
        "panels={count} active={active} init={:?} wait_gpu={wait}",
        init.elapsed()
    );
    let mut published = Vec::new();
    let mut composition = Vec::new();
    let mut completions = Vec::new();
    let mut extra = 0;
    let mut total = Instant::now();
    let mut draws = Vec::with_capacity(count);
    for frame in 0..(frames + warmup_frames) {
        if frame == warmup_frames {
            drain();
            total = Instant::now();
        }
        let start = Instant::now();
        for (state, instance, _) in &mut panels[..active] {
            if patches {
                for i in 1..element_count {
                    state.set("score", json!(frame * element_count + i));
                }
            }
            // The final patch is acknowledged by the component, so another
            // worker wake cannot make a partially applied batch look complete.
            state.set("phase", json!(frame + 1));
            instance.tick();
        }
        draws.clear();
        let mut ready = start;
        for (_, _, rx) in &panels[..active] {
            loop {
                let (sequence, timestamp) = rx
                    .recv_timeout(Duration::from_secs(60).saturating_sub(start.elapsed()))
                    .expect("worker failed to publish");
                if sequence == Some((frame + 1) as u64) {
                    ready = ready.max(timestamp);
                    break;
                }
                extra += 1;
                assert!(
                    start.elapsed() < Duration::from_secs(60),
                    "phase was never applied"
                );
            }
        }
        for (_, instance, _) in &panels {
            draws.push(instance.render_draw(0, 0, width as u32, height as u32));
        }
        let compose = Instant::now();
        blit.blit(
            &device,
            &queue,
            &target,
            width as u32,
            height as u32,
            &draws,
        )
        .unwrap();
        let submitted = Instant::now();
        if wait {
            drain();
        }
        if frame >= warmup_frames {
            published.push(ready - start);
            composition.push(submitted - compose);
            if wait {
                completions.push(start.elapsed());
            }
        }
    }
    drain();
    extra += panels
        .iter()
        .map(|(_, _, rx)| rx.try_iter().count())
        .sum::<usize>();
    println!("additional publications={extra}");
    let elapsed = total.elapsed().as_secs_f64() * 1000.;
    println!(
        "benchmark: elements={element_count} viewport={width}x{height} frames={frames} warmup={warmup_frames}"
    );
    if active > 0 {
        println!("{}", bench_stats("publish", &published, elapsed));
    }
    println!("{}", bench_stats("composition", &composition, elapsed));
    if wait {
        println!("{}", bench_stats("complete", &completions, elapsed));
    }
    Ok(())
}

#[cfg(feature = "jsx-compiler")]
fn compile_component_source_or_identity(source: &str) -> std::io::Result<String> {
    compile_component_source(Path::new("perf_animate_elements.jsx"), source)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err.to_string()))
}

#[cfg(not(feature = "jsx-compiler"))]
fn compile_component_source_or_identity(_source: &str) -> std::io::Result<String> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "perf_animate_elements example requires the `jsx-compiler` feature",
    ))
}

fn main() {
    let element_count = parse_arg(0, 4_000).max(1);
    let frames = parse_arg(1, 600);
    let width = parse_arg(2, 1200).max(1);
    let height = parse_arg(3, 900).max(1);
    let warmup_frames = parse_arg(4, 30);

    if let Err(err) = run_benchmark(element_count, width, height, frames, warmup_frames) {
        eprintln!("benchmark failed: {err}");
        std::process::exit(1);
    }
}
