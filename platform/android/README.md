# Android text input adapter

`src/main/kotlin/dev/solite/textinput/SoliteTextInput.kt` is an embeddable
Android IME endpoint. It uses a real `InputConnection` over a transparent,
focusable `View`; no WebView or browser DOM is involved.

## Add to a host

1. Copy the Kotlin source into the Android app module (or add
   `platform/android/src/main/kotlin` to its source sets). It has no third
   party dependencies.
2. Implement `SoliteTextInputListener`. Forward the five event variants to
   `Instance::dispatch_text_input(TextInputEvent)` using the Rust/JNI bridge
   already used by the host. Convert physical keyboard inset pixels to the
   viewport feed used by the host.
3. Create `SoliteTextInputAdapter(activity, listener)` and call `attach()`
   after the Activity window is available. It adds a 2dp transparent editor
   to the decor view and listens to its own `WindowInsets` callback so it does
   not replace the host's inset listener.
4. On focus, call `setState(text, anchor, focus, purpose, multiline)` with the
   latest `Instance::text_input_state()` data. Offsets are UTF-8 bytes. For a
   password field, `setState` does not overwrite the private native editor
   mirror. If the host has a secure initial value, seed it separately with
   `setSecureTextSnapshot`; never put that value in surrounding-text state.
5. Convert the caret's logical surface rectangle to physical pixels and call
   `setCaretRect(left, top, width, height)`. Call `showKeyboard()` when the
   field receives focus, and `hideKeyboard()` or `detach()` on blur/destruction.

`purpose` accepts `text`, `email`, `number`, `search`, `password`, `url`, `tel`,
and `multiline`. IME composing updates arrive as `Preedit`, committed text as
`Commit`, cursor movement as `SetSelection`, and backspace/delete as
`DeleteSurrounding`. The adapter converts Android's UTF-16 cursor units to the
Rust API's UTF-8 byte indices. `Cancel` can be sent by the host when cancelling
an active composition. The listener's `onInputAction` receives `submit` or
`search` for the IME action key; forward `submit` as
`TextInputEvent::Submit` so Solite dispatches the focused control's `submit`
event.

For `NativeActivity` hosts such as `demos/mobile_fullscreen`, this adapter can
be attached without replacing the native render surface. Keep its view in the
window's coordinate space and use the same physical pixel scale as the surface
viewport. The existing `soliteMobileSetKeyboardInset` JNI path can be called
from `onKeyboardInsetChanged`.

## Validation

Manual device checks: Gboard composition and candidate selection, emoji and
supplementary Unicode, selection handles, password entry, multiline newline,
keyboard show/hide, and inset updates while rotating. This source is intended
to be added to an Android Gradle module with compile SDK 30 or newer.

The fullscreen demo wires this adapter through a focus-session mailbox. See [mobile keyboard hosting](../../docs/MOBILE_KEYBOARD.md) for frame geometry, native accessory and overlay slots, and fallback behavior.
