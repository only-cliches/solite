# Solite 0.4 performance checks

## Native input

Run the serial worker benchmark on a machine with a headless GPU adapter.

```sh
cargo test -p solite --features "winit jsx-compiler" --test instance_worker measure_synchronous_input_latency -- --ignored --nocapture --test-threads=1
```

A Linux x86-64 development build with debug symbols disabled measured a median of 148 µs and a 95th percentile of 241 µs across 200 mouse moves over a static 64 × 64 logical pixel surface, after 10 warm-up moves. The measurement covers the host-to-worker round trip through the return of the input result. An in-progress paint, reactive handlers and dirty layout can increase latency. These figures describe this test machine and workload.
