# iOS text input adapter

`SoliteTextInputAdapter.swift` embeds a transparent `UITextView` as the native
`UITextInput` endpoint for UIKit's keyboard and IME. The Rust renderer remains
the visible text UI; UIKit supplies composition, autocorrection, dictation,
hardware keyboard input, selection, and accessibility text services.

## Add to a host

1. Add the Swift file to the app target. It requires UIKit and no third-party
   packages.
2. Implement `SoliteTextInputSink`. Forward each event to
   `Instance::dispatch_text_input(TextInputEvent)` and use
   `Instance::text_input_state()` to refresh the adapter. Convert the callback's
   bottom inset in physical pixels to the host's viewport state.
3. Create `SoliteTextInputAdapter(surface:sink:)` for the rendering surface.
   Call `update(text:anchor:focus:purpose:multiline:)` when focus/state changes.
   Offsets are UTF-8 bytes; use the redacted surrounding text supplied by Rust
   for password fields. For an existing password, seed the private native
   mirror separately with `setSecureTextSnapshot`; do not pass it through
   surrounding-text state.
4. Position the IME anchor by calling `setCaretRect(_:)` with a rectangle in
   surface-local UIKit points (logical Solite coordinates). Call
   `showKeyboard()` and `hideKeyboard()` with focus changes, then `detach()`
   when the surface is destroyed.

The adapter reports `Preedit`, `Commit`, `SetSelection`, `DeleteSurrounding`,
and explicit `Cancel` events. Keyboard notifications report the overlapping
bottom inset in physical pixels, matching the viewport feed used by the
mobile_fullscreen host. The keyboard return action is sent through
`soliteTextInputReturnRequested()`; forward it as `TextInputEvent::Submit` so
Solite dispatches the focused control's `submit` event.

For `demos/mobile_fullscreen`, add the file to the XcodeGen target, create the
adapter against the view hosting the Solite surface, and implement the sink by
calling the existing Rust FFI entry points. The existing
`solite_mobile_set_keyboard_inset` callback can receive
`soliteKeyboardInsetChanged(bottomPixels:)`.

## Validation

Manual device checks: Japanese/Chinese composition and candidate selection,
emoji and supplementary Unicode, autocorrection, selection handles, secure
password input, multiline editing, return action, keyboard show/hide, and
portrait/landscape inset changes.

The fullscreen demo wires this adapter through a focus-session mailbox. See [mobile keyboard hosting](../../docs/MOBILE_KEYBOARD.md) for frame geometry, native accessory and overlay slots, and fallback behavior.
