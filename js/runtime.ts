// Solid universal renderer + Reactivity bridge for solite.
// Build with:
//
//   cd js && npx esbuild runtime.ts --bundle --format=esm --outfile=dist/runtime.js
//
// 1) DOM ops:
//    - Bridge node IDs are wrapped in opaque objects so Solid never treats them as text.
// 2) State ops:
//    - `state` is a JS proxy backed by a Solid store.
//    - Rust calls `__sol_apply_state_patch(path, value)` each `tick()`.
//    - JS writes to `state` call `__sol_state_set(path, value_json)` to mirror to Rust.

import {
  createEffect,
  createMemo,
  createSignal,
  Errored,
  For,
  flush,
  Loading,
  Match,
  onCleanup,
  Repeat,
  Reveal,
  Show,
  Switch,
  untrack,
} from "solid-js";
import { createRenderer } from "@solidjs/universal";
import { createStore } from "solid-js";
import { VirtualGrid, VirtualList } from "./collections";

export interface KeyboardFrame {
  readonly occlusion: Readonly<{ x: number; y: number; width: number; height: number }> | null;
  readonly visible: boolean;
  readonly docked: boolean;
  readonly phase: "idle" | "opening" | "closing" | "interactive";
  readonly transition: number;
  readonly capabilities: Readonly<{ nativeAccessory: boolean; overlayAboveKeyboard: boolean; interactiveDismissal: boolean }>;
}

const [keyboardFrame, setKeyboardFrame] = createSignal<KeyboardFrame>({
  occlusion: null, visible: false, docked: false, phase: "idle", transition: 0,
  capabilities: { nativeAccessory: false, overlayAboveKeyboard: false, interactiveDismissal: false },
});
(globalThis as any).__sol_publish_keyboard = (json: string) => setKeyboardFrame(JSON.parse(json));
export function useKeyboard(): () => KeyboardFrame { return keyboardFrame; }

/** Apply to a keyboard-aware form, footer, or chat composer. */
export function keyboardStyle(mode: "resize" | "padding" | "sticky", offset = 0): Record<string, string> {
  const gap = Number.isFinite(offset) ? Math.max(0, offset) : 0;
  if (mode === "resize") return { "max-height": `max(0px, calc(var(--solite-usable-height) - ${gap}px))` };
  if (mode === "padding") return { "padding-bottom": `calc(var(--solite-bottom-occlusion) + ${gap}px)` };
  return { transform: `translateY(calc(var(--solite-safe-area-inset-bottom) - var(--solite-bottom-occlusion) - ${gap}px))` };
}

export interface KeyboardChatOptions {
  lift?: "always" | "whenAtEnd" | "never";
  /** Use with a column-reverse scrollport whose latest message is at offset zero. */
  inverted?: boolean;
}

/** Keep the end anchored across post-layout size changes. Forward user scroll
 * and pointer events via the returned handlers and dispose on unmount. */
export function bindKeyboardChat(scrollport: NodeHandle, options: KeyboardChatOptions = {}) {
  const contacts = new Set<number>();
  const end = () => options.inverted ? 0 : Math.max(0, scrollport.scrollHeight - scrollport.clientHeight);
  const atEnd = () => Math.abs(end() - scrollport.scrollTop) <= 2;
  let pinned = atEnd();
  const reconcile = () => {
    const lift = options.lift ?? "whenAtEnd";
    if (contacts.size || lift === "never" || (lift === "whenAtEnd" && !pinned)) return;
    const target = end();
    if (Math.abs(target - scrollport.scrollTop) > 0.5) scrollport.scrollTo(scrollport.scrollLeft, target);
  };
  const unobserve = scrollport.observeLayout(reconcile);
  const pointerEnd = (event: { pointerId: number }) => {
    contacts.delete(event.pointerId);
    if (!contacts.size) pinned = atEnd();
  };
  return {
    onScroll: () => { pinned = atEnd(); },
    onPointerDown: (event: { pointerId: number }) => { contacts.add(event.pointerId); },
    onPointerUp: pointerEnd,
    onPointerCancel: pointerEnd,
    dispose: unobserve,
  };
}

// Opaque wrapper for a Rust-side blitz-dom node ID.
export interface NodeHandle {
  readonly __solId: number;
  focus(): void;
  blur(): void;
  readonly clientWidth: number;
  readonly clientHeight: number;
  readonly scrollWidth: number;
  readonly scrollHeight: number;
  readonly scrollTop: number;
  readonly scrollLeft: number;
  getBoundingClientRect(): SoliteBounds;
  scrollTo(x: number, y: number): void;
  scrollIntoView(): void;
  observeLayout(callback: () => void): () => void;
  hasInteraction(): boolean;
  contains(nodeId: number): boolean;
}

type PathPart = string | number;

// Memoized so a given DOM id always returns the same wrapper object. Solid's
// universal renderer uses `===` to compare node handles (e.g. cleanChildren
// and reconcileArrays check `getParentNode(el) === parent` to decide what to
// remove); fresh wrappers per call would silently break list reconciliation
// when a reactive child swaps between an array of nodes and a single node.
type WeakHandleRef = { deref(): NodeHandle | undefined };
type WeakHandleCtor = new (target: NodeHandle) => WeakHandleRef;
const WeakHandle = (globalThis as any).WeakRef as WeakHandleCtor | undefined;
const handleCache = new Map<number, WeakHandleRef | NodeHandle>();
const handleFinalizer = typeof (globalThis as any).FinalizationRegistry === "function"
  ? new (globalThis as any).FinalizationRegistry((id: number) => {
      const entry = handleCache.get(id);
      if (entry && typeof (entry as WeakHandleRef).deref === "function" && !(entry as WeakHandleRef).deref()) {
        handleCache.delete(id);
      }
    })
  : undefined;
const handleCacheFallbackLimit = 4096;
const layoutObservers = new Map<number, Map<() => void, readonly number[]>>();
const interactionNodeIds = new Set<number>();
let interactionRevision = 0;

const readMeasurement = (id: number): readonly number[] =>
  ((globalThis as any).__sol_measure?.(id) as readonly number[] | undefined) ?? [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

const measurementSnapshot = (id: number): readonly number[] => [...readMeasurement(id), interactionRevision];

const measurementChanged = (a: readonly number[], b: readonly number[]): boolean =>
  a.length !== b.length || a.some((value, index) => Math.abs(value - b[index]) >= 0.01);

const subscribeLayout = (id: number, callback: () => void): (() => void) => {
  let callbacks = layoutObservers.get(id);
  if (!callbacks) layoutObservers.set(id, callbacks = new Map());
  callbacks.set(callback, measurementSnapshot(id));
  return () => {
    const current = layoutObservers.get(id);
    current?.delete(callback);
    if (current?.size === 0) layoutObservers.delete(id);
  };
};

const notifyLayoutObservers = (): boolean => {
  let notified = false;
  for (const [id, callbacks] of layoutObservers) {
    const next = measurementSnapshot(id);
    for (const [callback, previous] of [...callbacks]) {
      if (!measurementChanged(previous, next) || !callbacks.has(callback)) continue;
      callbacks.set(callback, next);
      notified = true;
      try { callback(); } catch (error) { console.error("Solite layout observer failed:", error); }
    }
  }
  if (notified) flush();
  return notified;
};

const hasInteractionInSubtree = (id: number): boolean => {
  for (const interactionId of interactionNodeIds) {
    let current: number | null = interactionId;
    while (current != null) {
      if (current === id) return true;
      current = __sol_getParentNode(current);
    }
  }
  return false;
};

const createNodeHandle = (id: number): NodeHandle => ({
  __solId: id,
  focus: () => __sol_requestFocus(id, true),
  blur: () => __sol_requestFocus(id, false),
  get clientWidth() { return readMeasurement(id)[4] || 0; },
  get clientHeight() { return readMeasurement(id)[5] || 0; },
  get scrollWidth() { return readMeasurement(id)[6] || 0; },
  get scrollHeight() { return readMeasurement(id)[7] || 0; },
  get scrollTop() { return readMeasurement(id)[8] || 0; },
  get scrollLeft() { return readMeasurement(id)[9] || 0; },
  getBoundingClientRect() {
    const [x, y, width, height] = readMeasurement(id);
    return { x, y, left: x, top: y, right: x + width, bottom: y + height, width, height };
  },
  scrollTo(x: number, y: number) { (globalThis as any).__sol_scroll_to?.(id, x, y); },
  scrollIntoView() { (globalThis as any).__sol_scroll_into_view?.(id); },
  observeLayout(callback: () => void) { return subscribeLayout(id, callback); },
  hasInteraction() { return hasInteractionInSubtree(id); },
  contains(nodeId: number) {
    let current: number | null = nodeId;
    while (current != null) {
      if (current === id) return true;
      current = __sol_getParentNode(current);
    }
    return false;
  },
});

const wrap = (id: number): NodeHandle => {
  const cached = handleCache.get(id);
  const existing = cached && typeof (cached as WeakHandleRef).deref === "function"
    ? (cached as WeakHandleRef).deref()
    : cached as NodeHandle | undefined;
  if (existing) return existing;
  const created = createNodeHandle(id);
  handleCache.set(id, WeakHandle ? new WeakHandle(created) : created);
  if (WeakHandle) handleFinalizer?.register(created, id);
  else if (handleCache.size > handleCacheFallbackLimit) {
    const removeCount = handleCache.size - handleCacheFallbackLimit;
    let removed = 0;
    for (const key of handleCache.keys()) {
      if (removed++ >= removeCount) break;
      handleCache.delete(key);
    }
  }
  return created;
};
(globalThis as any).__sol_nodeHandle = wrap;
(globalThis as any).__sol_notify_layout = notifyLayoutObservers;
(globalThis as any).__sol_set_interaction_nodes = (ids: number[]) => {
  const next = new Set(ids);
  if (next.size === interactionNodeIds.size && [...next].every(id => interactionNodeIds.has(id))) return;
  interactionNodeIds.clear();
  for (const id of next) interactionNodeIds.add(id);
  interactionRevision++;
  flush();
};
(globalThis as any).__sol_forgetHandles = (ids: number[]) => {
  for (const id of ids) {
    handleCache.delete(id);
    layoutObservers.delete(id);
  }
};
const unwrap = (n: NodeHandle | number | null | undefined): number =>
  typeof n === "number" ? n : n?.__solId ?? 0;
const unwrapOpt = (n: NodeHandle | number | null | undefined): number | null =>
  n == null ? null : typeof n === "number" ? n : n.__solId;

const toPathParts = (path: string): PathPart[] =>
  path === ""
    ? []
    : path.split(".").map((part) => (/^\d+$/.test(part) ? Number(part) : part));

const normalizeStateValue = (value: unknown) =>
  value && typeof value === "object" ? value : {};

// Low-level bridge ops provided by Rust on the global scope.
declare const __sol_requestFocus: (id: number, focused: boolean) => void;
declare const __sol_measure: (id: number) => readonly number[];
declare const __sol_scroll_to: (id: number, x: number, y: number) => boolean;
declare const __sol_scroll_into_view: (id: number) => boolean;
declare const __sol_createElement: (tag: string) => number;
declare const __sol_createTextNode: (text: string) => number;
declare const __sol_setProperty: (
  node: number | NodeHandle,
  key: string,
  value: unknown,
) => void;
declare const __sol_insertNode: (
  parent: number | NodeHandle,
  node: number | NodeHandle,
  anchor: number | NodeHandle | null,
) => void;
declare const __sol_removeNode: (
  parent: number | NodeHandle,
  node: number | NodeHandle,
) => void;
declare const __sol_setText: (node: number | NodeHandle, value: string) => void;
declare const __sol_isTextNode: (node: number | NodeHandle) => boolean;
declare const __sol_getFirstChild: (node: number | NodeHandle) => number | null;
declare const __sol_getNextSibling: (node: number | NodeHandle) => number | null;
declare const __sol_getParentNode: (node: number | NodeHandle) => number | null;
declare const __sol_state_set: (path: string, valueJson: string) => void;

declare global {
  // Exported for host + app code.
  var __sol_apply_state_patch: ((path: string, valueJson: string) => void) | undefined;
}

type RuntimeEventListener = (event: {
  type: string;
  detail: unknown;
  payload: unknown;
  defaultPrevented: boolean;
  preventDefault: () => void;
}) => void;

export interface SoliteBounds {
  readonly x: number; readonly y: number;
  readonly left: number; readonly top: number;
  readonly right: number; readonly bottom: number;
  readonly width: number; readonly height: number;
}

/** Event payload passed to pointer handlers installed on Solite elements. */
export interface SolitePointerEvent {
  readonly type: string;
  readonly target: number;
  readonly currentTarget: NodeHandle & {
    setPointerCapture(pointerId?: number): void;
    releasePointerCapture(pointerId?: number): void;
    getBoundingClientRect(): SoliteBounds;
  };
  readonly bounds: SoliteBounds;
  readonly pointerId: number;
  readonly isCaptured: boolean;
  readonly pointerType: "mouse" | "touch" | "pen";
  readonly eventPhase: 1 | 2 | 3;
  readonly phase: "down" | "move" | "up" | "cancel";
  readonly clientX: number;
  readonly clientY: number;
  readonly localX: number;
  readonly localY: number;
  readonly x: number;
  readonly y: number;
  readonly buttons: number;
  readonly button: number;
  readonly pressure: number;
  readonly defaultPrevented: boolean;
  preventDefault(): void;
  stopPropagation(): void;
  consume(): void;
  setPointerCapture(pointerId?: number): void;
  releasePointerCapture(pointerId?: number): void;
}

const stateStore = createStore<Record<string, unknown>>(normalizeStateValue({}));
let stateMap: Record<string, unknown> = stateStore[0] as unknown as Record<string, unknown>;
let setStateForPath = stateStore[1];
const proxyCache = new Map<string, any>();

const getStateValue = (parts: PathPart[]): unknown => {
  let current: unknown = stateMap;
  for (const p of parts) {
    if (current == null || (typeof current !== "object" && !Array.isArray(current))) {
      return undefined;
    }
    current = (current as Record<string | number, unknown>)[p];
  }
  return current;
};

const setStateForParts = (parts: PathPart[], value: unknown): void => {
  if (parts.length === 0) {
    const [nextState, nextSetter] = createStore(normalizeStateValue(value));
    stateMap = nextState as unknown as Record<string, unknown>;
    setStateForPath = nextSetter;
    proxyCache.clear();
    flush();
    return;
  }
  (setStateForPath as (update: (draft: any) => void) => void)((draft) => {
    let target = draft;
    for (const part of parts.slice(0, -1)) target = target[part];
    target[parts[parts.length - 1]] = value;
  });
  flush();
};

const propToPart = (raw: string | symbol): PathPart | undefined => {
  if (typeof raw !== "string") {
    return undefined;
  }
  return /^\d+$/.test(raw) ? Number(raw) : raw;
};

const makeStateProxy = (path: PathPart[]): any => {
  const key = path.join(".");
  if (proxyCache.has(key)) {
    return proxyCache.get(key);
  }

  const proxy = new Proxy(
    {},
    {
      get: (_target, rawProp) => {
        if (typeof rawProp === "symbol") {
          return (stateMap as any)[rawProp];
        }
        const part = propToPart(rawProp);
        if (part === undefined) {
          return (stateMap as any)[rawProp];
        }

        const nextParts = [...path, part];
        const value = getStateValue(nextParts);
        if (value === null || value === undefined) {
          return value;
        }
        return typeof value === "object" ? makeStateProxy(nextParts) : value;
      },
      set: (_target, rawProp, value) => {
        if (typeof rawProp === "symbol") {
          return false;
        }
        const part = propToPart(rawProp);
        if (part === undefined) {
          return false;
        }

        const nextParts = [...path, part];
        setStateForParts([...nextParts], value);
        __sol_state_set(nextParts.join("."), JSON.stringify(value));
        return true;
      },
      ownKeys: () => {
        const value = getStateValue(path);
        return value && typeof value === "object"
          ? Reflect.ownKeys(value as object)
          : [];
      },
      getOwnPropertyDescriptor: (_target, rawProp) => {
        if (typeof rawProp === "symbol") {
          return {
            configurable: true,
            enumerable: true,
            value: (stateMap as any)[rawProp],
            writable: true,
          };
        }
        const part = propToPart(rawProp);
        if (part === undefined) {
          return undefined;
        }
        const next = getStateValue([...path, part]);
        if (next === undefined) {
          return undefined;
        }
        return {
          configurable: true,
          enumerable: true,
          value: next,
          writable: true,
        };
      },
    },
  );

  proxyCache.set(key, proxy);
  return proxy;
};

const stateProxyObj = makeStateProxy([]);

// Keep Rust-facing calls numeric, but expose wrapped NodeHandle values to app/renderer
// code so node references remain stable object references for reconciler identity.
const rawCreateElement = __sol_createElement;
const rawCreateTextNode = __sol_createTextNode;
const rawSetProperty = __sol_setProperty;
const rawInsertNode = __sol_insertNode;
const rawRemoveNode = __sol_removeNode;
const rawSetText = __sol_setText;
const rawIsTextNode = __sol_isTextNode;
const rawGetFirstChild = __sol_getFirstChild;
const rawGetNextSibling = __sol_getNextSibling;
const rawGetParentNode = __sol_getParentNode;

(globalThis as any).__sol_createElement = (tag: string) => wrap(rawCreateElement(tag));
(globalThis as any).__sol_createTextNode = (text: string) =>
  wrap(rawCreateTextNode(text));
(globalThis as any).__sol_setProperty = (node: NodeHandle | number, key: string, value: unknown) =>
  rawSetProperty(unwrap(node), key, value);
(globalThis as any).__sol_insertNode = (
  parent: NodeHandle | number,
  node: NodeHandle | number,
  anchor: NodeHandle | number | null,
) => rawInsertNode(unwrap(parent), unwrap(node), unwrapOpt(anchor));
(globalThis as any).__sol_removeNode = (parent: NodeHandle | number, node: NodeHandle | number) =>
  rawRemoveNode(unwrap(parent), unwrap(node));
(globalThis as any).__sol_setText = (node: NodeHandle | number, value: string) =>
  rawSetText(unwrap(node), value);
(globalThis as any).__sol_isTextNode = (node: NodeHandle | number) =>
  rawIsTextNode(unwrap(node));
(globalThis as any).__sol_getFirstChild = (node: NodeHandle | number) =>
  rawGetFirstChild(unwrap(node));
(globalThis as any).__sol_getNextSibling = (node: NodeHandle | number) =>
  rawGetNextSibling(unwrap(node));
(globalThis as any).__sol_getParentNode = (node: NodeHandle | number) =>
  rawGetParentNode(unwrap(node));

const applyStatePatch = (path: string, value: unknown): void => {
  const parts = toPathParts(path);
  if (parts.length === 0) {
    const next = normalizeStateValue(value) as Record<string, unknown>;
    const nextKeys = new Set(Object.keys(next));
    for (const key of Object.keys(stateMap)) {
      if (!nextKeys.has(key)) {
        setStateForParts([key], undefined);
      }
    }
    for (const [key, entryValue] of Object.entries(next)) {
      setStateForParts([key], entryValue);
    }
    proxyCache.clear();
    return;
  }
  setStateForParts(parts, value);
};

// Host can initialize and inspect this object directly in JS code:
//   state.count = 1
//   state.user.name = "x"
globalThis.state = stateProxyObj as any;

const runtimeState = {
  // Merge `snapshot` into the existing store rather than replacing it.
  //
  // Replacing the store would invalidate every effect already registered
  // against the previous store handle (its tracked signal dependencies
  // would point at a dead store), so post-mount state syncs would silently
  // stop firing reactive updates. Per-key writes go through the existing
  // setter, which preserves reactivity.
  __init(snapshot: unknown) {
    const next = normalizeStateValue(snapshot);
    if (!next || typeof next !== "object") return;
    for (const [key, value] of Object.entries(next as Record<string, unknown>)) {
      setStateForParts([key], value);
    }
  },
};
(globalThis as any).__SOL_INITIAL_STATE != null &&
  runtimeState.__init((globalThis as any).__SOL_INITIAL_STATE);
(globalThis as any).__sol_state = runtimeState;
try {
  // Keep bootstrap data transient so repeated mounts in the same page keep
  // behavior deterministic.
  delete (globalThis as any).__SOL_INITIAL_STATE;
} catch (_err) {
  (globalThis as any).__SOL_INITIAL_STATE = undefined;
}

// Rust side applies Rust-origin state patches here (no feedback through __sol_state_set).
globalThis.__sol_apply_state_patch = (path: string, value_json: string) => {
  let value: unknown = null;
  try {
    value = JSON.parse(value_json);
  } catch (_err) {
    value = value_json;
  }
  applyStatePatch(path, value);
};

type SyncSource = "rust" | "js";
type SyncListener = (value: unknown, source: SyncSource) => void;

const syncedSlots = new Map<string, {
  value: ReturnType<typeof createSignal<unknown>>;
  writable: boolean | undefined;
  listeners: Set<SyncListener>;
}>();
const syncedWrites = new Map<string, string>();

function syncedSlot(name: string) {
  let slot = syncedSlots.get(name);
  if (!slot) {
    slot = { value: createSignal<unknown>(undefined), writable: undefined, listeners: new Set() };
    syncedSlots.set(name, slot);
  }
  return slot;
}

function freezeSnapshot(value: unknown): unknown {
  if (value !== null && typeof value === "object") {
    for (const child of Object.values(value)) freezeSnapshot(child);
    Object.freeze(value);
  }
  return value;
}

export const synced = {
  get<T = unknown>(name: string): T | undefined {
    return syncedSlot(name).value[0]() as T | undefined;
  },
  set(name: string, value: unknown): void {
    const writable = syncedSlots.get(name)?.writable;
    if (writable === undefined) throw new Error("Unknown synced value: " + name);
    if (!writable) throw new Error("Synced value is read-only: " + name);
    const json = JSON.stringify(value);
    if (json === undefined) throw new TypeError("Synced values require a JSON representation");
    syncedWrites.set(name, json);
  },
  onChange<T = unknown>(name: string, listener: (value: T, source: SyncSource) => void): () => void {
    const listeners = syncedSlot(name).listeners;
    const notify: SyncListener = (value, source) => listener(value as T, source);
    listeners.add(notify);
    return () => { listeners.delete(notify); };
  },
};

Object.assign(globalThis, {
  synced,
  __sol_publish_synced(json: string, source: SyncSource) {
    const updates = JSON.parse(json) as [string, unknown, boolean][];
    const notify: Array<() => void> = [];
    for (const [name, raw, writable] of updates) {
      const slot = syncedSlot(name);
      const initialized = slot.writable !== undefined;
      const value = freezeSnapshot(raw);
      slot.writable = writable;
      slot.value[1](() => value);
      if (initialized) {
        for (const listener of slot.listeners) {
          notify.push(() => {
            try {
              listener(value, source);
            } catch (error) {
              console.error(error);
            }
          });
        }
      }
    }
    // Solid publishes signal writes on flush, so listeners can read the new snapshot.
    flush();
    for (const listener of notify) listener();
    if (notify.length > 0) flush();
  },
  __sol_take_synced_writes() {
    if (syncedWrites.size === 0) return null;
    const writes = Array.from(syncedWrites, ([name, json]) => [name, JSON.parse(json)]);
    syncedWrites.clear();
    return JSON.stringify(writes);
  },
  __sol_has_synced_writes: () => syncedWrites.size > 0,
});

const runtimeEventListeners = new Map<string, Set<RuntimeEventListener>>();

const addRuntimeEventListener = (
  type: string,
  listener: RuntimeEventListener,
): void => {
  if (typeof type !== "string" || typeof listener !== "function") {
    return;
  }
  let listeners = runtimeEventListeners.get(type);
  if (!listeners) {
    listeners = new Set();
    runtimeEventListeners.set(type, listeners);
  }
  listeners.add(listener);
};

const removeRuntimeEventListener = (
  type: string,
  listener: RuntimeEventListener,
): void => {
  runtimeEventListeners.get(type)?.delete(listener);
};

const dispatchRuntimeEvent = (type: string, payloadJson: string): number => {
  const listeners = runtimeEventListeners.get(type);
  if (!listeners || listeners.size === 0) {
    return 0;
  }

  let detail: unknown = null;
  try {
    detail = JSON.parse(payloadJson);
  } catch (_err) {
    detail = payloadJson;
  }

  let defaultPrevented = false;
  const event = {
    type,
    detail,
    payload: detail,
    get defaultPrevented() {
      return defaultPrevented;
    },
    preventDefault() {
      defaultPrevented = true;
    },
  };

  const snapshot = Array.from(listeners);
  for (const listener of snapshot) {
    try {
      listener(event);
    } catch (err) {
      (globalThis as any).__sol_last_runtime_event_error =
        err instanceof Error ? err.message : String(err);
    }
  }
  return snapshot.length;
};

(globalThis as any).__sol_addEventListener = addRuntimeEventListener;
(globalThis as any).__sol_removeEventListener = removeRuntimeEventListener;
(globalThis as any).__sol_dispatch_runtime_event = dispatchRuntimeEvent;
if (typeof (globalThis as any).addEventListener !== "function") {
  (globalThis as any).addEventListener = addRuntimeEventListener;
}
if (typeof (globalThis as any).removeEventListener !== "function") {
  (globalThis as any).removeEventListener = removeRuntimeEventListener;
}

const hyphenateStyleName = (name: string): string =>
  name.replace(/[A-Z]/g, (match) => `-${match.toLowerCase()}`);

const styleToString = (value: unknown): string => {
  if (value == null || value === false) return "";
  if (typeof value === "string") return value;
  if (typeof value !== "object") return String(value);
  return Object.entries(value as Record<string, unknown>)
    .filter(([, v]) => v != null && v !== false)
    .map(([k, v]) => `${hyphenateStyleName(k)}: ${String(v)}`)
    .join("; ");
};

const classListToString = (value: unknown): string => {
  if (value == null || value === false) return "";
  if (typeof value === "string") return value;
  if (Array.isArray(value)) return value.filter(Boolean).join(" ");
  if (typeof value !== "object") return String(value);
  return Object.entries(value as Record<string, unknown>)
    .filter(([, v]) => !!v)
    .map(([k]) => k)
    .join(" ");
};

const applyRuntimeProperty = (
  node: NodeHandle | number,
  name: string,
  value: unknown,
  _prev?: unknown,
): unknown => {
  const id = unwrap(node);

  if (name === "ref") {
    if (typeof value === "function") {
      return untrack(() => (value as (node: NodeHandle | number) => unknown)(node));
    }
    return value;
  }

  if (name === "style") {
    value = styleToString(value);
  } else if (name === "classList") {
    name = "class";
    value = classListToString(value);
  }

  __sol_setProperty(id, name, value);
  return value;
};

// Re-export renderer primitives used by app components.
const renderer = createRenderer<NodeHandle>({
  createElement: (tag) => (globalThis as any).__sol_createElement(tag),
  createTextNode: (text) => (globalThis as any).__sol_createTextNode(text),
  replaceText: (node, text) => __sol_setText(unwrap(node), text),
  setProperty: (node, name, value, prev) =>
    applyRuntimeProperty(node, name, value, prev),
  insertNode: (parent, node, anchor) =>
    __sol_insertNode(unwrap(parent), unwrap(node), unwrapOpt(anchor)),
  isTextNode: (node) => __sol_isTextNode(unwrap(node)),
  removeNode: (parent, node) => __sol_removeNode(unwrap(parent), unwrap(node)),
  getParentNode: (node) => {
    const id = __sol_getParentNode(unwrap(node));
    return id != null ? wrap(id) : null;
  },
  getFirstChild: (node) => {
    const id = __sol_getFirstChild(unwrap(node));
    return id != null ? wrap(id) : null;
  },
  getNextSibling: (node) => {
    const id = __sol_getNextSibling(unwrap(node));
    return id != null ? wrap(id) : null;
  },
});

const render = (code: unknown, root: number | NodeHandle | null) =>
  renderer.render(code, typeof root === "number" ? wrap(root) : root);

const mountDefault = (component: unknown, root: number): void => {
  if (typeof component !== "function") {
    throw new TypeError("The UI entry module must default export a component function");
  }
  render(component, root);
};
(globalThis as any).__sol_mount_default = mountDefault;

// JSX-compatible createElement: handles `createElement(tag, props, ...children)`
// produced by esbuild's `--jsx=transform --jsx-factory=createElement`.
// Single-arg calls (Solid-internal) still work.
//
// Function-valued children/props are wired into reactive effects so writers
// can opt into Solid-style reactivity by wrapping the dynamic expression in
// an arrow function: `<div>{() => state.value}</div>`.
const jsxCreateElement = (
  tag: any,
  props?: Record<string, any> | null,
  ...children: any[]
): NodeHandle => {
  if (typeof tag === "function") {
    return tag(
      Object.assign({}, props || {}, {
        children: children.length <= 1 ? children[0] : children,
      }),
    );
  }
  const node = renderer.createElement(tag);
  const id = unwrap(node);
  if (props && typeof props === "object") {
    for (const key of Object.keys(props)) {
      if (key === "children") continue;
      const value = (props as Record<string, any>)[key];
      // A ref callback receives the host node once when it is created; it is
      // not a reactive getter. Treating it like one can execute it in an
      // effect without an owner and gives Solid an invalid cleanup path.
      if (key === "ref" && typeof value === "function") {
        applyRuntimeProperty(node, key, value);
        continue;
      }
      // Functions whose names start with `on` are event handlers — pass
      // through verbatim. Other functions are reactive value getters.
      if (typeof value === "function" && !/^on[A-Z]/.test(key)) {
        createEffect(
          () => value(),
          (next) => applyRuntimeProperty(id, key, next),
        );
      } else {
        applyRuntimeProperty(id, key, value);
      }
    }
  }
  const appendReactive = (getter: () => unknown): void => {
    // Track every node we inserted for this reactive slot so the next
    // re-run of the effect can remove them before inserting the new value.
    // Children may be element handles, raw IDs, arrays, or strings.
    //
    // Stability optimisation: when both the previous and the current value
    // are a single simple text-like value, mutate the existing text node
    // via __sol_setText instead of remove+create+insert. Keeping the same
    // node ID across re-renders matters because hover and focus state on
    // the Rust side index nodes by id — replacing the node would leave
    // `focused_node_id` pointing at a detached node.
    let prevInsertedIds: number[] = [];
    let prevWasSingleText = false;
    const isSimpleText = (v: unknown): boolean =>
      v != null &&
      v !== false &&
      v !== true &&
      !Array.isArray(v) &&
      typeof v !== "object";

    createEffect(getter, (value) => {
      if (
        prevWasSingleText &&
        prevInsertedIds.length === 1 &&
        isSimpleText(value)
      ) {
        (globalThis as any).__sol_setText(prevInsertedIds[0], String(value));
        return;
      }

      for (const childId of prevInsertedIds) {
        try {
          __sol_removeNode(id, childId);
        } catch (_) {
          // ignore if already detached
        }
      }
      prevInsertedIds = [];
      prevWasSingleText = false;

      const insertOne = (child: any): void => {
        if (child == null || child === false || child === true) return;
        if (Array.isArray(child)) {
          for (const c of child) insertOne(c);
          return;
        }
        let childId: number;
        if (typeof child === "object" && typeof (child as any).__solId === "number") {
          childId = (child as NodeHandle).__solId;
        } else if (typeof child === "number" && Number.isInteger(child)) {
          childId = child;
        } else {
          childId = (globalThis as any).__sol_createTextNode(String(child));
        }
        __sol_insertNode(id, childId, null);
        prevInsertedIds.push(childId);
      };

      insertOne(value);

      if (prevInsertedIds.length === 1 && isSimpleText(value)) {
        prevWasSingleText = true;
      }
    });
  };
  const append = (child: any): void => {
    if (child == null || child === false || child === true) return;
    if (Array.isArray(child)) {
      for (const c of child) append(c);
      return;
    }
    if (typeof child === "object" && typeof (child as any).__solId === "number") {
      __sol_insertNode(id, (child as NodeHandle).__solId, null);
      return;
    }
    if (typeof child === "number" && Number.isInteger(child)) {
      __sol_insertNode(id, child, null);
      return;
    }
    if (typeof child === "function") {
      appendReactive(child as () => unknown);
      return;
    }
    const textId = (globalThis as any).__sol_createTextNode(String(child));
    __sol_insertNode(id, textId, null);
  };
  for (const child of children) append(child);
  return node;
};

export const createComponent = renderer.createComponent;
export const createElement = jsxCreateElement;
export const createTextNode = renderer.createTextNode;
export const effect = renderer.effect;
export const insertNode = renderer.insertNode;
export const insert = renderer.insert;
export const memo = renderer.memo;
export const spread = renderer.spread;
export const setProp = renderer.setProp;
export const mergeProps = renderer.mergeProps;
// The universal compiler always imports its renderer helpers from this module.
export const use = renderer.use;
export { VirtualGrid, VirtualList };
export { Errored, For, Loading, Match, Repeat, Reveal, Show, Switch };
export { createEffect, createMemo, createSignal, createStore, flush, onCleanup, untrack };
export { TreeView, DataGrid } from "./data";
