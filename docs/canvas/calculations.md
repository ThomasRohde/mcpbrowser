# Making a page respond

A block id can be an input to another block. A number control named `price` and a slider named `units` can drive a stat whose value is `=price * units`. Name that stat `sales` and write `We sold {{units}} tickets for €{{ROUND(sales, 2)}}.` in a text block. Changing either input updates both figures. A downstream formula always sees the unformatted value.

## Try a linked model

This portable document uses **synthetic data**. Save it as JSON and import it as a canvas. In the initial view, seven tickets bring in €84. Choose East for €60 or change the ticket price. The chart and total read the same filtered table.

```json
{
  "format": "webmcp-canvas",
  "version": 2,
  "canvas": {
    "title": "Ticket desk",
    "blocks": [
      { "id": "price", "type": "control", "span": 4,
        "props": { "label": "Ticket price", "kind": "slider", "value": 12, "min": 5, "max": 25, "step": 1, "unit": " €" } },
      { "id": "region", "type": "control", "span": 4,
        "props": { "label": "Region", "kind": "select", "value": "All", "options": ["All", "East", "West"] } },
      { "id": "sales", "type": "stat", "span": 4,
        "props": { "label": "Revenue", "value": "=SUM(orders.Revenue)", "format": "eur" } },
      { "id": "days", "type": "chart",
        "props": { "title": "Revenue per day", "kind": "bar", "source": "orders",
          "x": "Day", "y": ["Revenue"], "aggregate": "sum", "unit": " €" } },
      { "id": "orders", "type": "table",
        "props": {
          "caption": "Ticket sales · Synthetic data",
          "columns": ["Day", "Region", "Quantity"],
          "rows": [["Fri", "East", 2], ["Fri", "West", 2], ["Sat", "East", 3]],
          "computed": [{ "name": "Revenue", "formula": "Quantity * price" }],
          "filter": "region == 'All' || Region == region"
        } }
    ]
  }
}
```

## Where expressions work

| Use | Example | Behavior |
| --- | --- | --- |
| Stat value | `=IF(sales > 0, profit / sales, 0)` | Use `percent` to display a ratio. The raw value 0.25 displays as 25%. |
| Heading, paragraph, quote or callout text | `{{ROUND(profit, 2)}}` | Inserts a value at each pair of double braces. |
| Chart series values | `[0, "=sales", "=sales * 1.1"]` | Each point is either a number or a formula. |
| Computed column | `Quantity * [Unit price]` | Compute once per row. Later columns may use earlier results. |
| Row filter | `Date >= start && Date <= end` | Date controls use zero-padded ISO dates such as `2026-03-21`. |
| Money in text | `Booked {{FORMAT(SUM(orders.Revenue), 'eur', 0)}}` | Shows a rounded, grouped amount with a currency symbol. |
| Largest order | `=AT(orders.Product, MATCH(MAX(orders.Revenue), orders.Revenue))` | Looks up the product on the first row with the largest revenue. |
| Text timing | `=WORDS(script) * 60 / pace` | Counts whitespace-separated tokens in a text block after interpolation, including any Markdown syntax. |

A control supplies a number, boolean, selected string or ISO date. A stat with a plain numeric literal such as `45.00` preserves its display while providing a number downstream. A code such as `0007` stays a string. `plain`, `number`, `integer`, `percent`, `usd` and `eur` are display formats. Prefix and suffix are display-only. The reader uses US English number conventions.

To show a live arrow, select a figure, open **Properties → Trend → Formula** and enter `=profit - 3000`. A positive number points up, a negative number points down and zero hides the arrow. A formula can also return `'up'`, `'down'` or `'flat'`. Arrows run after the values, so `profit` can use its own value or a variance derived from it. The optional change label remains text.

Use `FORMAT(value, 'eur')` to return text. The available styles are `number`, `integer`, `percent`, `eur`, `usd` and `auto`. Give an optional third argument from 0 to 12 for an exact decimal count. For example, `{{FORMAT(0.975, 'percent', 2)}}` displays 97.50%. For amounts used in later arithmetic, format at the point of display.

`MATCH(value, column)` returns the first exact match's position in the visible rows, starting at 1 like `AT`. Text and numbers are distinct. A missing match gives a diagnostic. When filters can hide every row, use a guard such as `IF(COUNT(orders), AT(orders.Product, MATCH(MAX(orders.Revenue), orders.Revenue)), 'No orders')`. WebMCP `cells` patches use the original zero-based source index from `canvas_inspect`.

Choose **Column formats** in a table’s properties or send `"formats":{"Rent":"eur","Gross margin":"percent","Profit":"eur"}` in its props. Numeric cells default to grouped numbers with up to five decimal places. Pick `plain` to show the original numeric value without grouping. Text such as an account code stays text. Linked views inherit formats by name and can override them. Formulas, numeric sorting, direct cell edits and CSV use the underlying values.

**Start folded** sets `collapsed:true`. A reader can expand the summary and keep that choice while inputs recalculate. Wide tables tighten their spacing, then offer horizontal controls when the columns still need more room.

Use `literal: true` in stat or text props to keep formula-looking content verbatim. Version 1 documents use this when needed. Table cells are always literal data, even when they start with an equals sign.

## Names and operations

Names are case-sensitive. Use `[net-sales]` for ids with hyphens, `[42]` for numeric ids, `[Unit price]` for a column with a space, and `orders.[Unit price]` for that entire column. Double a closing bracket inside a name. Inside a row, column names take precedence. Use `$price` for the control if the row also has a `price` column.

- Write strings in single or double quotes. Double the matching quote to include it in a string. Use `true`, `false` and `null` for typed constants.
- Arithmetic includes `+ - * / % ^`. Exponentiation associates right to left. Use parentheses for clarity. `%` computes the remainder.
- Comparisons include `= == != <> < <= > >=`. Equality requires matching types. Two strings sort lexically. Compare numbers as numbers.
- Combine conditions with `&&`, `||`, `!` or `AND`, `OR`, `NOT`. Zero and null are false. Compare text explicitly.
- `IF(test, yes, no)` evaluates only the chosen branch. `AND` and `OR` stop when the result is known. A guard such as `IF(COUNT(orders), AVERAGE(orders.Total), 0)` can keep an empty filter useful.
- `SUM`, `MIN`, `MAX`, `AVERAGE` (also `MEAN`), `MEDIAN` and `COUNT` accept columns or scalar arguments. They skip null and empty strings. `COUNT(orders)` counts visible rows. `COUNT(orders.Note)` counts populated notes. `AT(orders.Note, 1)` returns the first visible note.
- `ROUND(value, digits)` rounds halfway cases away from zero. Omit digits for whole numbers. The numeric functions also include `ABS`, `SQRT`, `POW`, `FLOOR`, `CEIL`, `LN`, `LOG10`, `EXP`, `SIN`, `COS`, `TAN` and `PI()`. Trigonometric angles are in radians.

Function names ignore case. Calculations use floating-point numbers. Round explicitly where the model needs fixed precision.

## Linked views

A table can read the visible rows of another table by setting `source` to its id. Leave `columns` empty to inherit all columns, or list the names to display in order. The view computes extra columns, applies its filter, then projects the requested columns. To calculate shares against all observations, use a second table whose row formula divides by `SUM(original.Amount)`. Referring to the same table's aggregate from its own row would form a cycle.

A chart can reference a table via `source`, a label column via `x` and up to eight numeric columns via `y`. Choose `none` for one point per visible row or `sum`, `mean` or `count` to group by label in first-seen order. Count needs only `x`. A `target` can point to a select control with matching options. This lets a category chart of **all** rows drive a second filtered view. The chart's click target is an interaction, so it adds no computational dependency.

For data import, CSV and TSV use a header row. Quote fields containing line breaks or separators and double interior quotes. Blank cells become null, booleans and ordinary decimal numbers become typed values. JSON may contain an array of records, an array of rows starting with headers, or an object with `columns` and `rows`. Use unique, nonempty column names and scalar cells. Use JSON strings to preserve exact text such as account codes.

## Diagnostics and limits

A missing id, a circular dependency or division by zero reports an error on the affected block. Check an input's own error first. Inline syntax errors count from the first character of the complete text field, starting at one. Row numbers in errors count from one in the original dataset, including rows hidden by filters.

The [interpreter](../../site/canvas/js/calc.js) accepts a fixed grammar. Expressions cannot execute JavaScript, call the network, access object properties or mutate the document. The same code runs in the editor and in standalone HTML.

- A formula allows 2,048 characters and 512 tokens. Split deep expressions into named stats. A text block supports 128 interpolations adding up to 32,768 characters.
- Tables support 10,000 rows and 128 columns within a document limit of 150,000 stored cells. A chart supports 1,000 points per series. Filter or aggregate larger datasets.
- Work budgets count expression evaluations, scans and generated content. Repeated full-column aggregates that depend on the current row can hit the limit. Move shared totals to separate stats. Row-independent subexpressions are already cached.
- `calculate(doc)` returns dictionaries keyed by block id. `values` holds controls and raw stats. `resolved` holds render-ready props. `deps` lists direct references, including expressions in conditional branches. `errors` holds diagnostics. `tables` supplies visible rows, columns and zero-based original row indices. Bound charts expose `sourceIndices` per point.

Run `node --test tests/canvas/calc.test.mjs` from the repository root to verify the interpreter, data parser and reference remapping.
