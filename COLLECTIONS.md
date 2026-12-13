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
