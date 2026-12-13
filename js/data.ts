/** Virtualized hierarchical and tabular data components for Solite. */
import {
  createComponent,
  createElement,
  createEffect,
  createMemo,
  createSignal,
  flush,
  type NodeHandle,
} from "./runtime";
import { VirtualList, type VirtualCollectionHandle, type VirtualNavigateEvent } from "./collections";

export type DataKey = string | number;
export type DataSource<T> = readonly T[] | (() => readonly T[]);
export type Accessor<T> = T | (() => T);
export type DataStyle = string | Record<string, string | number | undefined>;

type KeyReader<T> = (item: T) => DataKey;
const read = <T,>(value: Accessor<T>): T =>
  typeof value === "function" ? (value as () => T)() : value;
const el = (tag: string, props?: Record<string, unknown> | null, ...children: unknown[]): NodeHandle =>
  createElement(tag, props, ...children);
const stop = (event: any): void => {
  event?.stopPropagation?.();
};
const keyToken = (key: DataKey): string => `${typeof key}:${String(key)}`;
const isInteractiveDescendant = (event: any): boolean => {
  let node = Number(event?.target);
  const boundary = Number(event?.currentTarget?.__solId ?? event?.currentTarget);
  const getAttr = (globalThis as any).__sol_getAttr as ((id: number, name: string) => string | null) | undefined;
  const getParent = (globalThis as any).__sol_getParentNode as ((id: number) => number | null) | undefined;
  if (!Number.isFinite(node) || !getAttr || !getParent) return false;
  while (node && node !== boundary) {
    const role = (getAttr(node, "role") ?? "").toLowerCase();
    if ((globalThis as any).__sol_isControl(node) || getAttr(node, "href") != null ||
        getAttr(node, "contenteditable") === "true" ||
        ["button", "checkbox", "combobox", "link", "option", "radio", "slider", "spinbutton", "switch", "textbox"].includes(role)) return true;
    node = getParent(node) ?? 0;
  }
  return false;
};
const setWith = <T,>(previous: ReadonlySet<T>, value: T, enabled: boolean): Set<T> => {
  const next = new Set(previous);
  if (enabled) next.add(value);
  else next.delete(value);
  return next;
};

export interface TreeViewProps<T> {
  items: DataSource<T>;
  getKey: KeyReader<T>;
  getChildren?: (item: T) => readonly T[] | undefined;
  hasChildren?: (item: T) => boolean;
  /** Optional async loader, called once when a branch is first expanded. */
  loadChildren?: (item: T) => Promise<readonly T[]>;
  label?: (item: T) => unknown;
  renderItem?: (item: T, context: { key: DataKey; depth: number; expanded: boolean; selected: boolean }) => unknown;
  expandedKeys?: Accessor<readonly DataKey[]>;
  defaultExpandedKeys?: readonly DataKey[];
  onExpandedChange?: (keys: readonly DataKey[]) => void;
  selectedKeys?: Accessor<readonly DataKey[]>;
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

interface TreeRow<T> {
  item: T;
  key: DataKey;
  depth: number;
  expanded: boolean;
  branch: boolean;
  busy: boolean;
  position: number;
  setSize: number;
}

/**
 * A virtualized ARIA tree. Expanded nodes are flattened by stable key, so
 * selection and expansion survive filtering/reordering and lazy children are
 * requested only on the first expansion.
 */
export function TreeView<T>(props: TreeViewProps<T>): NodeHandle {
  const getChildren = props.getChildren ?? ((item: T) => (item as any)?.children as readonly T[] | undefined);
  const [internalExpanded, setInternalExpanded] = createSignal<Set<DataKey>>(
    new Set(props.defaultExpandedKeys ?? []),
  );
  const [internalSelected, setInternalSelected] = createSignal<Set<DataKey>>(
    new Set(props.defaultSelectedKeys ?? []),
  );
  const [lazyChildren, setLazyChildren] = createSignal<Map<DataKey, readonly T[]>>(new Map());
  const [loadedKeys, setLoadedKeys] = createSignal<Set<DataKey>>(new Set());
  const [loadingKeys, setLoadingKeys] = createSignal<Set<DataKey>>(new Set());
  const [loadErrors, setLoadErrors] = createSignal<Map<DataKey, unknown>>(new Map());
  let virtual: VirtualCollectionHandle | undefined;
  let focusedKey: DataKey | undefined;

  const expanded = (): ReadonlySet<DataKey> => props.expandedKeys
    ? new Set(read(props.expandedKeys))
    : internalExpanded();
  const selected = (): ReadonlySet<DataKey> => props.selectedKeys
    ? new Set(read(props.selectedKeys))
    : internalSelected();
  const childrenFor = (item: T, key: DataKey): readonly T[] =>
    lazyChildren().get(key) ?? getChildren(item) ?? [];
  const isBranch = (item: T, key: DataKey): boolean =>
    childrenFor(item, key).length > 0 || (props.hasChildren ? props.hasChildren(item) : !!props.loadChildren && !loadedKeys().has(key));

  const rows = createMemo<readonly TreeRow<T>[]>(() => {
    const output: TreeRow<T>[] = [];
    const seen = new Set<DataKey>();
    const visit = (items: readonly T[], depth: number): void => {
      for (let position = 0; position < items.length; position++) {
        const item = items[position];
        const key = props.getKey(item);
        // Malformed cyclic data should not freeze rendering or recurse forever.
        if (seen.has(key)) continue;
        seen.add(key);
        const isExpanded = expanded().has(key);
        const children = childrenFor(item, key);
        output.push({ item, key, depth, expanded: isExpanded, branch: isBranch(item, key), busy: loadingKeys().has(key), position: position + 1, setSize: items.length });
        if (isExpanded && children.length) visit(children, depth + 1);
      }
    };
    visit(read(props.items), 0);
    return output;
  });

  const publishExpanded = (key: DataKey, value: boolean): void => {
    const next = setWith(expanded(), key, value);
    if (!props.expandedKeys) setInternalExpanded(next);
    props.onExpandedChange?.([...next]);
  };
  const select = (row: TreeRow<T>, additive: boolean): void => {
    const old = selected();
    const next = props.multiple && additive
      ? setWith(old, row.key, !old.has(row.key))
      : new Set([row.key]);
    if (!props.selectedKeys) setInternalSelected(next);
    props.onSelectionChange?.([...next], row.item);
  };
  const expand = (row: TreeRow<T>): void => {
    if (!row.branch || row.expanded || loadingKeys().has(row.key)) return;
    if (!props.loadChildren || loadedKeys().has(row.key) || childrenFor(row.item, row.key).length) {
      publishExpanded(row.key, true);
      return;
    }
    setLoadingKeys(setWith(loadingKeys(), row.key, true));
    Promise.resolve().then(() => props.loadChildren!(row.item)).then((children) => {
      setLazyChildren(new Map(lazyChildren()).set(row.key, children));
      setLoadedKeys(setWith(loadedKeys(), row.key, true));
      setLoadingKeys(setWith(loadingKeys(), row.key, false));
      setLoadErrors(new Map(loadErrors()).set(row.key, undefined));
      publishExpanded(row.key, true);
    }).catch((error: unknown) => {
      setLoadingKeys(setWith(loadingKeys(), row.key, false));
      setLoadErrors(new Map(loadErrors()).set(row.key, error));
      props.onLoadError?.(row.item, error);
    });
  };
  const toggle = (row: TreeRow<T>): void => {
    if (row.expanded) publishExpanded(row.key, false);
    else expand(row);
  };
  const focusIndex = (index: number): void => {
    const bounded = Math.max(0, Math.min(rows().length - 1, index));
    if (rows()[bounded]) focusedKey = rows()[bounded].key;
    virtual?.focusIndex(bounded);
  };

  const renderRow = (row: TreeRow<T>, index: number): NodeHandle => {
    const isSelected = () => selected().has(row.key);
    const label = props.renderItem
      ? () => props.renderItem!(row.item, { key: row.key, depth: row.depth, expanded: row.expanded, selected: isSelected() })
      : props.label ? props.label(row.item) : String(row.item ?? "");
    const disclosure = row.branch
      ? el("button", {
          type: "button",
          tabIndex: -1,
          "aria-label": row.expanded ? "Collapse" : "Expand",
          "aria-expanded": String(row.expanded),
          disabled: row.busy,
          onClick: (event: any) => { stop(event); focusedKey = row.key; virtual?.focusIndex(index); toggle(row); },
          style: { width: "20px", flex: "0 0 20px", padding: "0", border: "0", background: "transparent" },
        }, row.busy ? "…" : row.expanded ? "▾" : "▸")
      : el("span", { "aria-hidden": "true", style: { width: "20px", flex: "0 0 20px" } });
    return el("div", {
      class: "solite-tree-row",
      "data-tree-key": keyToken(row.key),
      style: { display: "flex", alignItems: "center", width: "100%", paddingLeft: `${row.depth * 18}px`, boxSizing: "border-box" },
      onClick: (event: any) => {
        if (isInteractiveDescendant(event)) return;
        focusedKey = row.key;
        virtual?.focusIndex(index);
        select(row, true);
      },
      title: () => { const error = loadErrors().get(row.key); return error ? String(error) : undefined; },
    }, disclosure, el("span", { style: { minWidth: "0", overflow: "hidden", textOverflow: "ellipsis" } }, label));
  };

  const onKeyDown = (event: any): void => {
    if (isInteractiveDescendant(event)) return;
    const list = rows();
    if (!list.length) return;
    const current = Math.max(0, list.findIndex(row => row.key === focusedKey));
    const row = list[current];
    switch (event.key) {
      case "ArrowDown": focusIndex(Math.min(list.length - 1, current + 1)); break;
      case "ArrowUp": focusIndex(Math.max(0, current - 1)); break;
      case "Home": focusIndex(0); break;
      case "End": focusIndex(list.length - 1); break;
      case "ArrowRight":
        if (row.branch && !row.expanded) expand(row);
        else if (row.expanded) focusIndex(Math.min(list.length - 1, current + 1));
        else return;
        break;
      case "ArrowLeft":
        if (row.expanded) publishExpanded(row.key, false);
        else if (row.depth > 0) {
          const parent = [...list.slice(0, current)].reverse().find(candidate => candidate.depth === row.depth - 1);
          if (parent) focusIndex(list.indexOf(parent));
          else return;
        } else return;
        break;
      case "Enter":
      case " ": select(row, !!(event.ctrlKey || event.metaKey)); break;
      default: return;
    }
    event.preventDefault?.();
  };

  const onNavigate = (event: VirtualNavigateEvent): void => {
    const list = rows();
    const index = virtual?.indexForNode(event.target) ?? -1;
    if (index < 0) return;
    const row = list[index];
    focusedKey = row.key;
    if (event.action === "submit") {
      select(row, true);
      event.consume();
    } else if (event.action === "right") {
      if (row.branch && !row.expanded) {
        expand(row);
        event.consume();
      } else if (row.expanded && list[index + 1]?.depth === row.depth + 1) {
        focusIndex(index + 1);
        event.consume();
      }
    } else if (event.action === "left") {
      if (row.expanded) {
        publishExpanded(row.key, false);
        event.consume();
      } else if (row.depth > 0) {
        const parent = [...list.slice(0, index)].reverse().find(candidate => candidate.depth === row.depth - 1);
        if (parent) {
          focusIndex(list.indexOf(parent));
          event.consume();
        }
      }
    }
  };

  const list = createComponent(VirtualList, {
    items: rows,
    itemHeight: props.rowHeight ?? 28,
    overscan: props.overscan ?? 3,
    key: (row: TreeRow<T>) => row.key,
    children: renderRow,
    role: "group",
    tabIndex: -1,
    class: props.class,
    style: props.style,
    onVirtualHandle: (handle: VirtualCollectionHandle) => { virtual = handle; },
    itemProps: (row: TreeRow<T>) => ({
      id: `solite-tree-${keyToken(row.key)}`,
      role: "treeitem",
      "aria-level": row.depth + 1,
      "aria-posinset": row.position,
      "aria-setsize": row.setSize,
      "aria-expanded": row.branch ? String(row.expanded) : undefined,
      "aria-selected": String(selected().has(row.key)),
      "aria-busy": row.busy ? "true" : undefined,
      tabIndex: -1,
      onFocus: () => { focusedKey = row.key; },
    }),
  } as any);
  return el("div", {
    id: props.id,
    class: props.class,
    role: "tree",
    tabIndex: 0,
    "aria-label": props["aria-label"] ?? "Tree",
    "aria-multiselectable": props.multiple ? "true" : undefined,
    onKeyDown,
    onNavigate,
    style: () => typeof props.style === "string"
      ? `${props.style}${/(^|;)\s*height\s*:/i.test(props.style) ? "" : ";height:100%"};min-height:0`
      : { height: "100%", ...(props.style ?? {}), minHeight: "0" },
  }, list);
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
  columns: Accessor<readonly DataGridColumn<T>[]>;
  rowHeight?: number;
  headerHeight?: number;
  overscan?: number;
  sort?: Accessor<DataGridSort | null>;
  defaultSort?: DataGridSort | null;
  onSortChange?: (sort: DataGridSort | null) => void;
  filterText?: Accessor<string>;
  defaultFilterText?: string;
  onFilterTextChange?: (text: string) => void;
  filterable?: boolean;
  filterPlaceholder?: string;
  filterRow?: (row: T, query: string) => boolean;
  selectedKeys?: Accessor<readonly DataKey[]>;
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

/** A virtualized, keyboard-operable table with sorting, filtering, selection,
 * custom cells, horizontal header sync, and pointer/keyboard column resizing. */
export function DataGrid<T>(props: DataGridProps<T>): NodeHandle {
  const [internalSort, setInternalSort] = createSignal<DataGridSort | null>(props.defaultSort ?? null);
  const [internalFilter, setInternalFilter] = createSignal(props.defaultFilterText ?? "");
  const [internalSelected, setInternalSelected] = createSignal<Set<DataKey>>(new Set(props.defaultSelectedKeys ?? []));
  const [widths, setWidths] = createSignal<Record<string, number>>({});
  const [headerOffset, setHeaderOffset] = createSignal(0);
  let virtual: VirtualCollectionHandle | undefined;
  let resize: { key: string; x: number; width: number } | undefined;
  let selectionAnchor: number | undefined;
  let focusedIndex = 0;
  let activeZone: "row" | "header" | "filter" = "row";

  const columns = (): readonly DataGridColumn<T>[] => read(props.columns);
  const sourceRows = (): readonly T[] => read(props.rows);
  const query = (): string => props.filterText !== undefined ? read(props.filterText) : internalFilter();
  const selected = (): ReadonlySet<DataKey> => props.selectedKeys
    ? new Set(read(props.selectedKeys))
    : internalSelected();
  const sortState = (): DataGridSort | null => props.sort !== undefined ? read(props.sort) : internalSort();
  const colWidth = (column: DataGridColumn<T>): number =>
    widths()[column.key] ?? column.width ?? 140;
  const totalWidth = (): number => columns().reduce((sum, column) => sum + colWidth(column), 0);
  const valueFor = (row: T, column: DataGridColumn<T>): unknown =>
    column.value ? column.value(row) : (row as any)?.[column.key];
  const processedEntries = createMemo<readonly { row: T; sourceIndex: number }[]>(() => {
    const q = query().trim().toLocaleLowerCase();
    let result = sourceRows().map((row, sourceIndex) => ({ row, sourceIndex }));
    if (q) result = result.filter(({ row }) => {
      if (props.filterRow) return props.filterRow(row, q);
      return columns().some(column => column.filterable !== false &&
        String(valueFor(row, column) ?? "").toLocaleLowerCase().includes(q));
    });
    const sorting = sortState();
    if (sorting) {
      const column = columns().find(candidate => candidate.key === sorting.key);
      if (column) result.sort((a, b) => {
        const order = column.compare
          ? column.compare(a.row, b.row)
          : compareValues(valueFor(a.row, column), valueFor(b.row, column));
        return (sorting.direction === "asc" ? order : -order) || a.sourceIndex - b.sourceIndex;
      });
    }
    return result;
  });
  const processedRows = createMemo<readonly T[]>(() => processedEntries().map(entry => entry.row));
  // Keep original indices while sorting/filtering. Calling Array#indexOf from
  // the virtual key callback makes initial setup quadratic on large tables and
  // loses the right key for the same object stored at more than one index.
  const sourceIndexAt = (index: number): number => processedEntries()[index]?.sourceIndex ?? index;

  const setSort = (key: string): void => {
    const column = columns().find(candidate => candidate.key === key);
    if (!column?.sortable) return;
    const current = sortState();
    const next: DataGridSort | null = current?.key === key
      ? { key, direction: current.direction === "asc" ? "desc" : "asc" }
      : { key, direction: "asc" };
    if (props.sort === undefined) setInternalSort(next);
    props.onSortChange?.(next);
  };

  const selectRow = (row: T, index: number, event: any): void => {
    focusedIndex = index;
    virtual?.focusIndex(index);
    const key = props.rowKey(row, sourceIndexAt(index));
    let next: Set<DataKey>;
    if (props.multiple && event.shiftKey && selectionAnchor !== undefined) {
      next = new Set(selected());
      const start = Math.min(selectionAnchor, index);
      const end = Math.max(selectionAnchor, index);
      for (let i = start; i <= end; i++) if (processedRows()[i]) next.add(props.rowKey(processedRows()[i], sourceIndexAt(i)));
    } else if (props.multiple && (event.ctrlKey || event.metaKey || (event.ctrlKey === undefined && event.metaKey === undefined))) {
      next = setWith(selected(), key, !selected().has(key));
      selectionAnchor = index;
    } else {
      next = new Set([key]);
      selectionAnchor = index;
    }
    if (!props.selectedKeys) setInternalSelected(next);
    props.onSelectionChange?.([...next], row);
  };

  const setColumnWidth = (column: DataGridColumn<T>, width: number): void => {
    const min = column.minWidth ?? 48;
    const max = column.maxWidth ?? 1200;
    const bounded = Math.max(min, Math.min(max, width));
    setWidths({ ...widths(), [column.key]: bounded });
    props.onColumnResize?.(column.key, bounded);
  };

  const startResize = (column: DataGridColumn<T>, event: any): void => {
    event.preventDefault?.();
    event.stopPropagation?.();
    resize = { key: column.key, x: event.clientX ?? event.x ?? 0, width: colWidth(column) };
    event.currentTarget?.setPointerCapture?.(event.pointerId);
  };
  const moveResize = (event: any): void => {
    if (!resize) return;
    const column = columns().find(candidate => candidate.key === resize?.key);
    if (column) setColumnWidth(column, resize.width + (event.clientX ?? event.x ?? resize.x) - resize.x);
  };
  const endResize = (): void => { resize = undefined; };

  let focusedColumn = 0;
  const onNavigate = (event: VirtualNavigateEvent): void => {
    let index = focusedIndex;
    const current = virtual?.getItemNode(index);
    if (!current?.contains(event.target)) {
      index = virtual?.indexForNode(event.target) ?? -1;
    }
    if (index < 0 || !processedRows()[index]) return;
    focusedIndex = index;
    if (event.action === "submit") {
      selectRow(processedRows()[index], index, {});
      event.consume();
    } else if (event.action === "left" || event.action === "right") {
      const count = columns().length;
      if (count) {
        focusedColumn = Math.max(0, Math.min(count - 1, focusedColumn + (event.action === "right" ? 1 : -1)));
        virtual?.focusIndex(index);
        event.consume();
      }
    }
  };

  const headerCell = (column: DataGridColumn<T>, columnIndex: number): NodeHandle => {
    const sorting = () => sortState()?.key === column.key ? sortState()?.direction : undefined;
    const resizeHandle = el("div", {
      role: "separator",
      "aria-orientation": "vertical",
      "aria-label": `Resize ${column.title} column`,
      tabIndex: 0,
      onPointerDown: (event: any) => startResize(column, event),
      onPointerMove: moveResize,
      onPointerUp: endResize,
      onPointerCancel: endResize,
      onClick: stop,
      onKeyDown: (event: any) => {
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          setColumnWidth(column, colWidth(column) + (event.key === "ArrowRight" ? 8 : -8));
          event.preventDefault?.();
        }
      },
      style: { position: "absolute", right: "-3px", top: "0", width: "6px", height: "100%", cursor: "col-resize", touchAction: "none" },
    });
    return el("div", {
      role: "columnheader",
      "aria-colindex": columnIndex + 1,
      tabIndex: 0,
      "aria-sort": () => sorting() === "asc" ? "ascending" : sorting() === "desc" ? "descending" : "none",
      onClick: () => setSort(column.key),
      onFocus: () => { activeZone = "header"; },
      onKeyDown: (event: any) => {
        if (event.key === "Enter" || event.key === " ") { setSort(column.key); event.preventDefault?.(); }
      },
      style: () => ({ position: "relative", flex: `0 0 ${colWidth(column)}px`, width: `${colWidth(column)}px`, minWidth: `${colWidth(column)}px`, boxSizing: "border-box", overflow: "hidden", padding: "6px 10px", fontWeight: "600" }),
    }, column.title, () => sorting() ? (sorting() === "asc" ? " ▲" : " ▼") : "", resizeHandle);
  };

  const headerViewport = el("div", {
    role: "rowgroup",
    style: { overflow: "hidden", flex: `0 0 ${props.headerHeight ?? 34}px`, height: `${props.headerHeight ?? 34}px`, width: "100%" },
  }, el("div", {
    role: "row",
    "aria-rowindex": 1,
    style: () => ({ display: "flex", width: `${totalWidth()}px`, height: "100%", transform: `translateX(-${headerOffset()}px)` }),
  }, () => columns().map((column, index) => headerCell(column, index))));

  const setFilter = (event: any): void => {
    const text = String(event.value ?? "");
    if (props.filterText === undefined) setInternalFilter(text);
    props.onFilterTextChange?.(text);
  };
  const filterControl = props.filterable === false ? null : el("div", {
    role: "presentation",
    style: { flex: "0 0 auto", padding: "4px 0" },
  }, el("input", {
    type: "search",
    "aria-label": "Filter rows",
    placeholder: props.filterPlaceholder ?? "Filter…",
    value: query,
    onInput: setFilter,
    onFocus: () => { activeZone = "filter"; },
    style: { width: "100%", boxSizing: "border-box" },
  }));

  const body = createComponent(VirtualList, {
    items: processedRows,
    itemHeight: props.rowHeight ?? 32,
    overscan: props.overscan ?? 4,
    key: (_row: T, index: number) => props.rowKey(_row, sourceIndexAt(index)),
    role: "rowgroup",
    tabIndex: -1,
    style: { width: "100%", height: `calc(100% - ${props.headerHeight ?? 34}px)`, minHeight: "0", flex: "1 1 auto" },
    onScroll: (event: { scrollLeft: number }) => setHeaderOffset(event.scrollLeft || 0),
    itemProps: (row: T, index: number) => ({
      role: "row",
      "aria-rowindex": index + 2,
      "aria-selected": String(selected().has(props.rowKey(row, sourceIndexAt(index)))),
      tabIndex: -1,
      onFocus: () => { focusedIndex = index; activeZone = "row"; },
    }),
    onVirtualHandle: (handle: VirtualCollectionHandle) => { virtual = handle; },
    children: (row: T, index: number) => el("div", {
      style: () => ({ ...(props.renderRow ? {} : { display: "flex" }), width: `${totalWidth()}px`, height: "100%", boxSizing: "border-box" }),
      onClick: (event: any) => { if (!isInteractiveDescendant(event)) selectRow(row, index, event); },
    }, () => {
      const cells = columns().map((column, columnIndex) => {
        const value = valueFor(row, column);
        const content = column.render ? column.render(row, index) : String(value ?? "");
        return el("div", {
          role: "gridcell",
          "aria-colindex": columnIndex + 1,
          "aria-selected": focusedIndex === index && focusedColumn === columnIndex ? "true" : undefined,
          onClick: column.interactive ? stop : undefined,
          style: () => ({ flex: `0 0 ${colWidth(column)}px`, width: `${colWidth(column)}px`, minWidth: `${colWidth(column)}px`, boxSizing: "border-box", overflow: "hidden", padding: "6px 10px", whiteSpace: "nowrap", textOverflow: "ellipsis" }),
        }, content);
      });
      return props.renderRow
        ? props.renderRow(row, { index, selected: selected().has(props.rowKey(row, sourceIndexAt(index))), cells })
        : cells;
    }),
  } as any);

  const root = el("div", {
    id: props.id,
    class: props.class,
    role: "grid",
    tabIndex: 0,
    "aria-label": props["aria-label"] ?? "Data grid",
    "aria-rowcount": () => processedRows().length + 1,
    "aria-colcount": () => columns().length,
    "aria-multiselectable": props.multiple ? "true" : undefined,
    onNavigate,
    onKeyDown: (event: any) => {
      if (activeZone !== "row" || isInteractiveDescendant(event)) return;
      focusedIndex = virtual?.indexForNode(event.target) ?? focusedIndex;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        focusedIndex = Math.max(0, Math.min(processedRows().length - 1, focusedIndex + (event.key === "ArrowDown" ? 1 : -1)));
        virtual?.focusIndex(focusedIndex);
        event.preventDefault?.();
      } else if ((event.key === "Enter" || event.key === " ") && processedRows()[focusedIndex]) {
        selectRow(processedRows()[focusedIndex], focusedIndex, event);
        event.preventDefault?.();
      }
    },
    style: () => typeof props.style === "string"
      ? `${props.style};display:flex;flex-direction:column;min-height:0;overflow:hidden`
      : { ...(props.style ?? {}), display: "flex", flexDirection: "column", minHeight: "0", overflow: "hidden" },
  }, filterControl, headerViewport, body);

  const sourceKeys = createMemo(() => new Set(sourceRows().map((row, index) => props.rowKey(row, index))));
  // Keep keyed selection independent of row order and prune only when keys are
  // deleted from the source, not when filtering or sorting hides a row.
  createEffect(() => {
    const valid = sourceKeys();
    if (!props.selectedKeys) {
      const current = internalSelected();
      const next = new Set([...current].filter(key => valid.has(key)));
      if (next.size !== current.size) setInternalSelected(next);
    }
  }, () => {});
  return root;
}

function compareValues(a: unknown, b: unknown): number {
  if (a == null && b == null) return 0;
  if (a == null) return -1;
  if (b == null) return 1;
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (typeof a === "boolean" && typeof b === "boolean") return Number(a) - Number(b);
  const left = String(a).toLocaleLowerCase();
  const right = String(b).toLocaleLowerCase();
  return left < right ? -1 : left > right ? 1 : 0;
}
