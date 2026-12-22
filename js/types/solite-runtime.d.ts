export {};

type Accessor<T> = () => T;
type DistributeOverride<T, F> = T extends undefined ? F : T;
type Signal<T> = [Accessor<T>, Setter<T>];
type Setter<in out T> = {
  <U extends T>(...args: undefined extends T ? [] : [value: Exclude<U, Function> | ((prev: T) => U)]): undefined extends T ? undefined : U;
  <U extends T>(value: (prev: T) => U): U;
  <U extends T>(value: Exclude<U, Function>): U;
  <U extends T>(value: Exclude<U, Function> | ((prev: T) => U)): U;
};
type Component<P = {}> = (props: P) => JSX.Element;
type BaseOptions = {
  name?: string;
};
interface EffectOptions extends BaseOptions {}
interface MemoOptions<T> extends EffectOptions {
  equals?: false | ((prev: T, next: T) => boolean);
}
type SignalOptions<T> = MemoOptions<T> & {
  internal?: boolean;
};
interface EffectRunner {
  <T>(compute: (prev?: T) => T, apply: (value: T, prev?: T) => void, options?: EffectOptions): void;
}
interface MemoRunner {
  <T>(fn: (prev?: T) => T, options?: MemoOptions<T>): Accessor<T>;
}
interface RuntimeRenderer<NodeType> {
  effect<T>(fn: (prev?: T) => T, effect: (value: T, prev?: T) => void): void;
  memo<T>(fn: () => T, equal: boolean): () => T;
  createComponent<T>(Comp: (props: T) => NodeType, props: T): NodeType;
  createElement(tag: string): NodeType;
  createTextNode(value: string): NodeType;
  insertNode(parent: NodeType, node: NodeType, anchor?: NodeType): void;
  insert<T>(parent: any, accessor: (() => T) | T, marker?: any | null, initial?: any): NodeType;
  spread<T>(node: any, accessor: (() => T) | T, skipChildren?: boolean): void;
  setProp<T>(node: NodeType, name: string, value: T, prev?: T): T;
  mergeProps(...sources: unknown[]): unknown;
  use<A, T>(fn: (element: NodeType, arg: A) => T, element: NodeType, arg: A): T;
}
type MergeOverride<T, U> = T extends any ? U extends any ? {
  [K in keyof T]: K extends keyof U ? DistributeOverride<U[K], T[K]> : T[K];
} & {
  [K in keyof U]: K extends keyof T ? DistributeOverride<U[K], T[K]> : U[K];
} : T & U : T & U;
type MergePropsList<T, Curr = {}> = T extends [
  infer Next | (() => infer Next),
  ...infer Rest
] ? MergePropsList<Rest, MergeOverride<Curr, Next>> : T extends [...infer Rest, infer Next | (() => infer Next)] ? MergePropsList<Rest, MergeOverride<Curr, Next>> : T extends [] ? Curr : T extends (infer I | (() => infer I))[] ? MergeOverrideSpread<Curr, I> : Curr;
type MergeOverrideSpread<T, U> = T extends any ? {
  [P in keyof ({
    [K in keyof T]: any;
  } & {
    [K in keyof U]?: any;
  } & {
    [K in U extends any ? keyof U : keyof U]?: any;
  })]: P extends keyof T
    ? Exclude<U extends any ? U[P & keyof U] : never, undefined> | T[P]
    : U extends any ? U[P & keyof U] : never;
} : T;
type MergeProps<T extends unknown[]> = Simplify<MergePropsList<T>>;
type Simplify<T> = T extends any ? {
  [K in keyof T]: T[K];
} : T;

type RuntimeRendererNode = RuntimeRenderer<NodeHandle>;

type SoliteSyncSource = "rust" | "js";
interface SoliteSynced {
  get<T = unknown>(name: string): T | undefined;
  set(name: string, value: unknown): void;
  onChange<T = unknown>(
    name: string,
    listener: (value: T, source: SoliteSyncSource) => void,
  ): () => void;
}

declare global {
  var synced: SoliteSynced;
  var state: Record<string, unknown>;
  var sendEvent: (type: string, payloadJson: string) => void;
  var __SOL_ROOT__: number;

  interface SoliteBounds {
    readonly x: number; readonly y: number;
    readonly left: number; readonly top: number;
    readonly right: number; readonly bottom: number;
    readonly width: number; readonly height: number;
  }

  interface SolitePointerEvent {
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

  interface SoliteInputEvent {
    readonly type: "input";
    readonly target: number;
    readonly currentTarget: number;
    readonly value: string;
    readonly checked: boolean;
    /** Unicode scalar offsets. Rust host text events use UTF-8 byte offsets. */
    readonly selectionStart: number;
    readonly selectionEnd: number;
  }

  interface SoliteRuntimeEvent {
    type: string;
    detail: unknown;
    payload: unknown;
    defaultPrevented: boolean;
    preventDefault: () => void;
  }

  interface Window {
    __sol_createElement: (tag: string) => NodeHandle;
    __sol_createTextNode: (text: string) => NodeHandle;
    __sol_setProperty: (
      node: NodeHandle | number,
      key: string,
      value: unknown,
    ) => void;
    __sol_insertNode: (
      parent: NodeHandle | number,
      node: NodeHandle | number,
      anchor: NodeHandle | number | null,
    ) => void;
    __sol_removeNode: (
      parent: NodeHandle | number,
      node: NodeHandle | number,
    ) => void;
    __sol_setText: (node: NodeHandle | number, value: string) => void;
    __sol_isTextNode: (node: NodeHandle | number) => boolean;
    __sol_getFirstChild: (node: NodeHandle | number) => number | null;
    __sol_getNextSibling: (node: NodeHandle | number) => number | null;
    __sol_getParentNode: (node: NodeHandle | number) => number | null;
    __sol_measure: (node: number) => readonly number[];
    __sol_scroll_to: (node: number, x: number, y: number) => boolean;
    __sol_scroll_into_view: (node: number) => boolean;
    __sol_forgetHandles: (nodes: number[]) => void;
    __sol_state_set: (path: string, valueJson: string) => void;
    __sol_state: { __init: (snapshot: unknown) => void };
    __sol_apply_state_patch?: (path: string, valueJson: string) => void;
    __sol_addEventListener: (
      type: string,
      listener: (event: SoliteRuntimeEvent) => void,
    ) => void;
    __sol_removeEventListener: (
      type: string,
      listener: (event: SoliteRuntimeEvent) => void,
    ) => void;
    __sol_dispatch_runtime_event: (type: string, payloadJson: string) => number;
    __sol_last_runtime_event_error: string;
  }
}

interface NodeHandle {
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

export interface VirtualCollectionHandle {
  scrollToIndex(index: number, align?: "start" | "center" | "end" | "nearest"): void;
  focusIndex(index: number, align?: "start" | "center" | "end" | "nearest"): void;
  scrollToKey(key: string | number, align?: "start" | "center" | "end" | "nearest"): void;
  focusKey(key: string | number, align?: "start" | "center" | "end" | "nearest"): void;
  getItemNode(index: number): NodeHandle | undefined;
  indexForNode(id: number): number | undefined;
  getRenderedRange(): { start: number; end: number };
}

export interface VirtualListProps<T> {
  items: readonly T[] | (() => readonly T[]);
  itemHeight?: number | ((item: T, index: number) => number);
  estimatedItemHeight?: number;
  overscan?: number;
  key?: (item: T, index: number) => string | number;
  children: (item: T, index: number) => unknown;
  class?: string;
  style?: string | Record<string, string | number | undefined>;
  id?: string;
  role?: string;
  tabIndex?: number;
  onVirtualHandle?: (handle: VirtualCollectionHandle) => void;
  onScroll?: (metrics: { scrollLeft: number; scrollTop: number }) => void;
  onKeyDown?: (event: unknown) => void;
  itemProps?: (item: T, index: number) => Record<string, unknown>;
}

export interface VirtualGridProps<T> {
  items: readonly T[] | (() => readonly T[]);
  cellWidth: number;
  cellHeight: number;
  gap?: number;
  columns?: number;
  overscan?: number;
  key?: (item: T, index: number) => string | number;
  children: (item: T, index: number) => unknown;
  class?: string;
  style?: string | Record<string, string | number | undefined>;
  id?: string;
  role?: string;
  tabIndex?: number;
  onVirtualHandle?: (handle: VirtualCollectionHandle) => void;
  onScroll?: (metrics: { scrollLeft: number; scrollTop: number }) => void;
  onKeyDown?: (event: unknown) => void;
  itemProps?: (item: T, index: number) => Record<string, unknown>;
}

export type DataKey = string | number;
type DataSource<T> = readonly T[] | (() => readonly T[]);
type DataAccessor<T> = T | (() => T);
type DataStyle = string | Record<string, string | number | undefined>;
type KeyReader<T> = (item: T) => DataKey;
export interface TreeViewProps<T> {
  items: DataSource<T>;
  getKey: KeyReader<T>;
  getChildren?: (item: T) => readonly T[] | undefined;
  hasChildren?: (item: T) => boolean;
  /** Optional async loader, called once when a branch is first expanded. */
  loadChildren?: (item: T) => Promise<readonly T[]>;
  label?: (item: T) => unknown;
  renderItem?: (item: T, context: { key: DataKey; depth: number; expanded: boolean; selected: boolean }) => unknown;
  expandedKeys?: DataAccessor<readonly DataKey[]>;
  defaultExpandedKeys?: readonly DataKey[];
  onExpandedChange?: (keys: readonly DataKey[]) => void;
  selectedKeys?: DataAccessor<readonly DataKey[]>;
  defaultSelectedKeys?: readonly DataKey[];
  multiple?: boolean;
  onSelectionChange?: (keys: readonly DataKey[], item: T) => void;
  rowHeight?: number;
  overscan?: number;
  class?: string;
  style?: DataStyle;
  id?: string;
  "aria-label"?: string;
  onLoadError?: (item: T, error: unknown) => void;
}
export interface DataGridColumn<T> {
  key: string;
  title: string;
  width?: number;
  minWidth?: number;
  maxWidth?: number;
  sortable?: boolean;
  value?: (row: T) => unknown;
  render?: (row: T, rowIndex: number) => unknown;
  compare?: (a: T, b: T) => number;
  filterable?: boolean;
  /** Cell content owns interaction; clicks inside it do not select the row. */
  interactive?: boolean;
}
export interface DataGridSort {
  key: string;
  direction: "asc" | "desc";
}
export interface DataGridProps<T> {
  rows: DataSource<T>;
  rowKey: (row: T, index: number) => DataKey;
  columns: DataAccessor<readonly DataGridColumn<T>[]>;
  rowHeight?: number;
  headerHeight?: number;
  overscan?: number;
  sort?: DataAccessor<DataGridSort | null>;
  defaultSort?: DataGridSort | null;
  onSortChange?: (sort: DataGridSort | null) => void;
  filterText?: DataAccessor<string>;
  defaultFilterText?: string;
  onFilterTextChange?: (text: string) => void;
  filterable?: boolean;
  filterPlaceholder?: string;
  filterRow?: (row: T, query: string) => boolean;
  selectedKeys?: DataAccessor<readonly DataKey[]>;
  defaultSelectedKeys?: readonly DataKey[];
  multiple?: boolean;
  onSelectionChange?: (keys: readonly DataKey[], row: T) => void;
  /** Replace a row's default cells while preserving virtual row semantics. */
  renderRow?: (row: T, context: { index: number; selected: boolean; cells: readonly unknown[] }) => unknown;
  onColumnResize?: (key: string, width: number) => void;
  class?: string;
  style?: DataStyle;
  id?: string;
  "aria-label"?: string;
}

declare module "solite-runtime" {
  export interface KeyboardFrame {
    readonly occlusion: Readonly<{ x: number; y: number; width: number; height: number }> | null;
    readonly visible: boolean;
    readonly docked: boolean;
    readonly phase: "idle" | "opening" | "closing" | "interactive";
    readonly transition: number;
    readonly capabilities: Readonly<{ nativeAccessory: boolean; overlayAboveKeyboard: boolean; interactiveDismissal: boolean }>;
  }
  export function useKeyboard(): Accessor<KeyboardFrame>;
  export function keyboardStyle(mode: "resize" | "padding" | "sticky", offset?: number): Record<string, string>;
  export function bindKeyboardChat(scrollport: NodeHandle, options?: {
    lift?: "always" | "whenAtEnd" | "never"; inverted?: boolean;
  }): {
    onScroll(): void;
    onPointerDown(event: { pointerId: number }): void;
    onPointerUp(event: { pointerId: number }): void;
    onPointerCancel(event: { pointerId: number }): void;
    dispose(): void;
  };

  export type { DataKey, TreeViewProps, DataGridColumn, DataGridSort, DataGridProps };
  export function TreeView<T>(props: TreeViewProps<T>): JSX.Element;
  export function DataGrid<T>(props: DataGridProps<T>): JSX.Element;

  export const synced: SoliteSynced;
  export interface ForProps<T> {
    each?: readonly T[] | T[] | false | null;
    children: (item: T, index: Accessor<number>) => JSX.Element;
    fallback?: JSX.Element;
  }
  export const For: {
    <T>(props: ForProps<T>): JSX.Element;
    <T>(props: ForProps<T> & { keyed: false; children: (item: Accessor<T>, index: number) => JSX.Element }): JSX.Element;
  };
  export const Errored: (props: any) => JSX.Element;
  export const Loading: (props: any) => JSX.Element;
  export const Match: (props: any) => JSX.Element;
  export const Repeat: (props: any) => JSX.Element;
  export const Reveal: (props: any) => JSX.Element;
  export const Show: (props: any) => JSX.Element;
  export const Switch: (props: any) => JSX.Element;
  export type { VirtualCollectionHandle, VirtualListProps, VirtualGridProps };
  export function VirtualList<T>(props: VirtualListProps<T>): JSX.Element;
  export function VirtualGrid<T>(props: VirtualGridProps<T>): JSX.Element;

  export type Node = NodeHandle;

  export function createElement(
    tag: string,
    props?: Record<string, unknown> | null,
    ...children: readonly unknown[]
  ): Node;
  export function createElement<P extends Record<string, unknown>>(
    tag: (props: P) => Node,
    props: P,
    ...children: readonly unknown[]
  ): Node;

  export function createTextNode(text: string): NodeHandle;
  export function createComponent<T>(
    component: Component<T>,
    props: T,
  ): Node;

  export const createEffect: EffectRunner;
  export const createMemo: MemoRunner;
  export const createSignal: {
    <T>(): Signal<T | undefined>;
    <T>(value: T, options?: SignalOptions<T>): Signal<T>;
  };
  export const createStore: <T extends object>(initial: T) => [T, (update: (draft: T) => void) => void];
  export const flush: () => void;
  export const onCleanup: <T extends () => any>(fn: T) => T;
  export const untrack: <T>(fn: Accessor<T>) => T;

  export const spread: RuntimeRendererNode["spread"];
  export const effect: RuntimeRendererNode["effect"];
  export const insert: RuntimeRendererNode["insert"];
  export const insertNode: RuntimeRendererNode["insertNode"];
  export const memo: RuntimeRendererNode["memo"];
  export const use: RuntimeRendererNode["use"];
  export const mergeProps: <T extends unknown[]>(...sources: T) => MergeProps<T>;
  export const setProp: RuntimeRendererNode["setProp"];
}

declare module "solid-js" {
  export {
    createEffect,
    createMemo,
    createSignal,
    createStore,
    Errored,
    flush,
    For,
    Loading,
    Match,
    onCleanup,
    Repeat,
    Reveal,
    Show,
    Switch,
    untrack,
  } from "solite-runtime";
}

type PointerHandlerName =
  | "PointerDown" | "PointerMove" | "PointerUp" | "PointerCancel"
  | "PointerEnter" | "PointerLeave" | "PointerOver" | "PointerOut"
  | "GotPointerCapture" | "LostPointerCapture";
type EditorHandlers = {
  onNavigate?: (event: {
    readonly target: number;
    readonly action: "up" | "down" | "left" | "right" | "next" | "previous" | "submit" | "cancel";
    consume(): void;
  }) => void;
  onInput?: (event: SoliteInputEvent) => void;
  onSubmit?: (event: { target: number; currentTarget: number }) => void;
  defaultValue?: string | number;
  maxLength?: number;
  maxlength?: number;
  readOnly?: boolean;
  readonly?: boolean;
  rows?: number;
};

type PointerHandlers = {
  [K in `on${PointerHandlerName}${"" | "Capture"}`]?: (event: SolitePointerEvent) => void;
};

declare global {
  namespace JSX {
    interface Element {
      __elementType?: unknown;
    }
    interface ElementChildrenAttribute { children: {}; }
    interface IntrinsicElements {
      [tag: string]: PointerHandlers & EditorHandlers & Record<string, unknown>;
    }
  }
}
