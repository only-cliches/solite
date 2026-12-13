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
