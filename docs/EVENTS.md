# Rust and TypeScript events

Define one enum per direction. Use the Serde attributes
`#[serde(tag = "name", content = "payload", rename_all = "camelCase")]`
to give Rust and TypeScript the same names and payload shapes. The
[typed events example](../examples/typed_events.rs) derives `Deserialize` and
implements `solite::FromUiEvent` for UI messages. It derives `Serialize` and
implements `solite::ToUiEvent` for host messages.

Drain the receiver returned when mounting an instance:

```rust
while let Ok(event) = events.try_recv() {
    match event.decode::<UiEvent>() {
        Ok(UiEvent::Pause) => pause(),
        Ok(UiEvent::SetVolume { percent }) => set_volume(percent),
        Err(error) => eprintln!("Invalid UI event: {error}"),
    }
}
ui.dispatch_host_event(&HostEvent::ShowVolume { percent: 75 })?;
```

On native targets, `dispatch_host_event` serializes before queuing delivery on
the instance worker. On WebAssembly, it dispatches synchronously. The return
value describes work pending or caused by dispatch. It does not acknowledge
handling by the UI.

```tsx
import { createEventBridge, onCleanup } from "solite-runtime";
import type { UiEvent } from "./generated/UiEvent";
import type { HostEvent } from "./generated/HostEvent";

const events = createEventBridge<UiEvent, HostEvent>();

function VolumeControls() {
  onCleanup(events.on("showVolume", ({ percent }) => updateVolume(percent)));
  return <button onClick={() => events.emit({ name: "pause" })}>Pause</button>;
}
```

The callback receives the payload directly. A Rust unit variant has no payload
in the TypeScript union, and its listener receives `null`. Use `onCleanup` for
component-scoped subscriptions or call the returned unsubscribe function
yourself. A bridge listens only to events for the current instance.

## Generate and check bindings

The example derives TypeScript declarations with `ts-rs`. Run its export
command after editing the Rust event definitions. Commit the generated files
so editors, bundlers, and live reload can use them directly.

```sh
cargo run --example typed_events --features jsx-compiler -- --export
cargo run --example typed_events --features jsx-compiler -- --check
cargo run --example typed_events --features jsx-compiler
```

The last command mounts the TSX example on a headless GPU device and exercises
both directions. TypeScript checks event names and payloads at compile time.
Rust checks received messages during decoding. Use JSON-compatible fields,
finite numbers, and strings for identifiers that may exceed JavaScript's safe
integer range. UI events over 256 KiB are rejected by the bridge and can be
diagnosed with `Instance::take_send_event_error`.
