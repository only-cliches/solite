# Editing text in Solite

Run the example with `cargo run --example editor --features "winit jsx-compiler"`.

```tsx
import { createEventBridge } from "solite-runtime";

const events = createEventBridge<{ name: "search"; payload: string }>();

<input type="search" placeholder="Search" maxLength={80}
  value={state.query} onInput={event => state.query = event.value}
  onSubmit={() => events.emit({ name: "search", payload: String(state.query ?? "") })} />

<textarea rows={5} defaultValue="Hello" placeholder="Chat message" />
```

Use `value` for a reactive value and write the new value back in `onInput`. For an
uncontrolled field use `defaultValue` once, or omit both props. Solite retains
the committed value across layout and paint. Changing the value externally
clears undo history. Echoing the current value preserves selection and history.

The shared editor supports drag selection, double-click word and triple-click
line selection, touch handles, visual arrows, Shift selection, Home, End,
Page Up and Page Down. Ctrl or Command with Left/Right moves by word.
Ctrl/Command+Z undoes grouped typing and Shift+Ctrl/Command+Z redoes it.
Single-line fields strip line breaks and submit on Enter. Text areas wrap and
insert a newline. Length limits count grapheme clusters. JS `selectionStart`
and `selectionEnd` in input events count Unicode scalar values.

Right-click a field to open Cut, Copy, Paste, and Select All. Clipboard actions
use the host's shell provider or an explicit `Arc<dyn solite::Clipboard>`
installed with `instance.set_clipboard(Some(service))`. The editor examples
use the system clipboard and show native context menus on macOS and Windows.
Other hosts can enable `set_host_text_context_menu(true)`, take the pending
request with `take_text_context_menu`, and apply a selected action with
`activate_text_context_menu`. On native builds clipboard calls run
synchronously on the worker. Avoid calling back into the instance or waiting
for the dispatching thread. Password fields block copying and cutting, mask
display text and redact the surrounding-text snapshot and accessibility value.
Application code can still read the value through `onInput` or the host input API.

## Host text services

Query `text_input_state()?` when focus or layout changes. A returned state gives
the keyboard purpose, logical caret rectangle, composition status, surrounding
text and directed selection. A scene translates the caret into scene space.
When it returns `None`, dismiss the keyboard. Report keyboard overlap in
logical pixels with `ViewportEnvironment::with_keyboard_inset` or use
`FullscreenViewport::set_keyboard_inset_physical` for physical pixels.

Send `TextInputEvent` through `dispatch_text_input` on the active instance or
scene. All host offsets are UTF-8 bytes. `SetSelection` uses the committed
buffer. `Preedit` supplies temporary marked text and a cursor range relative
to that text. `Cancel` discards it. `Commit` replaces the committed selection
and emits input. `DeleteSurrounding` removes the selection and byte counts on
each side, respecting grapheme boundaries. `Submit` mirrors Enter. Forward
each text change once, either as a printable key or through the IME.

- Desktop winit hosts forward window events to `WinitBridge::handle`, then
  call `bridge.sync_ime_window(&window, &mut instance)?` to update the platform
  candidate window. Bevy's overlay plugin forwards its window IME events.
- The [Android InputConnection](platform/android/README.md) and
  [iOS UITextInput](platform/ios/README.md) adapters are native source files
  for the host app. Connect their callbacks to the same Rust API through the
  app's native bridge. Cargo does not install them into a mobile project.
- Browser hosts provide key, text, composition and clipboard events. Solite
  creates no hidden input, editable element or DOM selection. Available IMEs
  and virtual keyboards depend on the host.
- The `a11y` feature exposes committed values, directed text selection and
  AccessKit selection and replacement actions.
