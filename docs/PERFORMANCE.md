# Solite 0.4 performance checks

## Native input

Run the serial worker benchmark on a machine with a headless GPU adapter.

```sh
cargo test -p solite --features "winit jsx-compiler" --test instance_worker measure_synchronous_input_latency -- --ignored --nocapture --test-threads=1
```

A Linux x86-64 development build with debug symbols disabled measured a median of 148 µs and a 95th percentile of 241 µs across 200 mouse moves over a static 64 × 64 logical pixel surface, after 10 warm-up moves. The measurement covers the host-to-worker round trip through the return of the input result. An in-progress paint, reactive handlers and dirty layout can increase latency. These figures describe this test machine and workload.

## Editor layout and paint

```sh
cargo test -p solite --features "winit gamepad jsx-compiler a11y" --lib measure_editor_layout_and_paint -- --ignored --nocapture --test-threads=1
```

A Linux development build with debug symbols disabled alternated insertion and
backspace in a focused, wrapping text area on a 100 × 100 surface. After five
warm-up frames, 50 samples gave a layout median of 3.38 ms and p95 of 22.88 ms.
Paint submission took 14.13 ms at the median and 50.28 ms at p95. The latter
includes CPU preparation and queue submission, excluding an explicit wait for
GPU completion. Other builds were active on this machine during this run.

## Virtual collections

```sh
cargo test -p solite --features "winit gamepad jsx-compiler a11y" --lib instance::tests::collections -- --test-threads=1 --nocapture
```

The 100 × 100 logical pixel tests use 20-pixel rows, one overscan row, numeric
data and a simple clickable label per item. The grid fits four columns.
QuickJS reports the live heap after garbage collection, including the runtime,
source data and indexes. The numbers exclude native memory and GPU textures.

| Dataset | Mounted document nodes at start / end | JS heap at start / end (bytes) |
|---|---:|---:|
| 100,000 list items, eight jumps | 25 / 22 | 9,021,883 / 9,012,474 |
| 10,000 grid items, one jump | 76 / 76 | 1,518,199 / 1,518,025 |

## Three world-space surfaces

```sh
cargo test -p solite --features "bevy-world-demo winit gamepad a11y" --lib measure_three_world_surfaces -- --ignored --nocapture --test-threads=1
```

On Linux x86-64 in a development build with debug symbols disabled, updating
three independent 320 × 180 panels took 49.48 ms at the median and 53.56 ms
at p95 over 20 samples after five warm-ups. Each sample routed a moving ray
to each panel, updated its label and submitted the three paints. This measures
the engine-independent path, excluding Bevy compositing and an explicit wait
for GPU completion.

With a concurrent WebAssembly release build on the same machine the median
rose to 77.99 ms and p95 to 230.98 ms. Use an idle machine and release-mode
measurements to estimate a game frame budget.

## Published frames and throughput

Build the native benchmark once, then time the executable directly. The arguments
are item count, samples, physical width, physical height and warm-up frames.
Scale is 1. The worker callback timestamps texture publication. One update per
panel is in flight, with GPU execution pipelined across frames. FPS includes
composition and a final device drain. Set SOLITE_WAIT_GPU to include a device
drain per frame and measure latency. A static workload submits state unrelated
to the document. The patches workload submits N−1 ordered writes to
`score` and one final `phase` marker. A component effect acknowledges the marker.
Only callbacks with the matching sequence complete a sample. Additional
publications are counted separately, including warm-up. Set `SOLITE_ACTIVE`
to 0 or 1 to composite every panel with zero or one receiving updates.

```sh
cargo build --locked --release --features jsx-compiler --example perf_animate_elements
bench=target/release/examples/perf_animate_elements
for n in 100 1000 5000; do "$bench" "$n" 100 640 480 10; done
for n in 1 50 500; do SOLITE_WORKLOAD=forms "$bench" "$n" 100 640 480 10; done
for n in 100 1000 10000; do SOLITE_WORKLOAD=static "$bench" "$n" 100 640 480 10; done
SOLITE_WORKLOAD=text "$bench" 100 100 640 480 10
for n in 1 100 1000; do SOLITE_WORKLOAD=patches "$bench" "$n" 100 640 480 10; done
for n in 1 4 16 64; do SOLITE_INSTANCES=$n /usr/bin/time -l "$bench" 10 100 320 180 10; done
SOLITE_WAIT_GPU=1 "$bench" 100 100 640 480 10
cargo test --release --lib --test instance_worker measure_ -- --ignored --nocapture --test-threads=1
```

On macOS, time -l reports process CPU and peak resident memory. Use time -v on
Linux. For per-operation counts and durations, set SOLITE_PROFILE=1 **at
compile time**. Each stderr record gives the stage and elapsed nanoseconds.
Spans nest, so do not sum them. Logging perturbs timing. Compare throughput
with profiling disabled, using the same adapter and warm-up on both builds.

## Release measurements

Apple M1 Max, macOS arm64, headless wgpu Metal, release, default features
plus `jsx-compiler`, scale 1. Compare `42e335d` and the optimized library
using the **same** current benchmark source in both checkouts. The old
example timed requests before the worker finished. The table shows the
median of three run medians in milliseconds, 100 frames per run after
10 warm-ups at 640 × 480, including submission of state through publication.

| Workload | Before | After |
|---|---:|---:|
| 1,000 patches | 7.437 | 5.103 |
| 100 animated elements | 1.343 | 1.312 |
| 100 text blocks | 0.643 | 0.503 |
| 50 inputs | 0.552 | 0.564 |
| 100 static nodes with unrelated state writes | 0.492 | 0.515 |

Patch latency decreased 31.4%. Median run p95 moved from 8.006 to 5.500 ms,
p99 from 9.267 to 6.645 ms and throughput from 131 to 191 frames/s.
Large batches still produced intermediate publications, about one per batch.
Reversing the build order for five more runs of 200 frames after 20 warm-ups
gave 0.551 → 0.493 ms for forms and 0.473 → 0.469 ms for static nodes.
Small differences were sensitive to run order. Clean ticks without writes
are checked separately in CI for zero publications and unchanged revision.

With a GPU drain each frame, 100 animated elements took 1.261 ms to publish,
0.032 ms for host composition submission and 2.362 ms end to end at p50
(2.829 ms p95, 3.186 ms p99). Short scaling checks with 15 samples after
three warm-ups gave 10.022 and 51.913 ms to publish 1,000 and 5,000 animated
elements respectively. 10,000 static nodes with unrelated writes took 4.663 ms.
Avoid writing unrelated state every frame. JavaScript can still invalidate
layout conservatively. Reuse `render_draw` for clean surfaces instead of
forcing a synchronous render.

### Stage comparisons

The isolated Rust benchmark measures QuickJS ticks after queuing 1,000
numeric writes, with 100 samples after five warm-ups. The other columns use
the editor and world workloads above in release mode. All values are medians
in milliseconds. These single runs had varying machine load. Use paired
runs for conclusions about speed and deterministic tests for skipped work.

| Through stage | Patch dispatch | Editor layout | Editor paint | Three surfaces |
|---|---:|---:|---:|---:|
| 1 · Measurement | 7.924 | 0.038 | 0.969 | 3.123 |
| 2 · Bridge and resources | 6.464 | 0.123 | 1.131 | 3.754 |
| 3 · Invalidation | 4.848 | 0.044 | 1.198 | 2.359 |
| 4 · Collections and input | 4.903 | 0.028 | 0.648 | 2.068 |
| 5 · Mobile | 5.303 | 0.067 | 1.068 | 2.070 |

Dispatch improved 33.1% overall. At 100 patches the median fell from 703 to
464 µs. Searching for an unchanged key behind 1,000 writes took 4.25 µs,
so the ordered queue remains linear. An isolated Node 24 experiment deferred
the bundled runtime's flush until the last of 1,000 writes. Median time over
40 batches after 10 warm-ups fell from 594 to 195 µs, but an effect saw one
update instead of 1,000. Production keeps per-write notifications.

A 100-input profile recorded 100 editor synchronizations across 71 paints.
A clean pointer round trip took 13 µs at p50 and 56 µs at p99. Behind a
state update it took 365 µs and 2,361 µs respectively. Avoid synchronous
worker queries while submitting large updates. Pointer delivery stays ordered.

### Stage 6 · Composition and damage

For each panel count below run the following with 0, 1 and all panels active.

```sh
for n in 1 4 16 64; do
  for k in 0 1 "$n"; do
    SOLITE_INSTANCES=$n SOLITE_ACTIVE=$k /usr/bin/time -l "$bench" 10 24 320 180 4
  done
done
```

Times are medians in ms. Initialization and peak process RSS include all
panels in the fully active run. Cached composition includes host submission.

| Panels | Cached composition | Publish one | Publish all | Init (s) | Peak MiB |
|---:|---:|---:|---:|---:|---:|
| 1 | 0.032 | 0.631 | 0.631 | 0.089 | 59 |
| 4 | 0.036 | 0.697 | 1.791 | 0.232 | 252 |
| 16 | 0.056 | 0.657 | 19.627 | 0.874 | 886 |
| 64 | 0.103 | 0.624 | 50.325 | 3.600 | 1193 |

Update only panels whose data changed. At 64 simultaneous updates throughput
was 18.9 frames/s. In a separate instrumented 16-panel run, median scene
construction took 12 µs, bind group creation 1.8 µs and renderer submission
9,775 µs per panel. With one panel and 100 animated elements, JavaScript
took 1,355 µs, layout 482 µs, scene construction 59 µs and submission
1,012 µs. Logging and concurrent builds affected these profiles. Investigate
concurrent submission before adding retained scenes, bind group caches or
draw batching.

A follow-up prototype put a process-wide mutex around Vello submission. On
the same Mac with 24 frames and four warm-ups, three runs at 16 active panels
had median publication times of 15.106 ms without the mutex and 8.091 ms
with it. At 64 panels the medians were 51.202 ms and 52.735 ms, respectively.
The 64-panel mutex run also reached 174 ms p99. This suggests contention
matters at 16 panels, but a global lock is not a consistent improvement and
would serialize unrelated devices. It was removed after the experiment.
The native Vello path now limits concurrent submissions to two for groups
of up to 32 painters sharing the same `Arc<wgpu::Device>`. Scene construction
remains parallel, and the permit is released after submission without a
device wait. Unrelated devices get independent schedules. Groups above 32
keep parallel submission because bounds of two and eight both slowed the
64-panel workload. Skia uploads and single-threaded WASM use their existing
submission paths.

The final scheduler was compared with the previous implementation in three
alternating runs per case, using the same settings as the table above. Values
are medians across runs in milliseconds.

| Active panels | p50 before → after | p95 before → after | p99 before → after |
|---:|---:|---:|---:|
| 1 | 0.705 → 0.639 | 0.937 → 0.869 | 1.054 → 0.999 |
| 16 | 13.876 → 9.430 | 19.828 → 16.579 | 21.503 → 23.913 |
| 64 | 54.117 → 52.342 | 78.952 → 76.553 | 86.132 → 82.170 |

The 16-panel median improved by 32%, while p99 varied and increased in this
comparison. The 64-panel case runs without the limit, so its numbers show
run-to-run variation. These measurements cover Metal.

### Caret damage

A blink can change only the Solite-owned caret overlay. Solite takes the
union of its previous and current bounds in physical pixels and captures the
region from a full render of each blink state. Subsequent blinks copy the
matching pixels into the output texture. The copied pixels retain the original renderer output, including transparency,
clipping, transforms and shadows. A comparison between two full Metal passes
can vary by one channel step at blended shadow edges. It skips
scene construction, rasterization and layout on a cache hit.

The cache holds at most two regions, each at most one eighth of the surface.
Resize, layout, scrolling, resource changes and other paint requests drop the
cache. The first two blinks on a stable document still require full paints.
Document changes continue to repaint the whole surface.

```sh
cargo test --locked --release --lib measure_caret_damage -- --ignored --nocapture
```

At 1280 × 720 on M1 Max Metal, 100 samples after ten warm-ups measured
1.487 ms p50, 1.822 ms p95 and 4.644 ms p99 for full paints. Warm cached
paints took 0.219 ms p50, 0.270 ms p95 and 0.310 ms p99. Both paths include
a device wait. The benchmark excludes the initial captures.

### Mobile checks

On the iPhone 17 simulator, an instrumented fullscreen dashboard recorded
116 paints in 255 ticks. Median Skia painting took 1.242 ms, alpha conversion
1.937 ms and texture upload submission 1.601 ms. Total CPU paint took
4.987 ms at p50. These exclude GPU completion. Keep the CPU backend until
physical hardware comparisons justify a change.

The mobile demo and a separate touch fixture exercised rotation, keyboard
editing, four-direction scrolling, inertia and accepted/rejected drops on
iPhone 17 and iPad mini A17 Pro (26.5), iPad mini 6 (17.5), Android 13
(API 33, three buttons) and Android 17 (API 37, gestures). Native automation
checked accessibility focus and actions. On Android 17, 125 ms swipes
occasionally failed under concurrent load and passed in isolation. Android
13 dropped characters in rapid adb text injection on both revisions.
Gboard taps passed. Emulator results do not establish physical frame pacing,
battery use, spoken screen-reader behavior or GPU cost.
