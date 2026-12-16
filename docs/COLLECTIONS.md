# Virtualized collections

`VirtualList` and `VirtualGrid` are Solid components exported by
`solite-runtime`. Give the viewport a definite height and each item a unique,
stable string or number key. The default key is the index, suitable for a
static sequence. The row template receives the item and its zero-based index.

```tsx
import { VirtualList, VirtualGrid, type VirtualCollectionHandle } from "solite-runtime";

let list: VirtualCollectionHandle;
<VirtualList items={players()} key={p => p.id} itemHeight={40}
  style="height:320px" overscan={4} onVirtualHandle={api => list = api}>
  {p => <button>{p.name}</button>}
</VirtualList>

<VirtualGrid items={inventory()} key={p => p.id} cellWidth={80}
  cellHeight={80} gap={8} style="height:320px">
  {p => <div>{p.name}</div>}
</VirtualGrid>
```

Lists accept a fixed `itemHeight`. Omit it and supply `estimatedItemHeight`
for automatic measurement, or provide an item height function for per-item
estimates. A Fenwick tree indexes cumulative heights. Measurements and keys
survive reordering, and changes before the first visible row preserve its
scroll anchor. Grids fit as many columns as possible or accept a fixed
`columns` count. Overscan is in rows. The full data and key index remain in
memory. Only the visible range, overscan and active interactions need nodes.

Use `list.scrollToKey(id, "center")` or `list.scrollToIndex(index, "start")`
after mounting. Alignment also supports `"end"` and `"nearest"`. The matching
`focusKey` and `focusIndex` methods materialize the target before focusing it.
`getRenderedRange()` returns a half-open interval. `getItemNode(index)` also
finds pinned rows outside the interval. Keep persistent data in keyed
application state because offscreen rows are disposed. Avoid retaining node
references across unmounts.

## Measurement and input

Refs expose `getBoundingClientRect()`, `clientWidth`, `clientHeight`,
`scrollWidth`, `scrollHeight`, `scrollTop`, `scrollLeft`, `scrollTo(x,y)` and
`scrollIntoView()`. All dimensions are logical pixels from Blitz. Reads before
the first layout can return zero. `node.observeLayout(callback)` returns an
unsubscribe function. The callback runs after changes in geometry, scrolling
or active interactions. Keep callbacks idempotent. The host bounds layout
feedback to five passes per resolution.

Provide `itemProps(item,index)` for wrapper roles, data, accessibility attributes
and handlers. `onNavigate` bubbles from the focused element after built-in
control actions. Call `event.consume()` to keep an action inside a component.
The virtual collections handle navigation across viewport boundaries.

## Trees and data grids

Run `cargo run --example collections --features "winit jsx-compiler"` to
explore a file hierarchy, inventory, multiplayer leaderboard and long list.

```tsx
<TreeView items={files()} getKey={file => file.path}
  getChildren={file => file.children} label={file => file.name}
  hasChildren={file => file.directory} loadChildren={file => load(file.path)}
  style="height:360px" />

<DataGrid rows={players()} rowKey={player => player.id} multiple
  columns={[
    { key: "name", title: "Player", width: 180, sortable: true },
    { key: "score", title: "Score", sortable: true },
    { key: "ping", title: "Ping", render: p => p.ping + " ms" },
  ]} style="height:360px" />
```

The tree flattens expanded branches, caches lazy children by key and reports
loading errors through `onLoadError`. Use Left/Right to collapse or expand
and Up/Down to move. Supply `defaultExpandedKeys` for initial state, or
`expandedKeys` and `onExpandedChange` for application-managed state.
`renderItem` receives the item and its key, depth, expansion and selection.

Both components support `selectedKeys`, `defaultSelectedKeys`, `multiple` and
`onSelectionChange`. Set a fixed `rowHeight`. Rows use stable keys through
filtering and sorting. The accessibility tree reports the logical positions
of mounted rows, including rows beyond the original viewport.

A grid keeps headers above the scrolling rows and synchronizes horizontal
scrolling. Click a sortable header or press Enter to reverse the order.
Drag a column divider or focus it and use the arrow keys to resize it.
Use `filterRow` for application-specific matching, `filterText` to supply a
query, or `filterable={false}` to hide the search field. Use `render` for
custom cells and `interactive: true` on columns containing editors.
`renderRow(row, { index, selected, cells })` can replace the default row
layout. Store edits in your application so they survive row disposal.
