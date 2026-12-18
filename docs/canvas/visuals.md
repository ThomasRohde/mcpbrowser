# Charts, maps and timelines

## Ask about a point

Select a plotted point or bar, then ask the agent to explain it. From the keyboard, tab to a chart. Left and right move through observations, up and down switch series, Home and End jump to the ends, and Enter or Space selects the current value. Escape hides the readout. For pie charts, select a slice or its matching entry.

The next `canvas_context` read includes the selected chart point, with its zero-based index, label, series and value. For a table-backed chart, `source` names the table or view. `sourceRows` gives up to 25 zero-based row indices in the original dataset, `rowCount` gives the total number of contributing rows, and `row` identifies a single contributor. Request `data` from `canvas_inspect` on the source to trace values through the view’s `indices`. This is inspection context for an agent to read. Selecting a mark does not send a message.

Choose **Properties → Category colours** for a pie or a single-series bar chart. Set a colour per label, or supply `"colors":{"Kite":"#86aeff","Atlas":"#61e1c4"}` in chart props. A filtered or reordered label keeps its colour. The legend and the slice use the same swatch. Unassigned labels use the chart palette.

## Wire a chart to a filter

On a blank canvas, read `canvas_context` and pass its revision to `canvas_edit`. Use these operations with `mode` set to `validate`, then `apply`. The sample uses synthetic order counts.

```json
[
  { "action": "add", "id": "market", "type": "control", "span": 6,
    "props": { "kind": "select", "label": "Market", "options": ["All", "East", "West"], "value": "All" } },
  { "action": "add", "id": "total", "type": "stat", "span": 6,
    "props": { "label": "Orders", "value": "=SUM(selected.Orders)", "format": "integer" } },
  { "action": "add", "id": "distribution", "type": "chart",
    "props": { "kind": "bar", "title": "Orders by market", "source": "orders",
      "x": "Region", "y": ["Orders"], "aggregate": "sum", "target": "market" } },
  { "action": "add", "id": "selected", "type": "table",
    "props": { "caption": "Selected orders", "source": "orders",
      "filter": "market == 'All' || Region == market" } },
  { "action": "add", "id": "orders", "type": "table",
    "props": { "caption": "Synthetic order counts", "columns": ["Region", "Orders"],
      "rows": [["East", 24], ["West", 18], ["East", 11]], "collapsed": true } }
]
```

Select **East**. The total changes from 53 to 35 and the view shows two rows. Select **East** again to reset to **All**. The chart intentionally reads the complete dataset so both marks stay available.

- The target is a select control. Chart labels and options must match exactly. Include `All` for repeat-click reset.
- Bar, stacked bar, area and line charts preserve input order. Stack totals accumulate separately above and below zero. Scatter plots use numeric x positions when all labels are numeric. Pie charts show the first series and require nonnegative values with a positive total.
- Supply up to eight series and 1,000 observations each. Dense marks share SVG geometry while retaining individual pointer and keyboard selection. Sparse axis labels may be shortened. The readout retains the point value.

## Trace a dependency or milestone

Ask `canvas_guide` for `diagram` and `timeline` to get complete, editable examples.

In a diagram, a node’s `id` is local to that map. Directed edges run from `from` to `to`. Groups become columns in order of appearance. With no groups, the map arranges nodes by dependency depth and pools unresolved cycles in the last column. Long connections cross the nearest open space between rows or pass below intervening nodes. A narrow page stacks columns and carries the links down the side. Select a node to highlight its links and follow incoming or outgoing connections in the detail view. The selected `nodeId` is available in point context. A map accepts 120 nodes and 360 edges. Prefer a few related groups for readability.

A timeline accepts 300 items, ordered as supplied. A new `group` begins a labelled section. Use ISO dates such as `2027-03-01`. Start and end dates are inclusive. Omit `end` to mark a milestone. A `progress` from 0 to 100 fills the corresponding part of the task. Select a row to inspect exact dates and notes. Map and timeline labels accept up to 512 characters, with 4,000 for each detail.

The standalone HTML reader uses the same rendering, filtering and drill-down code. Changes there last for the current page session.
