# Controller and keyboard navigation

A host with its own input system can call `ui.dispatch_navigation(action)?` on an instance or scene without enabling any extra features. A scene uses the focused surface and starts with the topmost surface. Use the returned `consumed` flag to route unused actions to gameplay.

Run the controller settings example on a desktop with a connected controller.

```sh
cargo run --example controller_settings --features "winit jsx-compiler gamepad"
```

Use the D-pad or left stick to move, south to submit, east to cancel and the shoulders to visit the previous or next control. Left and right adjust a focused slider or move a text caret. Submit opens the focused select. Up and down move within the popup, submit commits and cancel dismisses it.

## Focus and dialogs

```tsx
<section role="dialog" modal autofocus onCancel={close}>
  <button id="resume" navDown="settings" onClick={resume}>Resume</button>
  <button id="settings" navUp="resume" onClick={openSettings}>Settings</button>
</section>
```

Keep the opener mounted while displaying a nested dialog. The last visible modal in document order traps focus and blocks underlying pointer input. Removing or hiding the dialog restores focus to the opener. Give the dialog an `onCancel` handler to dismiss it.

Use `autofocus` on the initial control or its parent. Set `navUp`, `navDown`, `navLeft` or `navRight` to an element ID to override spatial movement. A container with `navGroup` scopes directional navigation. Add `navWrap` to cycle at its edges. Use `tabindex` for sequential navigation and `:focus-visible` for keyboard or controller focus styling.

Call `focus()` or `blur()` on a Solid node reference. Rust hosts can call `focus_by_id("resume")`, `focus(handle)`, `focused_element()` and `blur()`. Solite checks the target's generation, visibility, disabled state and modal scope before moving focus.

## Polling and bindings

The optional `gamepad` feature supplies `solite::gamepad::GamepadPoller`. Linux builds require the libudev development package. On Windows, macOS and Linux, initialize with `GamepadPoller::new()?`. On web use `GamepadPoller::new()`. The web poller reads the browser Gamepad API. It creates no UI elements.

```rust
poller.navigation_mut().bindings.dead_zone = 0.3;
poller.navigation_mut().bindings.repeat_delay = 0.4;
poller.navigation_mut().bindings.repeat_rate = 0.1;
for action in poller.poll(elapsed.as_secs_f32()) {
    ui.dispatch_navigation(action)?;
}
```

Bindings map physical buttons to actions. Delay and repeat interval are in seconds. Submit and cancel fire on the initial press only. Hosts can supply a `GamepadState` to `GamepadNavigation::update` directly. Positive stick Y means down.

With `bevy` and `gamepad`, the overlay reads Bevy's gamepad components. Configure the `SoliteGamepad` resource or set its `enabled` field to false to manage routing in your own systems.
