# Mobile keyboard hosting

Solite keeps editing in Rust and uses a native iOS or Android editor for the
system keyboard. The fullscreen demo's **Keyboard demo** button opens a form
and a chat screen. Both use the same editor and geometry bridge.

## Host contract

Create one native adapter per drawable surface. Carry the current
`TextInputState.session` back through `dispatch_text_input_for_session` with
each asynchronous edit. The session changes when focus changes. Update the
native editor when its state changes and keep the existing responder between
fields. A changed `activation` on the same session allows a deliberate tap to
reopen the keyboard after the system Back action. Use the published UTF-8 offsets. Android converts them to UTF-16 for
the input connection. Winit IME events should have a single owner while the
native adapter is active.

Feed `KeyboardFrame` to `set_keyboard_frame` before drawing. A sample contains
the measured occlusion in surface-local logical pixels. Set `docked` only for
a keyboard that occupies the bottom edge. Leave safe-area insets in
`ViewportEnvironment`. The `--solite-bottom-occlusion` CSS variable is the
union of bottom occlusions, and `--solite-usable-height` subtracts that union
once. Hosts with only a bottom inset can keep setting `keyboard_inset`. Reset
the keyboard on detach and publish a fresh snapshot on resume.

An adapter can send an idle snapshot after an interrupted transition. A fresh
snapshot reconciles geometry even if the OS omitted an animation callback.
Sample the native window that owns the editor. A window that the host already
resized should report only overlap with its remaining drawable bounds.

## Forms, chat, and native views

- `useKeyboard()` returns a typed Solid accessor. Use
  `keyboardStyle("resize" | "padding" | "sticky")` for layout. For keyboard
  reveal, put `data-solite-keyboard-offset` (logical pixels) on the scrollport
  or field to leave room for an app footer. Core caret reveal uses immediate
  scrolling so it also works with Reduce Motion enabled.
- Use `bindKeyboardChat(scrollport, { lift, inverted })` for post-layout
  anchoring. Forward its scroll and pointer handlers and call `dispose` on
  unmount. For inverted history, lay out the list with reverse flow so its
  latest message sits at scroll offset zero. Prefer resizing the scrollport
  or inserting a composer spacer over animating the scroll offset itself.
- Set `data-solite-keyboard-taps="handled"` to keep editor focus while a
  clickable control runs, or use `always` for all non-editor taps in that
  region. Set `data-solite-keyboard-dismiss="on-drag"` for drag dismissal from
  a Solite scrollport.
- The native adapters accept an accessory and an app overlay through
  `setAccessoryView` and `setOverlayView`. Keep accessory and overlay content
  non-editable. Native overlays live inside the app window. UIKit accessory
  height is part of the platform geometry when the keyboard layout guide
  reports it. Android hosts add the panel height once if it occupies
  additional drawable space.
- Android 11+ hosts can opt a dedicated native view into interactive dismissal
  with `setInteractiveDismissalHandle`. Leave that capability off until the
  host has exercised it on device. On iOS an owning native `UIScrollView`
  can use UIKit's interactive dismissal; pure Solite scrollports use
  `on-drag` dismissal. The demo keeps interactive dismissal and placement
  above system keyboard windows disabled. Use the app overlay above the
  keyboard for menus or effects.

## Device release checks

Use the form near the bottom of a nested scrollport. Change the footer offset
while the keyboard is open, edit a long multiline field, then select all and
delete it. Switch rapidly between text, number, and emoji keyboards. Verify
stale native edits never reach the next field and system Search Emoji keeps
its own input when the accessory is visible.

In chat, test at the end and while reading history. Change keyboard height
without hiding it, animate composer or attachment height, and drag while that
happens. Test an interrupted hide, duplicate show after resume, and predictive
Back with both gesture and three-button navigation. There should be no second
jump when showing the same height twice.

On iPad, exercise both sides of a split window, floating keyboards, rotation,
and cancelled interactive dismissal. On Android, check Gboard and another
IME, hardware keyboard focus, and a dialog with a separate native window.
Check VoiceOver and TalkBack focus while opening and dismissing the app
overlay. Leave any advanced capability unavailable until those device checks
and its documented fallback pass.
