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
to the document. The patches workload writes the same key in order.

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
