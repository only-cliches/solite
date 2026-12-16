# Migrating to Solite 0.4

## Input and rendering

Mouse, wheel, touch and keyboard dispatch now return `Result<InputResult, InputError>`. Update custom `WinitEventTarget` implementations to forward the result. Use the returned `consumed` flag to decide whether gameplay should receive the same event. A hover can request a repaint while still allowing the game to handle motion.

```rust
let result = ui.dispatch_pointer(pointer)?;
if !result.consumed {
    game.handle_pointer(pointer);
}
if result.needs_paint || result.jobs_pending {
    window.request_redraw();
}
```

On native targets, the call waits for the UI worker to run handlers and default actions. An in-progress paint can delay dispatch. The next paint is asynchronous, so use the redraw callback to learn when the new texture is ready. On the web, the host continues to call `tick()` and `render()`.

Dispatch while painting is paused returns `InputError::Paused`. Resume painting before sending input. Dispatch from the same worker returns `InputError::Reentrant`, and a closed worker returns `InputError::Stopped`. Avoid holding locks needed by UI callbacks while dispatching.

## Activation and capture

A primary press and release on the same control activates it. Canceling, scrolling or dragging suppresses activation. Tests that used only a button-down event to simulate a click must also send button-up.

For immediate feedback or dragging, use pointer handlers. Capture keeps events going to the original control when the pointer leaves its bounds. Explicitly consume events when the UI should take precedence over gameplay.

```tsx
<div
  onPointerDown={e => {
    e.consume();
    e.currentTarget.setPointerCapture(e.pointerId);
    startDrag(e.localY);
  }}
  onPointerMove={e => {
    if (e.isCaptured) updateDrag(e.localY);
  }}
  onPointerUp={e => finishDrag(e.pointerId)}
  onPointerCancel={e => cancelDrag(e.pointerId)}
/>
```

Each pointer has its own identifier. Reserve `PointerEvent::MOUSE_ID` for the mouse. Supply coordinates in logical pixels and keep forwarding events while captured. Forward window focus loss to `cancel_pointers()` when using a custom host. The winit bridge handles this automatically.

Use `hit_test(x, y)?` to query the current layout without submitting a paint. A returned `ElementHandle` belongs to one instance. Check `is_element_valid(handle)` before reusing it after UI changes.
