/** Virtualized Solid collections for Solite's non-DOM renderer.
 *
 * These components use absolute-positioned item wrappers and keep only the
 * viewport range plus overscan mounted. They rely only on Solite NodeHandle
 * methods; there is no browser DOM dependency.
 */
import {
  createComponent,
  createEffect,
  createElement,
  createMemo,
  createSignal,
  flush,
  For,
  insert,
  onCleanup,
  spread,
  untrack,
  type NodeHandle,
} from "./runtime";

export type CollectionKey = string | number;
export type CollectionStyle = string | Record<string, string | number | undefined>;

/** Virtual item metadata exposed to navigation and host integrations. */
export interface VirtualCollectionHandle {
  /** Scroll an item into the mounted range without focusing it. */
  scrollToIndex(index: number, align?: "start" | "center" | "end" | "nearest"): void;
  /** Materialize the item and focus its wrapper. */
  focusIndex(index: number, align?: "start" | "center" | "end" | "nearest"): void;
  scrollToKey(key: CollectionKey, align?: "start" | "center" | "end" | "nearest"): void;
  focusKey(key: CollectionKey, align?: "start" | "center" | "end" | "nearest"): void;
  /** Get the mounted wrapper for an item, if it is currently rendered. */
  getItemNode(index: number): NodeHandle | undefined;
  indexForNode(id: number): number | undefined;
  /** Half-open item range currently rendered by the viewport. */
  getRenderedRange(): { start: number; end: number };
}

export interface VirtualListProps<T> {
  items: readonly T[] | (() => readonly T[]);
  /** Fixed item extent. Omit it to measure variable item heights. */
  itemHeight?: number | ((item: T, index: number) => number);
  /** Initial size estimate for unmeasured variable-height rows. */
  estimatedItemHeight?: number;
  overscan?: number;
  /** Unique and stable keys are recommended when collection order changes. */
  key?: (item: T, index: number) => CollectionKey;
  children: (item: T, index: number) => unknown;
  class?: string;
  style?: CollectionStyle;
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
  /** Optional fixed column count; otherwise columns fit the measured viewport. */
  columns?: number;
  overscan?: number;
  key?: (item: T, index: number) => CollectionKey;
  children: (item: T, index: number) => unknown;
  class?: string;
  style?: CollectionStyle;
  id?: string;
  role?: string;
  tabIndex?: number;
  onVirtualHandle?: (handle: VirtualCollectionHandle) => void;
  onScroll?: (metrics: { scrollLeft: number; scrollTop: number }) => void;
  onKeyDown?: (event: unknown) => void;
  itemProps?: (item: T, index: number) => Record<string, unknown>;
}

interface MeasuredNode extends NodeHandle {
  readonly clientWidth: number;
  readonly clientHeight: number;
  readonly scrollTop: number;
  readonly scrollLeft: number;
  getBoundingClientRect(): { width: number; height: number };
  contains(id: number): boolean;
  scrollTo(x: number, y: number): void;
  observeLayout(callback: () => void): () => void;
  hasInteraction(): boolean;
  focus(): void;
}

type ItemKey = CollectionKey;

export interface VirtualNavigateEvent {
  action: "up" | "down" | "left" | "right" | "next" | "previous" | "submit" | "cancel";
  target: number;
  consume(): void;
}

export class HeightIndex {
  readonly keys: ItemKey[];
  readonly heights: number[];
  readonly measured = new Map<ItemKey, number>();
  private readonly tree: number[];
  private readonly positions: ReadonlyMap<ItemKey, number>;

  constructor(
    keys: readonly ItemKey[],
    estimate: (key: ItemKey, index: number) => number,
    previous?: HeightIndex,
    positions = makeIndex(keys),
  ) {
    this.keys = [...keys];
    this.positions = positions;
    this.heights = keys.map((key, index) => {
      const prior = previous?.measured.get(key);
      const height = prior ?? estimate(key, index);
      if (prior !== undefined) this.measured.set(key, prior);
      return finitePositive(height, "row height");
    });
    this.tree = Array(this.heights.length + 1).fill(0);
    // Each Fenwick bucket forwards its complete sum to its parent once.
    for (let i = 1; i < this.tree.length; i++) {
      this.tree[i] += this.heights[i - 1];
      const parent = i + (i & -i);
      if (parent < this.tree.length) this.tree[parent] += this.tree[i];
    }
  }

  indexOf(key: ItemKey): number | undefined { return this.positions.get(key); }
  heightAt(index: number): number { return this.heights[index] ?? 0; }
  offset(index: number): number {
    let i = Math.max(0, Math.min(this.heights.length, Math.floor(index)));
    let total = 0;
    while (i > 0) { total += this.tree[i]; i -= i & -i; }
    return total;
  }
  get total(): number { return this.offset(this.heights.length); }

  /** Return the item containing a pixel offset in O(log n). */
  indexAt(offset: number): number {
    const count = this.heights.length;
    if (count === 0) return 0;
    const target = Math.max(0, Math.min(this.total - Number.EPSILON, offset));
    let index = 0;
    let sum = 0;
    let bit = 1;
    while ((bit << 1) <= count) bit <<= 1;
    for (; bit !== 0; bit >>= 1) {
      const next = index + bit;
      if (next <= count && sum + this.tree[next] <= target) {
        index = next;
        sum += this.tree[next];
      }
    }
    return Math.min(count - 1, index);
  }

  updateMeasured(key: ItemKey, height: number): number {
    const index = this.positions.get(key);
    if (index === undefined || !Number.isFinite(height) || height <= 0) return 0;
    const next = Math.max(1, height);
    const delta = next - this.heights[index];
    this.heights[index] = next;
    this.measured.set(key, next);
    if (delta !== 0) this.add(index, delta);
    return delta;
  }

  private add(index: number, delta: number): void {
    for (let i = index + 1; i < this.tree.length; i += i & -i) this.tree[i] += delta;
  }
}

const finitePositive = (n: number, name: string): number => {
  if (!Number.isFinite(n) || n <= 0) throw new RangeError(`${name} must be a positive finite number`);
  return n;
};

const normalizedOverscan = (n: number | undefined): number =>
  Math.max(0, Math.floor(Number.isFinite(n) ? n! : 2));

const mergeStyle = (style: CollectionStyle | undefined, required: Record<string, string | number>): CollectionStyle => {
  if (typeof style === "string") {
    const suffix = Object.entries(required).map(([key, value]) => `${key.replace(/[A-Z]/g, m => `-${m.toLowerCase()}`)}:${value}`).join(";");
    return `${style}${style.trim().endsWith(";") || style.trim() === "" ? "" : ";"}${suffix}`;
  }
  return { ...(style || {}), ...required };
};

const readItems = <T>(source: VirtualListProps<T>["items"]): readonly T[] =>
  typeof source === "function" ? (source as () => readonly T[])() : source;

const itemKeys = <T>(items: readonly T[], key: VirtualListProps<T>["key"], previous?: ItemKey[]): ItemKey[] => {
  const keys = items.map((item, index) => key ? key(item, index) : index);
  if (previous && previous.length === keys.length && keys.every((k, i) => k === previous[i])) return previous;
  if (new Set(keys).size !== keys.length) {
    throw new RangeError("Virtual collection keys must be unique");
  }
  return keys;
};

const makeIndex = (keys: readonly ItemKey[]): Map<ItemKey, number> => {
  const out = new Map<ItemKey, number>();
  keys.forEach((key, index) => {
    if (!out.has(key)) out.set(key, index);
  });
  return out;
};

const renderedKeys = (
  keys: readonly ItemKey[],
  indexByKey: ReadonlyMap<ItemKey, number>,
  pinned: ReadonlySet<ItemKey>,
  start: number,
  end: number,
): ItemKey[] => {
  const indices = new Set<number>();
  for (let i = start; i < end; i++) indices.add(i);
  for (const key of pinned) {
    const index = indexByKey.get(key);
    if (index !== undefined) indices.add(index);
  }
  return [...indices].sort((a, b) => a - b).map(index => keys[index]);
};

const alignOffset = (
  current: number,
  viewport: number,
  start: number,
  extent: number,
  align: "start" | "center" | "end" | "nearest",
): number => {
  if (align === "start") return start;
  if (align === "center") return start + extent / 2 - viewport / 2;
  if (align === "end") return start + extent - viewport;
  if (start < current) return start;
  if (start + extent > current + viewport) return start + extent - viewport;
  return current;
};

const itemAttributes = (input: Record<string, unknown> | undefined, onInteraction: () => void): Record<string, unknown> => {
  if (!input) return {};
  const output: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(input)) {
    if (key === "id" || key === "role" || key === "title" || key === "tabIndex" || key.startsWith("aria-") || key.startsWith("data-")) {
      output[key] = value;
    } else if (/^on[A-Z]/.test(key) && typeof value === "function") {
      const interactionEvent = ["onPointerDown", "onPointerMove", "onPointerUp", "onPointerCancel", "onFocus", "onBlur"].includes(key);
      output[key] = (...args: unknown[]) => {
        if (interactionEvent) onInteraction();
        (value as (...args: unknown[]) => void)(...args);
      };
    }
  }
  return output;
};

/** Render a large one-dimensional collection with bounded mounted rows. */
export function VirtualList<T>(props: VirtualListProps<T>): NodeHandle {
  const fixedHeight = typeof props.itemHeight === "number" ? finitePositive(props.itemHeight, "itemHeight") : undefined;
  const defaultEstimate = finitePositive(props.estimatedItemHeight ?? fixedHeight ?? 40, "estimatedItemHeight");
  const overscan = normalizedOverscan(props.overscan);
  const [scrollTop, setScrollTop] = createSignal(0);
  const [viewportHeight, setViewportHeight] = createSignal(0);
  const [heightRevision, setHeightRevision] = createSignal(0);
  const [pinned, setPinned] = createSignal<Set<ItemKey>>(new Set());
  const rowHandles = new Map<ItemKey, MeasuredNode>();
  let viewport: MeasuredNode | undefined;
  let heightIndex = new HeightIndex([], () => defaultEstimate);
  let initialized = false;

  const items = createMemo(() => readItems(props.items));
  let previousKeys: ItemKey[] | undefined;
  const keys = createMemo(() => previousKeys = itemKeys(items(), props.key, previousKeys));
  const indexByKey = createMemo(() => makeIndex(keys()));
  const estimate = (index: number): number => {
    const source = props.itemHeight;
    const value = typeof source === "function" ? source(items()[index], index) : source ?? defaultEstimate;
    return finitePositive(value, "itemHeight");
  };
  createEffect(() => {
    const nextKeys = keys();
    const previous = heightIndex;
    const oldTop = untrack(() => viewport?.scrollTop ?? scrollTop());
    const anchorIndex = previous.keys.length ? previous.indexAt(oldTop) : 0;
    const anchorOffset = previous.keys.length ? oldTop - previous.offset(anchorIndex) : 0;
    const oldAnchorKey = previous.keys[anchorIndex];
    heightIndex = new HeightIndex(nextKeys, (_key, index) => estimate(index), previous, indexByKey());
    if (initialized && oldAnchorKey !== undefined) {
      let anchorKey: ItemKey | undefined = oldAnchorKey;
      let nextAnchorIndex = heightIndex.indexOf(anchorKey);
      if (nextAnchorIndex === undefined) {
        for (let i = anchorIndex + 1; i < previous.keys.length && nextAnchorIndex === undefined; i++) {
          anchorKey = previous.keys[i];
          nextAnchorIndex = heightIndex.indexOf(anchorKey);
        }
        for (let i = anchorIndex - 1; i >= 0 && nextAnchorIndex === undefined; i--) {
          anchorKey = previous.keys[i];
          nextAnchorIndex = heightIndex.indexOf(anchorKey);
        }
      }
      if (anchorKey !== undefined && nextAnchorIndex !== undefined) {
        const offset = Math.min(anchorOffset, Math.max(0, heightIndex.heightAt(nextAnchorIndex) - 0.5));
        const adjusted = Math.max(0, heightIndex.offset(nextAnchorIndex) + offset);
        if (Math.abs(adjusted - oldTop) > 0.5) {
          viewport?.scrollTo(viewport.scrollLeft || 0, adjusted);
          setScrollTop(adjusted);
        }
      }
    }
    initialized = true;
    setHeightRevision(value => value + 1);
    return undefined;
  }, () => {});
  createEffect(() => {
    const validKeys = indexByKey();
    const current = pinned();
    const next = new Set([...current].filter(key => validKeys.has(key)));
    if (next.size !== current.size || [...next].some(key => !current.has(key))) setPinned(next);
    return undefined;
  }, () => {});
  const range = createMemo(() => {
    heightRevision();
    const count = items().length;
    const height = viewportHeight();
    const firstVisible = heightIndex.indexAt(scrollTop());
    const start = Math.max(0, firstVisible - overscan);
    // The fallback makes initial SSR-less/native layout useful before the
    // first measurement callback. Work remains bounded by overscan.
    const lastVisible = heightIndex.indexAt(scrollTop() + (height > 0 ? height : defaultEstimate));
    const end = Math.min(count, Math.max(start, lastVisible + 1 + overscan));
    return { start, end };
  });
  const visibleKeys = createMemo(() => renderedKeys(keys(), indexByKey(), pinned(), range().start, range().end));

  const refreshPinned = (): void => {
    const next = new Set<ItemKey>();
    for (const [key, node] of rowHandles) if (node.hasInteraction()) next.add(key);
    const current = pinned();
    if (next.size !== current.size || [...next].some(key => !current.has(key))) setPinned(next);
  };
  const onInteraction = (): void => refreshPinned();
  const measureRow = (key: ItemKey, node: MeasuredNode): void => {
    if (fixedHeight !== undefined) return;
    const height = node.getBoundingClientRect().height;
    if (height <= 0 || !Number.isFinite(height)) return;
    const oldTop = untrack(() => viewport?.scrollTop ?? scrollTop());
    const anchorIndex = heightIndex.keys.length ? heightIndex.indexAt(oldTop) : 0;
    const rowIndex = heightIndex.indexOf(key);
    const delta = heightIndex.updateMeasured(key, height);
    if (Math.abs(delta) < 0.25) return;
    setHeightRevision(value => value + 1);
    if (rowIndex !== undefined && rowIndex < anchorIndex) {
      const adjusted = Math.max(0, oldTop + delta);
      viewport?.scrollTo(viewport.scrollLeft || 0, adjusted);
      setScrollTop(adjusted);
    }
  };
  const setViewport = (node: NodeHandle): void => {
    viewport = node as MeasuredNode;
    setViewportHeight(viewport.clientHeight || 0);
    setScrollTop(viewport.scrollTop || 0);
    const unobserve = viewport.observeLayout(() => {
      if (!viewport) return;
      setViewportHeight(viewport.clientHeight || 0);
      onScroll();
    });
    onCleanup(unobserve);
  };
  const onScroll = (): void => {
    if (!viewport) return;
    setScrollTop(viewport.scrollTop || 0);
    refreshPinned();
    props.onScroll?.({ scrollLeft: viewport.scrollLeft || 0, scrollTop: viewport.scrollTop || 0 });
  };
  const getIndex = (key: ItemKey): number => indexByKey().get(key) ?? -1;
  const keyAt = (index: number): ItemKey | undefined => keys()[index];
  const itemNodeAt = (index: number): NodeHandle | undefined => {
    const key = keyAt(index);
    return key === undefined ? undefined : rowHandles.get(key);
  };
  const scrollToKey = (key: ItemKey, align: "start" | "center" | "end" | "nearest" = "nearest"): void => {
    const index = indexByKey().get(key);
    if (index !== undefined) scrollToIndex(index, align);
  };
  const scrollToIndex = (index: number, align: "start" | "center" | "end" | "nearest" = "nearest"): void => {
    if (!Number.isFinite(index)) return;
    if (items().length === 0) return;
    const bounded = Math.max(0, Math.min(items().length - 1, Math.floor(index)));
    if (bounded < 0 || !viewport) return;
    const next = Math.max(0, alignOffset(viewport.scrollTop || 0, viewport.clientHeight || 0, heightIndex.offset(bounded), heightIndex.heightAt(bounded), align));
    viewport.scrollTo(viewport.scrollLeft || 0, next);
    setScrollTop(next);
  };
  const focusIndex = (index: number, align: "start" | "center" | "end" | "nearest" = "nearest"): void => {
    scrollToIndex(index, align);
    flush();
    (itemNodeAt(index) as MeasuredNode | undefined)?.focus();
  };
  const handle: VirtualCollectionHandle = {
    scrollToIndex,
    focusIndex,
    scrollToKey,
    focusKey(key, align = "nearest") { const index = indexByKey().get(key); if (index !== undefined) focusIndex(index, align); },
    indexForNode(id) {
      for (const [key,node] of rowHandles) if (node.contains(id)) return indexByKey().get(key);
    },
    getItemNode: itemNodeAt,
    getRenderedRange: () => range(),
  };
  props.onVirtualHandle?.(handle);

  const onNavigate = (event: VirtualNavigateEvent): void => {
    const current = handle.indexForNode(event.target);
    if (current === undefined) {
      if (event.target === viewport?.__solId && items().length && (event.action === "down" || event.action === "next" || event.action === "submit")) {
        focusIndex(range().start); event.consume();
      }
      return;
    }
    const delta = event.action === "down" || event.action === "next" ? 1
      : event.action === "up" || event.action === "previous" ? -1 : 0;
    if (delta === 0) return;
    const next = current + delta;
    if (next < 0 || next >= items().length) return;
    focusIndex(next);
    event.consume();
  };

  const content = createElement("div", {
    style: () => { heightRevision(); return { position: "relative", height: `${heightIndex.total}px`, minWidth: "100%" }; },
  });
  insert(content, createComponent(For as unknown as (props: { each: readonly ItemKey[]; children: (key: ItemKey) => NodeHandle }) => NodeHandle, {
    get each() { return visibleKeys(); },
    children: (key: ItemKey) => {
      const index = () => getIndex(key);
      const top = () => { heightRevision(); return heightIndex.offset(Math.max(0, index())); };
      let unobserve = (): void => {};
      const row = createElement("div", {
        "data-solite-virtual-item": "true",
        tabIndex: -1,
        ref: (node: NodeHandle) => {
          const measured = node as MeasuredNode;
          rowHandles.set(key, measured);
          unobserve();
          if (fixedHeight === undefined) unobserve = measured.observeLayout(() => measureRow(key, measured));
          measureRow(key, measured);
          onInteraction();
        },
        style: () => {
          return { position: "absolute", top: `${top()}px`, left: "0", right: "0",
            height: fixedHeight === undefined ? undefined : `${fixedHeight}px`, boxSizing: "border-box" };
        },
        onPointerDown: onInteraction,
        onPointerMove: onInteraction,
        onPointerUp: onInteraction,
        onPointerCancel: onInteraction,
        onFocus: onInteraction,
        onBlur: onInteraction,
      }, () => {
        const i = index();
        return i >= 0 ? props.children(items()[i], i) : null;
      });
      spread(row, () => {
        const i = index();
        return i >= 0 ? itemAttributes(props.itemProps?.(items()[i], i), onInteraction) : {};
      }, true);
      onCleanup(() => {
        unobserve();
        rowHandles.delete(key);
        onInteraction();
      });
      return row;
    },
  }));

  return createElement("div", {
    id: props.id,
    class: props.class,
    role: props.role,
    tabIndex: props.tabIndex ?? 0,
    ref: setViewport,
    onScroll,
    onNavigate,
    onKeyDown: props.onKeyDown,
    onFocus: onInteraction,
    onBlur: onInteraction,
    style: () => mergeStyle(props.style, { position: "relative", overflow: "auto", display: "block" }),
  }, content);
}

/** Render a two-dimensional collection with fixed-size cells and row overscan. */
export function VirtualGrid<T>(props: VirtualGridProps<T>): NodeHandle {
  const cellWidth = finitePositive(props.cellWidth, "cellWidth");
  const cellHeight = finitePositive(props.cellHeight, "cellHeight");
  const gap = Math.max(0, Number.isFinite(props.gap) ? props.gap! : 0);
  const overscan = normalizedOverscan(props.overscan);
  const [scrollTop, setScrollTop] = createSignal(0);
  const [viewportHeight, setViewportHeight] = createSignal(0);
  const [viewportWidth, setViewportWidth] = createSignal(0);
  const [pinned, setPinned] = createSignal<Set<ItemKey>>(new Set());
  const cellHandles = new Map<ItemKey, MeasuredNode>();
  let viewport: MeasuredNode | undefined;

  const items = createMemo(() => readItems(props.items));
  let previousKeys: ItemKey[] | undefined;
  const keys = createMemo(() => previousKeys = itemKeys(items(), props.key, previousKeys));
  const indexByKey = createMemo(() => makeIndex(keys()));
  createEffect(() => {
    const validKeys = indexByKey();
    const current = pinned();
    const next = new Set([...current].filter(key => validKeys.has(key)));
    if (next.size !== current.size || [...next].some(key => !current.has(key))) setPinned(next);
    return undefined;
  }, () => {});
  const columns = createMemo(() => Math.max(1, Math.floor(props.columns && props.columns > 0
    ? props.columns
    : ((viewportWidth() || cellWidth) + gap) / (cellWidth + gap))));
  const rowHeight = cellHeight + gap;
  let previousColumns: number | undefined;
  createEffect(() => {
    const nextColumns = columns();
    if (previousColumns !== undefined && previousColumns !== nextColumns) {
      const oldTop = untrack(() => viewport?.scrollTop ?? scrollTop());
      const oldRow = Math.floor(oldTop / rowHeight);
      const anchorIndex = oldRow * previousColumns;
      const offset = oldTop - oldRow * rowHeight;
      const nextTop = Math.max(0, Math.floor(anchorIndex / nextColumns) * rowHeight + Math.min(offset, cellHeight));
      viewport?.scrollTo(viewport.scrollLeft || 0, nextTop);
      setScrollTop(nextTop);
    }
    previousColumns = nextColumns;
    return undefined;
  }, () => {});
  const totalRows = createMemo(() => Math.ceil(items().length / columns()));
  const range = createMemo(() => {
    const startRow = Math.min(totalRows(), Math.max(0, Math.floor(scrollTop() / rowHeight) - overscan));
    const visibleRows = viewportHeight() > 0 ? Math.ceil(viewportHeight() / rowHeight) : 1;
    const endRow = Math.min(totalRows(), Math.max(startRow, Math.ceil(scrollTop() / rowHeight) + visibleRows + overscan));
    return { start: startRow * columns(), end: Math.min(items().length, endRow * columns()) };
  });
  const visibleKeys = createMemo(() => renderedKeys(keys(), indexByKey(), pinned(), range().start, range().end));
  const refreshPinned = (): void => {
    const next = new Set<ItemKey>();
    for (const [key, node] of cellHandles) if (node.hasInteraction()) next.add(key);
    const current = pinned();
    if (next.size !== current.size || [...next].some(key => !current.has(key))) setPinned(next);
  };
  const onInteraction = (): void => refreshPinned();
  const setViewport = (node: NodeHandle): void => {
    viewport = node as MeasuredNode;
    setViewportHeight(viewport.clientHeight || 0);
    setViewportWidth(viewport.clientWidth || 0);
    setScrollTop(viewport.scrollTop || 0);
    const unobserve = viewport.observeLayout(() => {
      if (!viewport) return;
      setViewportHeight(viewport.clientHeight || 0);
      setViewportWidth(viewport.clientWidth || 0);
      onScroll();
    });
    onCleanup(unobserve);
  };
  const onScroll = (): void => {
    if (!viewport) return;
    setScrollTop(viewport.scrollTop || 0);
    setViewportWidth(viewport.clientWidth || 0);
    refreshPinned();
    props.onScroll?.({ scrollLeft: viewport.scrollLeft || 0, scrollTop: viewport.scrollTop || 0 });
  };
  const getIndex = (key: ItemKey): number => indexByKey().get(key) ?? -1;
  const keyAt = (index: number): ItemKey | undefined => keys()[index];
  const itemNodeAt = (index: number): NodeHandle | undefined => {
    const key = keyAt(index);
    return key === undefined ? undefined : cellHandles.get(key);
  };
  const scrollToIndex = (index: number, align: "start" | "center" | "end" | "nearest" = "nearest"): void => {
    if (!Number.isFinite(index)) return;
    if (items().length === 0) return;
    const bounded = Math.max(0, Math.min(items().length - 1, Math.floor(index)));
    if (bounded < 0 || !viewport) return;
    const row = Math.floor(bounded / columns());
    const next = Math.max(0, alignOffset(viewport.scrollTop || 0, viewport.clientHeight || 0, row * rowHeight, cellHeight, align));
    viewport.scrollTo(viewport.scrollLeft || 0, next);
    setScrollTop(next);
  };
  const scrollToKey = (key: ItemKey, align: "start" | "center" | "end" | "nearest" = "nearest"): void => {
    const index = indexByKey().get(key);
    if (index !== undefined) scrollToIndex(index, align);
  };
  const focusIndex = (index: number, align: "start" | "center" | "end" | "nearest" = "nearest"): void => {
    scrollToIndex(index, align);
    flush();
    (itemNodeAt(index) as MeasuredNode | undefined)?.focus();
  };
  const handle: VirtualCollectionHandle = {
    scrollToIndex, focusIndex, scrollToKey,
    focusKey(key, align = "nearest") { const index = indexByKey().get(key); if (index !== undefined) focusIndex(index, align); },
    indexForNode(id) {
      for (const [key,node] of cellHandles) if (node.contains(id)) return indexByKey().get(key);
    },
    getItemNode: itemNodeAt,
    getRenderedRange: () => range(),
  };
  props.onVirtualHandle?.(handle);
  const onNavigate = (event: VirtualNavigateEvent): void => {
    const current = handle.indexForNode(event.target);
    if (current === undefined) {
      if (event.target === viewport?.__solId && items().length && (event.action === "down" || event.action === "next" || event.action === "submit")) {
        focusIndex(range().start); event.consume();
      }
      return;
    }
    const delta = event.action === "right" || event.action === "next" ? 1
      : event.action === "left" || event.action === "previous" ? -1
      : event.action === "down" ? columns()
      : event.action === "up" ? -columns() : 0;
    if (delta === 0) return;
    const next = current + delta;
    if (next < 0 || next >= items().length) return;
    focusIndex(next);
    event.consume();
  };

  const content = createElement("div", {
    style: () => ({
      position: "relative",
      width: `${columns() * cellWidth + Math.max(0, columns() - 1) * gap}px`,
      height: `${totalRows() * rowHeight - (totalRows() > 0 ? gap : 0)}px`,
    }),
  });
  insert(content, createComponent(For as unknown as (props: { each: readonly ItemKey[]; children: (key: ItemKey) => NodeHandle }) => NodeHandle, {
    get each() { return visibleKeys(); },
    children: (key: ItemKey) => {
      const index = () => getIndex(key);
      const position = () => {
        const i = Math.max(0, index());
        return { left: (i % columns()) * (cellWidth + gap), top: Math.floor(i / columns()) * rowHeight };
      };
      const cell = createElement("div", {
        "data-solite-virtual-item": "true",
        tabIndex: -1,
        ref: (node: NodeHandle) => { cellHandles.set(key, node as MeasuredNode); onInteraction(); },
        style: () => {
          const p = position();
          return { position: "absolute", left: `${p.left}px`, top: `${p.top}px`, width: `${cellWidth}px`, height: `${cellHeight}px`, boxSizing: "border-box" };
        },
        onPointerDown: onInteraction,
        onPointerMove: onInteraction,
        onPointerUp: onInteraction,
        onPointerCancel: onInteraction,
        onFocus: onInteraction,
        onBlur: onInteraction,
      }, () => {
        const i = index();
        return i >= 0 ? props.children(items()[i], i) : null;
      });
      spread(cell, () => {
        const i = index();
        return i >= 0 ? itemAttributes(props.itemProps?.(items()[i], i), onInteraction) : {};
      }, true);
      onCleanup(() => { cellHandles.delete(key); onInteraction(); });
      return cell;
    },
  }));

  return createElement("div", {
    id: props.id,
    class: props.class,
    role: props.role,
    tabIndex: props.tabIndex ?? 0,
    ref: setViewport,
    onScroll,
    onNavigate,
    onKeyDown: props.onKeyDown,
    onFocus: onInteraction,
    onBlur: onInteraction,
    style: () => mergeStyle(props.style, { position: "relative", overflow: "auto", display: "block" }),
  }, content);
}
