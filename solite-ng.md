# Solite — Game UI Interaction and Component Roadmap

## Summary

Bring Solite closer to Unity UI Toolkit's runtime capabilities while preserving its Rust host integration, SolidJS reactivity, CSS layout, GPU texture rendering, and independence from the browser DOM.

Implement the following features across six incremental milestones.

| Milestone | Deliverable | Complexity |
|---|---|---|
| 1 | Synchronous input, pointer events and multitouch | High |
| 2 | Gamepad navigation and focus management | Medium |
| 3 | Single-line and multiline text editing | High |
| 4 | Virtualized lists and grids | Medium |
| 5 | Virtualized trees and data tables | Medium |
| 6 | World-space UI and Bevy integration | High |

Each milestone should be independently usable, tested, documented and committed.

## 1. Synchronous input and pointer handling

**Goal:** Allow games to accurately route input between Solite and their own gameplay systems.

### Synchronous dispatch

Replace the existing asynchronous input dispatch API with synchronous input processing.

```rust
pub struct InputResult {
    pub consumed: bool,
    pub needs_paint: bool,
    pub jobs_pending: bool,
}
```

- Return `Result<InputResult, InputError>` from input dispatch methods.
- Keep `TickResult` for `tick()` and non-input runtime work.
- Retain the native worker thread. Dispatch waits for event processing and default actions to complete, while painting remains asynchronous.
- Preserve ordering with previously submitted state updates and ticks. Resolve dirty layout for hit testing without requiring a GPU paint.
- Return explicit errors for paused, stopped or reentrant worker dispatch to prevent deadlocks.
- Process browser and existing Bevy core-instance input directly.
- Propagate consumption through `Scene`, `WinitBridge` and Bevy integration.

An event is consumed when an interactive control handles it, a handler explicitly consumes it, a pointer is captured, or an active modal blocks underlying interaction. Decorative elements allow gameplay input through.

### Unified pointer events

Introduce a common pointer model for mouse, touch and pen input.

```rust
pub struct PointerEvent {
    pub id: PointerId,
    pub kind: PointerKind,
    pub phase: PointerPhase,
    pub x: f32,
    pub y: f32,
    pub button: Option<MouseButton>,
    pub buttons: PointerButtons,
    pub pressure: Option<f32>,
}
```

Expose pointer handlers in TSX.

```tsx
<div
  onPointerDown={e => {
    e.currentTarget.setPointerCapture(e.pointerId);
  }}
  onPointerMove={e => updateSlider(e.localY)}
  onPointerUp={e => finishDrag()}
  onPointerCancel={e => cancelDrag()}
/>
```

Implement the following capabilities.

- Pointer down, move, up, cancel, enter, leave, over and out.
- Per-pointer capture, release and capture-change events.
- Independent simultaneous touch tracking.
- Client coordinates, element-local coordinates and resolved element bounds.
- Capture, target and bubbling event phases.
- `preventDefault()`, `stopPropagation()` and explicit `consume()`.
- Public hit testing with stable, generation-checked element handles.
- Automatic cancellation on window focus loss, element removal and surface destruction.

Retain existing mouse and touch entry points as adapters to the unified system. Prevent duplicate activation when compatibility events are generated.

### Click behavior

Change pointer-driven `onClick` to fire on release over the original activation target. Suppress clicks after cancellation, scrolling or a recognized drag. Preserve keyboard activation semantics.

Immediate actions such as steering and accelerator pedals use `onPointerDown`.

### Demo migration

- Remove the driving HUD's fullscreen drag-capture workaround and hardcoded slider geometry.
- Remove the mobile demo's host-managed touch map and duplicated control hitboxes.
- Support simultaneous steering and acceleration through Solite.
- Update existing tests and examples for synchronous dispatch and release-based clicks.

**Acceptance criteria:** The host immediately knows whether input was consumed. Two fingers can independently operate controls, and a captured slider continues receiving movement outside its bounds.

## 2. Gamepad navigation and focus management

**Goal:** Make entire game menus usable without a mouse.

### Navigation API

```rust
pub enum NavigationAction {
    Up,
    Down,
    Left,
    Right,
    Next,
    Previous,
    Submit,
    Cancel,
}
```

Expose `Instance::dispatch_navigation()` and equivalent `Scene` routing.

Implement spatial navigation using resolved element rectangles, directional eligibility, perpendicular overlap and distance. Use document order to resolve ties.

Support the following navigation and focus behaviors.

- Automatic directional focus.
- Explicit directional overrides by element ID.
- Existing Tab and Shift+Tab behavior.
- Programmatic focus and blur.
- Automatic scrolling to reveal focused elements.
- `:focus-visible` styling based on input modality.
- Focus scopes, modal trapping and focus restoration.
- Configurable wrapping within navigation groups.
- Initial focus through `autofocus`.

```tsx
<div role="dialog" modal autofocus>
  <button id="resume" navDown="settings">Resume</button>
  <button id="settings" navUp="resume">Settings</button>
</div>
```

Focused controls receive navigation actions first. Sliders adjust values, selects navigate options and text fields move the caret. Unhandled actions fall back to navigation.

### Optional gamepad integration

Add a `gamepad` Cargo feature.

- Use `gilrs` for supported native desktop platforms.
- Use the browser Gamepad API on web, without DOM-based UI.
- Use Bevy's existing gamepad input when running under Bevy.
- Allow other hosts, including mobile hosts, to provide abstract navigation actions directly.

Provide configurable bindings, analog dead zones, initial repeat delay and repeat rate. Default to D-pad and left-stick navigation, south-button submit and east-button cancel.

Add a controller-driven settings menu demo with nested dialogs, sliders, toggles and dropdowns.

**Acceptance criteria:** A user can navigate the entire demo, modify settings, open and dismiss dialogs, and return to the original focused control using only a controller.

## 3. Production-grade text editing

**Goal:** Provide a shared text editing implementation for single-line fields and multiline editors.

### Supported controls

```tsx
<input type="text" placeholder="Player name" />

<input type="password" />

<input type="search" />

<textarea
  rows={5}
  placeholder="Enter a message"
/>
```

Preserve existing number, range, checkbox, radio and password functionality.

Use Blitz's existing Parley editor integration for text shaping, visual cursor movement, selection geometry and composition. Consolidate Solite's existing text state so the document and editor cannot independently own conflicting values.

### Editing features

- Grapheme-aware cursor movement, deletion and selection.
- Mouse positioning, drag selection and touch selection handles.
- Double-click word selection and triple-click line selection.
- Horizontal scrolling for single-line fields.
- Wrapping and vertical scrolling for multiline fields.
- Home, End, Page Up, Page Down and word navigation.
- Undo and redo with grouped typing operations.
- Clipboard cut, copy and paste through host services.
- Controlled and uncontrolled values.
- `maxlength`, `readonly`, `disabled`, placeholder and autofocus.
- Password masking with protected clipboard behavior.
- Enter submission for single-line fields and newline insertion for multiline fields.
- Accessible values, selection ranges and editing actions.

### IME and platform integration

Add a host-facing text input API for preedit updates, committed text, selection changes, composition cancellation and deletion.

Expose the focused editor's caret rectangle, keyboard purpose, surrounding text and selection to the host. Exclude sensitive password contents.

| Platform | Integration |
|---|---|
| Windows, macOS, Linux | Winit IME events and cursor positioning |
| Android | Native `InputConnection` bridge and soft keyboard |
| iOS | Native `UITextInput` bridge and keyboard lifecycle |
| Web | Host-supplied keyboard, text and composition events |
| Bevy | Forward keyboard and IME events through the integration |

Avoid duplicate insertion when platforms supply both key and committed-text events. Keep browser editing entirely inside Solite. Browser IME and virtual keyboard capabilities remain limited to events available from the host.

Add an interactive text-editing demo containing login fields, player names, search, chat and a multiline editor.

**Acceptance criteria:** Editing works with emoji, combining characters, CJK composition, multiline selection, clipboard operations and undo/redo. Mobile keyboard appearance keeps the active editor visible.

## 4. Virtualized lists and grids

**Goal:** Support large collections while keeping layout and painting proportional to visible content.

Add built-in Solid components exported from `solite-runtime`.

```tsx
<VirtualList
  items={players()}
  itemHeight={40}
  overscan={5}
  key={player => player.id}
>
  {player => <PlayerRow player={player} />}
</VirtualList>
```

```tsx
<VirtualGrid
  items={inventory()}
  cellWidth={80}
  cellHeight={80}
  gap={8}
  key={item => item.id}
>
  {item => <InventorySlot item={item} />}
</VirtualGrid>
```

### Runtime additions

Expose element measurement and scrolling through Solite's own node handles.

- `getBoundingClientRect()`
- `clientWidth` and `clientHeight`
- `scrollWidth` and `scrollHeight`
- `scrollTop` and `scrollLeft`
- `scrollTo()` and `scrollIntoView()`
- Layout change subscriptions.

These APIs operate on Blitz's resolved layout without browser DOM dependencies.

### Virtualization behavior

- Mount visible items plus configurable overscan.
- Preserve logical scroll extent using spacer elements.
- Support stable keys, insertion, deletion, sorting and filtering.
- Support fixed and measured variable-height list rows.
- Use indexed cumulative heights for efficient variable-height lookup.
- Implement responsive grid column counts.
- Preserve scroll position when earlier rows change size.
- Retain focused and captured items until interaction completes.
- Support keyboard and gamepad navigation into currently unmounted items.
- Expose `scrollToIndex()` and `scrollToKey()`.

**Acceptance criteria:** A 100,000-item list and a 10,000-item inventory grid run with mounted element counts bounded by the viewport, overscan and active interactions.

## 5. Virtualized tree views and data tables

Build these components on the collection infrastructure from milestone 4.

| Component | Features |
|---|---|
| `TreeView` | Expand/collapse, nested children, lazy loading, selection and keyboard navigation |
| `DataGrid` | Column definitions, custom cell rendering, sorting, filtering, resizing and selection |

```tsx
<DataGrid
  rows={players()}
  rowKey={player => player.id}
  columns={[
    { key: "name", title: "Player", sortable: true },
    { key: "score", title: "Score", sortable: true },
    { key: "ping", title: "Ping" },
  ]}
/>
```

- Flatten expanded tree branches into a virtualized row sequence.
- Preserve expanded and selected state by stable key.
- Support single and multiple selection.
- Provide sticky table headers and horizontal scrolling.
- Virtualize table rows with fixed-width or resizable columns.
- Support custom row and cell templates, including editable controls.
- Expose accessibility roles, logical row positions and expanded state.

Add a demo containing a large file hierarchy, inventory and sortable multiplayer leaderboard.

**Acceptance criteria:** Large hierarchical and tabular datasets remain responsive, and focus, selection and expansion survive filtering, sorting and virtualization.

## 6. World-space UI

**Goal:** Make interactive UI surfaces usable anywhere in a 3D scene while keeping rendering and scene composition under application control.

### Engine-independent API

Add a `world` module providing the following capabilities.

- UV-to-logical-coordinate conversion.
- Configurable UV transforms and vertical flipping.
- Ray-to-plane and ray-to-quad intersection helpers.
- Pointer routing across independent world surfaces.
- Per-surface resolution and scale factors.
- Capture retention when a pointer leaves a surface.

```rust
let point = surface.uv_to_logical(hit.uv);

let result = surface.dispatch_pointer(
    &mut instance,
    pointer.at(point),
)?;

if !result.consumed {
    game.handle_pointer(pointer);
}
```

The host supplies arbitrary mesh intersections, visibility, occlusion and interaction ordering. Solite handles interaction with the resulting UI coordinates.

Support using the same UI texture on multiple meshes while maintaining distinct surface identities for input.

### Bevy integration

Add an optional `bevy-world` feature extending the existing Bevy integration.

- `SoliteWorldPlugin`
- `SoliteWorldSurface`
- `SoliteWorldCamera`
- Entity-addressable UI state and events.
- Automatic texture binding through a Solite material.
- Bevy mesh raycasting and UV-based picking.
- Mouse, touch, controller and externally supplied ray input.

Use Bevy's mesh picking facilities and UV coordinates. Respect occluding geometry, camera visibility and surface interaction settings.

Retain the existing screen-space overlay plugin. Route captured pointers first, followed by interactive overlays and then eligible world-space hits in distance order.

Keep UI instances in a main-world non-send registry keyed by entity. Publish GPU textures during render extraction using the existing Bevy synchronization pattern. Release instances and GPU resources when entities are removed.

### Interactive 3D demo

Create a Bevy demo featuring the following elements.

- A 3D dashboard with interactive gauges and controls.
- A separate in-world settings screen.
- Screen-space HUD elements.
- Multiple independently interactive surfaces.
- Occlusion and input passing through to gameplay.
- Live Rust state updates and TSX events.

**Acceptance criteria:** Users can interact with UI on transformed meshes, drag across surface boundaries, and operate multiple independent world-space interfaces without browser DOM overlays or GPU-to-CPU texture readback.

## Testing and release strategy

### Automated coverage

| Area | Required coverage |
|---|---|
| Input | Synchronous consumption, ordering, capture, propagation, cancellation and worker safety |
| Multitouch | Simultaneous controls, independent release, focus loss and gesture arbitration |
| Navigation | Directional movement, overrides, modal trapping, scrolling and controller repeat |
| Text | Unicode, selection, IME composition, clipboard, wrapping, undo and accessibility |
| Collections | Bounded mounting, variable heights, selection retention and large datasets |
| World space | UV mapping, transformed surfaces, occlusion, capture and entity cleanup |

Run native unit and integration tests, browser builds and interaction tests, Bevy integration tests, and Android/iOS device tests where available. Use serial native GPU tests as the reliable baseline while tracking the existing parallel Vulkan loader crash separately.

Record performance measurements for synchronous input latency, layout and paint time, collection memory usage, and multiple world-space surfaces.

### Compatibility and documentation

- Target the next breaking release, **0.4.0**.
- Document synchronous input and release-based click behavior in a migration guide.
- Update all examples and demos alongside their corresponding API changes.
- Keep TypeScript declarations, generated runtime bundles and CLI templates synchronized.
- Update `CHANGELOG.md` under Unreleased for every milestone.
- Preserve optional dependencies behind Cargo features.
- Keep the browser DOM out of all Solite rendering, layout, editing and interaction implementations.

The live inspector, visual designer, localization package and custom procedural drawing API remain separate future milestones.
