// The editor and the portable player use the same deterministic interpreter.
// Only scalar literals, named inputs, table columns and the functions below are
// part of this language. There is no JavaScript evaluation or property access.

const MAX_ROWS = 10000, MAX_COLUMNS = 128, MAX_CELLS = 150000, MAX_POINTS = 1000;
const NUMBER = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/;
const IDENT = /^[A-Za-z_][A-Za-z0-9_]*$/;
const KEYWORD = /^(true|false|null|not)$/i;
const INLINE = /{{([^{}]*)}}/g;
const TEXT_TYPES = new Set(["heading", "text", "quote", "callout"]);

export const FORMULA_HELP = {
  names: "Use case-sensitive control or stat ids. In table rows, column names win. Use $price to force an id, [any-name] for spaces or hyphens, sales.[Net sales] for a column.",
  syntax: "Start a stat value or chart series cell with =. Use {{expression}} inside heading, text, quote or callout text. Set literal:true for verbatim stat or text. Strings take single or double quotes and dates compare as ISO strings.",
  operators: "+ - * / % ^, = == != <> < <= > >=, && || !, AND OR NOT. Booleans true and false, blank null.",
  functions: "IF(test,yes,no), AND, OR, NOT, ROUND(n,digits=0), FORMAT(n,'eur',digits), ABS, SQRT, POW, FLOOR, CEIL, LN, LOG10, EXP, SIN, COS, TAN, PI(), MIN, MAX, SUM, COUNT, AVERAGE, MEAN, MEDIAN, AT(table.column,1), MATCH(value,table.column), WORDS(textId)",
  format: "FORMAT returns text. Use 'number', 'integer', 'percent', 'usd' or 'eur'. Optional digits (0–12) set an exact decimal count. For numeric table cells and stats use display formats instead.",
  lookup: "MATCH returns the first exact match's visible row number, starting at 1 like AT. Find the largest line with AT(orders.Product,MATCH(MAX(orders.Revenue),orders.Revenue)).",
  stats: "plain, number, integer, percent (0.25 displays 25%), usd, eur. For a table use formats:{Margin:'percent',Net:'eur'}. For a stat set trend:'=profit - target' or return 'up', 'down' or 'flat'. Display formatting never changes downstream calculations.",
  rows: "Compute extra columns left to right, then filter. Use source to reference another table. Aggregate its visible rows with COUNT(orders) or SUM(orders.Total).",
  examples: ["=IF(units > 0, profit / units, 0)", "Profit: {{FORMAT(profit, 'eur')}}", "region == 'All' || Region == region"],
};

const PRECEDENCE = new Map([
  ["||", 1], ["OR", 1], ["&&", 2], ["AND", 2],
  ...["=", "==", "!=", "<>", "<", ">", "<=", ">="].map((k) => [k, 3]),
  ["+", 4], ["-", 4], ["*", 5], ["/", 5], ["%", 5], ["^", 7],
]);

function fail(message) { throw new Error(message); }

function parse(source, offset = 0) {
  if (typeof source !== "string" || source.length > 2048) fail("Use a formula of at most 2,048 characters.");
  // A sticky lexer consumes a token only at the current position. Bracketed
  // names and strings escape the closing delimiter by doubling it.
  const token = /\s*(?:(\d*\.?\d+(?:[eE][+-]?\d+)?)|([a-zA-Z_]\w*)|(\[(?:[^\]]|\]\])*\])|('(?:[^']|'')*'|"(?:[^"]|"")*")|(<=|>=|==|!=|<>|&&|\|\||[-$+*/%^=<>!.,()]))/y;
  let pos = 0, count = 0, current;
  const refs = [];

  function next() {
    const prior = current;
    if (pos >= source.length) {
      current = { op: "", start: pos };
      return prior;
    }
    const match = token.exec(source);
    if (!match) {
      if (!source.slice(pos).trim()) {
        current = { op: "", start: source.length };
        return prior;
      }
      fail(`Unexpected character at ${offset + pos + source.slice(pos).search(/\S/) + 1}. Check quotes and use [brackets] for special names.`);
    }
    if (++count > 512) fail("Formula too complex. Split it into smaller steps.");
    const [, number, word, name, string, symbol] = match;
    const raw = match[0].trimStart();
    pos = token.lastIndex;
    current = { op: symbol || word?.toUpperCase() || raw, start: pos - raw.length, end: pos };
    if (word || name) current.id = word || name.slice(1, -1).replaceAll("]]", "]");
    if (number) current.literal = finite(Number(number));
    if (string) current.literal = string.slice(1, -1).replaceAll(string[0] + string[0], string[0]);
    return prior;
  }

  function take(op) {
    if (current.op !== op) return false;
    next();
    return true;
  }
  function expect(op) {
    if (!take(op)) fail(`Expected '${op}' at ${offset + current.start + 1}.`);
  }
  function primary(depth) {
    if (take("(")) {
      const term = expression(0, depth + 1);
      expect(")");
      return term;
    }
    if (["!", "-", "+", "NOT"].includes(current.op)) {
      return { kind: "unary", op: next().op, arg: expression(6, depth + 1) };
    }
    if ("literal" in current) return { kind: "literal", value: next().literal };
    const global = take("$");
    const { id, op, start, end } = next();
    if (!id) fail(`Expected an input, value or function at ${offset + start + 1}.`);
    if (!global && KEYWORD.test(op)) return { kind: "literal", value: op === "NULL" ? null : op === "TRUE" };
    if (!global && op[0] !== "[" && take("(")) {
      const args = [];
      if (!take(")")) {
        do args.push(expression(0, depth + 1)); while (take(","));
        expect(")");
      }
      return { kind: "call", name: op, args };
    }
    let column;
    if (take(".")) {
      if (!current.id) fail(`Expected a column name after '${id}.'.`);
      column = next().id;
    }
    const ref = { kind: "ref", id, column, global, start, end };
    refs.push(ref);
    return ref;
  }
  function expression(min, depth) {
    if (depth > 48) fail("Formula nested too deeply. Split it into smaller steps.");
    let left = primary(depth);
    while ((PRECEDENCE.get(current.op) ?? -1) >= min) {
      const op = next().op;
      const right = expression(PRECEDENCE.get(op) + (op === "^" ? 0 : 1), depth + 1);
      left = { kind: "binary", op, left, right };
    }
    return left;
  }
  next();
  const tree = expression(0, 0);
  if (current.op) fail(`Unexpected '${current.op}' at ${offset + current.start + 1}.`);
  return { tree, refs };
}

function finite(n) {
  if (!Number.isFinite(n)) fail("The result isn't a finite number. Check the inputs and function domain.");
  return n === 0 ? 0 : n; // Normalize negative zero for JSON and financial labels.
}
function scalar(v) {
  if (v !== null && typeof v === "object") fail("Use an aggregate, for example SUM(orders.Total) or COUNT(orders).");
  return v;
}
function numeric(v) {
  scalar(v);
  if (typeof v === "number") return finite(v);
  if (typeof v === "string" && v.length <= 512 && NUMBER.test(v.trim())) return finite(Number(v));
  fail(`Expected a number, got '${String(v).slice(0, 42)}'.`);
}
function truth(v) {
  if (typeof v === "boolean" || typeof v === "number" || v === null) return Boolean(v);
  fail("Expected a condition. Compare text with a value, for example Region == 'East'.");
}
function binary(op, l, r) {
  if (op === "=" || op === "==") return l === r;
  if (op === "!=" || op === "<>") return l !== r;
  if (["<", ">", "<=", ">="].includes(op)) {
    if (typeof l !== "string" || typeof r !== "string") {
      l = numeric(l);
      r = numeric(r);
    }
    if (op === "<") return l < r;
    if (op === ">") return l > r;
    return op === "<=" ? l <= r : l >= r;
  }
  const a = numeric(l), b = numeric(r);
  if ((op === "/" || op === "%") && b === 0) fail("Division by zero. Guard the denominator with IF().");
  switch (op) {
    case "+": return finite(a + b);
    case "-": return finite(a - b);
    case "*": return finite(a * b);
    case "/": return finite(a / b);
    case "%": return finite(a % b);
    case "^": return finite(a ** b);
  }
  fail(`Unknown operator '${op}'.`);
}

const MATH = new Map([
  ["ABS", Math.abs], ["SQRT", Math.sqrt], ["POW", Math.pow], ["FLOOR", Math.floor],
  ["CEIL", Math.ceil], ["LN", Math.log], ["LOG10", Math.log10], ["EXP", Math.exp],
  ["SIN", Math.sin], ["COS", Math.cos], ["TAN", Math.tan], ["PI", () => Math.PI],
]);
const AGGREGATES = new Set(["SUM", "COUNT", "AVERAGE", "MEAN", "MIN", "MAX", "MEDIAN"]);

function aggregate(name, args, spend) {
  let n = 0, sum = 0, min = Infinity, max = -Infinity;
  const values = [];
  for (const arg of args) {
    if (Array.isArray(arg)) spend(arg.length);
    if (name === "COUNT" && arg?.rows) {
      n += arg.rows.length;
      continue;
    }
    for (const item of Array.isArray(arg) ? arg : [arg]) {
      if (item === null || item === "") continue;
      n++;
      if (name === "COUNT") continue;
      const v = numeric(item);
      sum += v;
      min = Math.min(min, v);
      max = Math.max(max, v);
      if (name === "MEDIAN") values.push(v);
    }
  }
  if (name === "COUNT") return n;
  if (name === "SUM") return finite(sum);
  if (!n) fail(`${name} needs at least one value. Check the active filters.`);
  if (name === "MIN") return min;
  if (name === "MAX") return max;
  if (name !== "MEDIAN") return finite(sum / n);
  values.sort((a, b) => a - b);
  return values[Math.floor((n - 1) / 2)] / 2 + values[Math.floor(n / 2)] / 2;
}

function call(name, args, evaluate, spend) {
  const size = args.length;
  if (name === "WORDS") {
    if (size !== 1) fail("Use WORDS(text) or WORDS(orders.Note).");
    const data = evaluate(args[0]);
    let words = 0;
    for (const v of Array.isArray(data) ? data : [data]) {
      const text = String(scalar(v) ?? "");
      spend(1 + Math.ceil(text.length / 16));
      for (const _ of text.matchAll(/\S+/g)) words++;
    }
    return words;
  }
  if (name === "AT") {
    if (size !== 2) fail("Use AT(orders.Total, 1) for the first visible value.");
    const column = evaluate(args[0]), index = numeric(evaluate(args[1]));
    if (!Array.isArray(column)) fail("AT expects a table column, for example orders.Total.");
    if (!Number.isInteger(index) || index < 1 || index > column.length) fail("AT needs an existing row number, starting at 1.");
    return column[index - 1];
  }
  if (name === "MATCH") {
    if (size !== 2) fail("Use MATCH(value, orders.Total).");
    const target = scalar(evaluate(args[0])), column = evaluate(args[1]);
    if (!Array.isArray(column)) fail("MATCH expects a table column as its second argument.");
    for (const [i,value] of column.entries()) {
      spend(1);
      if (value === target) return i + 1;
    }
    fail("MATCH found no exact match in the visible rows.");
  }
  if (name === "FORMAT") {
    if (size < 2 || size > 3) fail("Use FORMAT(value, 'eur') or FORMAT(value, 'number', 2).");
    const value = numeric(evaluate(args[0]));
    const format = String(scalar(evaluate(args[1]))).toLowerCase();
    if (!FORMATS.has(format)) fail("FORMAT expects 'number', 'integer', 'percent', 'usd', 'eur' or 'auto'.");
    const digits = size === 3 ? numeric(evaluate(args[2])) : undefined;
    if (size === 3 && (!Number.isInteger(digits) || digits < 0 || digits > 12))
      fail("FORMAT digits must be an integer from 0 to 12.");
    return formatted(value,format,digits);
  }
  if (name === "IF") {
    if (size !== 3) fail("Use IF(condition, yes, no).");
    return evaluate(args[truth(evaluate(args[0])) ? 1 : 2]);
  }
  if (name === "ROUND") {
    if (size < 1 || size > 2) fail("Use ROUND(value, digits).");
    const value = numeric(evaluate(args[0]));
    const digits = size === 2 ? numeric(evaluate(args[1])) : 0;
    if (!Number.isInteger(digits) || Math.abs(digits) > 12) fail("ROUND digits must be an integer from -12 to 12.");
    // Decimal exponent shifts avoid a second rounding from multiplying by 100.
    const shift = (n, d) => {
      const [m, e = 0] = String(n).split("e");
      return Number(m + "e" + (Number(e) + d));
    };
    return finite(Math.sign(value) * shift(Math.round(shift(Math.abs(value), digits)), -digits));
  }
  if (MATH.has(name)) {
    const fn = MATH.get(name);
    if (size !== fn.length) fail(`${name} expects ${fn.length} argument(s).`);
    return finite(fn(...args.map((a) => numeric(evaluate(a)))));
  }
  if (!size) fail(`${name} needs an argument.`);
  if (name === "AND") return args.every((a) => truth(evaluate(a)));
  if (name === "OR") return args.some((a) => truth(evaluate(a)));
  if (AGGREGATES.has(name)) return aggregate(name, args.map(evaluate), spend);
  fail(`Unknown function '${name}'. Check the formula guide.`);
}

function columnIndex(columns, name) {
  const index = columns.indexOf(name);
  if (index < 0) fail(`No column '${name}'. Available: ${columns.slice(0, 12).join(", ")}.`);
  if (columns.lastIndexOf(name) !== index) fail(`Column '${name}' occurs twice. Rename one of them.`);
  return index;
}

function localRef(ref, columns) {
  return !ref.global && !ref.column && columns.includes(ref.id);
}

// Compile once per expression per calculation. A table may run it thousands of
// times. Only row-dependent nodes should repeat, even for SUM(other.Sales).
function bind(source, env, columns = [], offset = 0) {
  env.spend(1 + Math.ceil(source.length / 16));
  const { tree, refs } = parse(source, offset);
  const { spend, read, deps } = env;
  for (const ref of refs) {
    if (localRef(ref, columns)) ref.index = columnIndex(columns, ref.id);
    else deps.add(ref.id);
  }
  function mark(node) {
    if (node.kind === "ref") node.local = node.index !== undefined;
    if (node.kind === "unary") node.local = mark(node.arg);
    if (node.kind === "binary") {
      const l = mark(node.left), r = mark(node.right);
      node.local = l || r;
    }
    if (node.kind === "call") node.local = node.args.map(mark).some(Boolean);
    return node.local;
  }
  mark(tree);
  let row;
  function evaluate(node) {
    spend(1);
    if (node.local) return compute(node);
    if (!("cached" in node)) node.cached = compute(node);
    return node.cached;
  }
  function compute(node) {
    const { kind, op } = node;
    if (kind === "literal") return node.value;
    if (kind === "ref") {
      if (node.local) return row[node.index] ?? null;
      const v = read(node.id);
      if (!node.column) return v;
      if (!v?.columns) fail(`'${node.id}' isn't a table.`);
      const i = columnIndex(v.columns, node.column);
      spend(v.rows.length);
      return v.rows.map((r) => r[i] ?? null);
    }
    if (kind === "unary") {
      const value = evaluate(node.arg);
      if (op === "!" || op === "NOT") return !truth(value);
      return op === "-" ? finite(-numeric(value)) : numeric(value);
    }
    if (kind === "binary") {
      const left = scalar(evaluate(node.left));
      if (op === "&&" || op === "AND") return truth(left) && truth(evaluate(node.right));
      if (op === "||" || op === "OR") return truth(left) || truth(evaluate(node.right));
      const right = scalar(evaluate(node.right));
      if (typeof left === "string" && typeof right === "string") spend(Math.ceil(Math.min(left.length, right.length) / 16));
      return binary(op, left, right);
    }
    return call(node.name, node.args, evaluate, spend);
  }
  return (cells) => {
    row = cells;
    return scalar(evaluate(tree));
  };
}

const FORMATS = new Map([
  ["auto", { maximumFractionDigits: 5 }],
  ["integer", { maximumFractionDigits: 0 }],
  ["number", { maximumFractionDigits: 2 }],
  ["percent", { style: "percent", maximumFractionDigits: 1 }],
  ["usd", { style: "currency", currency: "USD" }],
  ["eur", { style: "currency", currency: "EUR" }],
]);
const formatters = new Map();

export function formatted(value, format, digits) {
  if (value === null) return "";
  if (!FORMATS.has(format)) return String(value);
  const key = format + (digits ?? "");
  if (!formatters.has(key)) {
    const options = { ...FORMATS.get(format) };
    if (digits !== undefined) options.minimumFractionDigits = options.maximumFractionDigits = digits;
    formatters.set(key,new Intl.NumberFormat("en-US",options));
  }
  return formatters.get(key).format(numeric(value));
}

function checkSize(rows, columns) {
  if (columns > MAX_COLUMNS) fail(`Use at most ${MAX_COLUMNS} columns.`);
  if (rows > MAX_ROWS) fail(`Use at most ${MAX_ROWS} rows.`);
  if (rows * columns > MAX_CELLS) fail(`Use at most ${MAX_CELLS} cells.`);
}

function tableData(p, env) {
  const src = p.source ? env.table(p.source) : p;
  const columns = [...(src.columns ?? [])];
  const input = src.rows ?? [];
  const computed = p.computed ?? [];
  checkSize(input.length, columns.length + computed.length);
  if (p.source && p.columns?.length && new Set(p.columns).size !== p.columns.length) fail("Project each column only once.");
  const extra = computed.map(({ name, formula }) => {
    if (!name?.trim() || columns.includes(name)) fail(`Give computed column '${name}' a unique name.`);
    const get = bind(formula.trim().replace(/^=/, ""), env, columns);
    columns.push(name);
    return get;
  });
  const filter = p.filter?.trim() ? bind(p.filter.trim().replace(/^=/, ""), env, columns) : null;
  const projection = p.source && p.columns?.length ? p.columns.map((name) => columnIndex(columns, name)) : null;
  const indices = [], rows = [];
  const query = p.taskQuery?.trim().toLocaleLowerCase();
  let matches = 0;
  for (let i = 0; i < input.length; i++) {
    const index = src.indices?.[i] ?? i;
    env.spend(1 + Math.max(input[i].length, columns.length));
    const row = input[i].slice();
    let subject = "";
    try {
      if (extra.length && row.length !== columns.length - extra.length) fail("Fix this row's width before adding computed columns.");
      for (let col = 0; col < extra.length; col++) {
        subject = computed[col].name;
        const value = extra[col](row);
        if (typeof value === "string") env.spend(value.length);
        row.push(value);
      }
      subject = "filter";
      if (filter && !truth(filter(row))) continue;
      if (p.taskQuery !== undefined) {
        if (query && !row.some(v=>String(v??"").toLocaleLowerCase().includes(query))) continue;
        if (++matches > (p.live.limit ?? 200)) continue;
      }
      rows.push(projection ? projection.map((col) => row[col] ?? null) : row);
      indices.push(index);
    } catch (error) {
      fail(`Row ${index + 1}${subject ? ", " + subject : ""}: ${error.message}`);
    }
  }
  return { columns: projection ? [...p.columns] : columns, rows, indices,
    ...(p.taskQuery !== undefined && {matches}) };
}

function chartData(p, env) {
  if (!p.source) {
    const series = (p.series ?? []).map((s) => {
      if (s.values.length > MAX_POINTS) fail(`Charts support ${MAX_POINTS} points per series. Filter or aggregate the data.`);
      return { ...s, values: s.values.map((v) => numeric(formulaValue(v, env))) };
    });
    return { ...p, series };
  }
  const { columns, rows, indices } = env.table(p.source);
  const x = columnIndex(columns, p.x);
  const method = p.aggregate || "none";
  if (!["none", "count", "sum", "mean"].includes(method)) fail("Choose none, count, sum or mean.");
  const names = method === "count" ? ["Count"] : p.y;
  if (!names?.length || names.length > 8) fail("Choose one to eight y columns, or aggregate by count.");
  const ys = method === "count" ? [] : names.map((name) => columnIndex(columns, name));
  const groups = new Map();
  env.spend(rows.length * names.length);
  rows.forEach((row, i) => {
    const label = String(row[x] ?? "");
    const key = method === "none" ? i : label;
    if (!groups.has(key)) {
      if (groups.size >= MAX_POINTS) fail(`Over ${MAX_POINTS} chart points. Filter rows or aggregate by a category.`);
      groups.set(key, { label, indices: [], sums: ys.map(() => 0) });
    }
    const group = groups.get(key);
    group.indices.push(indices[i]);
    ys.forEach((col, j) => {
      try {
        group.sums[j] = finite(group.sums[j] + numeric(row[col]));
      } catch (error) {
        fail(`${p.source}.${columns[col]}, row ${indices[i] + 1}: ${error.message}`);
      }
    });
  });
  const data = [...groups.values()];
  return {
    ...p,
    labels: data.map((g) => g.label),
    sourceIndices: data.map((g) => g.indices),
    series: names.map((name, j) => ({
      name,
      ...(p.series?.[j]?.color ? { color: p.series[j].color } : {}),
      values: data.map((g) => method === "count" ? g.indices.length : g.sums[j] / (method === "mean" ? g.indices.length : 1)),
    })),
  };
}

function formulaValue(v, env) {
  return typeof v === "string" && v.startsWith("=") ? bind(v.slice(1), env)() : v;
}

function interpolate(text, env) {
  if (!text?.includes("{{")) return text;
  let inserted = 0, count = 0;
  return text.replace(INLINE, (_, formula, offset) => {
    if (++count > 128) fail("Use at most 128 inline expressions per block.");
    const value = String(bind(formula, env, [], offset + 2)() ?? "");
    inserted += value.length;
    if (inserted > 32768) fail("Inline expressions added too much text. Shorten the inputs.");
    env.spend(value.length);
    return value;
  });
}

/** Calculate a normalized document. Outputs use null-prototype dictionaries so
 * imported ids like "constructor" cannot shadow built-in properties. */
export function calculate(doc) {
  const blocks = new Map(doc.blocks.map((b) => [b.id, b]));
  const [values, errors, deps, resolved, tables] = Array.from({ length: 5 }, () => Object.create(null));
  const path = [], trends = [], conditions = [];
  let budget = 4000000;
  function read(id) {
    const block = blocks.get(id);
    if (!block) fail(`Unknown input '${id}'. Use a block id or an available column name.`);
    visit(block);
    if (errors[id]) fail(`${id}: ${errors[id]}`);
    if (tables[id]) return tables[id];
    if (TEXT_TYPES.has(block.type)) return resolved[id].text;
    if (Object.hasOwn(values, id)) return values[id];
    fail(`'${id}' has no value. Reference a control, stat, table or text block.`);
  }
  function visit({ id, type, props: p }) {
    if (path.includes(id)) fail(`Circular reference: ${path.slice(path.indexOf(id)).concat(id).join(" → ")}.`);
    if (resolved[id]) return;
    if (path.length >= 96) fail("Dependency chain is too deep. Simplify the links between blocks.");
    path.push(id);
    const links = new Set();
    // A single bad formula must leave headroom for independent blocks.
    let blockBudget = 2000000;
    function spend(amount) {
      if (amount > budget || amount > blockBudget) fail("Calculation limit reached. Reduce the number of derived cells or simplify formulas.");
      blockBudget -= amount;
      budget -= amount;
    }
    const env = {
      spend, read, deps: links,
      table(source) {
        links.add(source);
        read(source);
        if (!tables[source]) fail(`Source '${source}' isn't a table.`);
        return tables[source];
      },
    };
    try {
      let props = { ...p };
      if (type === "control") values[id] = scalar(p.value);
      else if (type === "stat") {
        const formula = !p.literal && typeof p.value === "string" && p.value.startsWith("=");
        const value = formula ? formulaValue(p.value, env) : p.value;
        if (formula && typeof value === "string") spend(value.length);
        props.value = (p.prefix || "") + formatted(value, p.format) + (p.suffix || "");
        // Keep the visual precision and leading zeros of a typed literal.
        // Only unambiguous decimals should become numbers downstream.
        const parsed = !formula && typeof value === "string" ? parseCell(value) : value;
        values[id] = typeof parsed === "number" ? parsed : value;
        if (p.trend?.startsWith("=")) trends.push({id,env});
      } else if (type === "table") {
        const table = tableData(p, env);
        tables[id] = table;
        const formats = { ...(p.source && resolved[p.source]?.formats), ...p.formats };
        props = { ...p, columns: table.columns, rows: table.rows, formats };
      } else if (type === "chart") props = chartData(p, env);
      else if (TEXT_TYPES.has(type) && !p.literal) props.text = interpolate(p.text, env);
      if (p.when) conditions.push({id,env,when:p.when});
      resolved[id] = props;
    } catch (error) {
      errors[id] = String(error.message).slice(0, 320);
      resolved[id] = { ...p };
    } finally {
      deps[id] = [...links];
      path.pop();
    }
  }
  for (const block of doc.blocks) visit(block);
  // Arrows are display calculations. A figure may use its own value or a
  // variance calculated from it, without introducing a value cycle. Collect
  // errors separately so a broken arrow cannot invalidate another figure.
  const trendErrors = Object.create(null);
  for (const {id,env} of trends) {
    const props = resolved[id];
    try {
      const direction = formulaValue(props.trend, env);
      if (typeof direction === "number") props.trend = direction > 0 ? "up" : direction < 0 ? "down" : "flat";
      else if (["up","down","flat"].includes(direction)) props.trend = direction;
      else fail("Use a number or 'up', 'down' or 'flat'.");
    } catch (error) {
      props.trend = "flat";
      trendErrors[id] = ("Trend: " + error.message).slice(0,320);
    }
    env.deps.delete(id);
    deps[id] = [...env.deps];
  }
  Object.assign(errors,trendErrors);
  const hidden = new Set();
  for (const {id,env,when} of conditions) {
    try {
      if (!when.startsWith("=")) fail("Visibility requires a formula starting with =.");
      if (!formulaValue(when,env)) hidden.add(id);
      env.deps.delete(id);
      deps[id] = [...env.deps];
    } catch (error) { errors[id] = ("Visibility: " + error.message).slice(0,320); }
  }
  return { values, errors, deps, resolved, tables, hidden };
}


// Duplication rewrites parsed references by source span. Plain words, quoted
// strings, row-local columns and formatting must survive a copy verbatim.
export function remapProps(type, props, idMap, sourceColumns = []) {
  const p = structuredClone(props);
  const rename = (id) => Object.hasOwn(idMap, id) ? idMap[id] : id;
  function rewrite(source, columns = []) {
    if (!source) return source;
    const prefix = source.match(/^\s*=?/)[0];
    let formula = source.slice(prefix.length), refs;
    try {
      refs = parse(formula).refs;
    } catch {
      return source; // Keep unfinished expressions editable.
    }
    for (const ref of refs.reverse()) {
      if (localRef(ref, columns)) continue;
      const id = rename(ref.id);
      if (id === ref.id) continue;
      const name = IDENT.test(id) && !KEYWORD.test(id) ? id : "[" + id.replaceAll("]", "]]") + "]";
      const force = !ref.global && !ref.column && columns.includes(id) ? "$" : "";
      formula = formula.slice(0, ref.start) + force + name + formula.slice(ref.end);
    }
    return prefix + formula;
  }
  const value = (v) => typeof v === "string" && v.startsWith("=") ? rewrite(v) : v;
  if (p.when) p.when=value(p.when);
  for (const spec of [p.run,p.live,p.live?.run,p.live?.extra]) {
    for (const binding of Object.values(spec?.params??{})) {
      if (binding?.control) binding.control=rename(binding.control);
    }
  }
  if (type === "stat" && !p.literal) p.value = value(p.value);
  if (type === "stat" && p.trend) p.trend = value(p.trend);
  if (TEXT_TYPES.has(type) && !p.literal && p.text) p.text = p.text.replace(INLINE, (_, expr) => "{{" + rewrite(expr) + "}}");
  if (type === "chart") {
    if (p.target) p.target = rename(p.target);
    for (const s of p.series ?? []) s.values = s.values.map(value);
  }
  if (type === "table") {
    const cols = [...(p.source && sourceColumns.length ? sourceColumns : p.columns ?? [])];
    for (const col of p.computed ?? []) {
      col.formula = rewrite(col.formula, cols);
      cols.push(col.name);
    }
    if (p.filter) p.filter = rewrite(p.filter, cols);
  }
  if ((type === "table" || type === "chart") && p.source) p.source = rename(p.source);
  return p;
}

// -------------------------- Dataset import -------------------------------

function parseCell(raw) {
  const v = raw.trim();
  if (v === "") return null;
  if (/^(true|false)$/i.test(v)) return v.toLowerCase() === "true";
  if (NUMBER.test(v) && !/^[+-]?0\d/.test(v)) {
    const n = Number(v);
    if (Number.isFinite(n) && (!Number.isInteger(n) || Number.isSafeInteger(n))) return n;
  }
  return raw;
}

function delimited(text, separator) {
  const matrix = [];
  let row = [], index = 0;
  const atBoundary = () => index === text.length || text[index] === separator || text[index] === "\r" || text[index] === "\n";
  while (index < text.length) {
    const start = index;
    let field = "";
    if (text[index] === '"') {
      index++;
      while (true) {
        const close = text.indexOf('"', index);
        if (close === -1) fail(`Unclosed quote in record ${matrix.length + 1}.`);
        field += text.slice(index, close);
        index = close + 1;
        if (text[index] !== '"') break;
        field += '"';
        index++;
      }
      while (text[index] === " ") index++;
      if (!atBoundary()) {
        fail(`Unexpected text after a closing quote in record ${matrix.length + 1}.`);
      }
    } else {
      while (!atBoundary()) {
        if (text[index] === '"') fail(`Unexpected quote in record ${matrix.length + 1}. Double quotes inside a quoted field.`);
        index++;
      }
      field = text.slice(start, index);
    }
    if (row.length || index !== start) row.push(matrix.length ? parseCell(field) : field);
    if (text[index] === separator) {
      // Preserve leading, intermediate and trailing empty cells.
      if (row.length === 0) row.push(matrix.length ? null : "");
      if (row.length >= MAX_COLUMNS) fail(`Use at most ${MAX_COLUMNS} columns.`);
      index++;
      if (index < text.length) continue;
      row.push(matrix.length ? null : "");
    } else {
      if (text[index] === "\r") index++;
      if (text[index] === "\n") index++;
    }
    if (!row.length) continue;
    if (matrix.length && row.length !== matrix[0].length) {
      fail(`Record ${matrix.length + 1} has ${row.length} cells. Expected ${matrix[0].length}.`);
    }
    checkSize(matrix.length, row.length);
    matrix.push(row);
    row = [];
  }
  return { columns: matrix.shift(), rows: matrix };
}

function jsonData(text) {
  let obj;
  try {
    obj = JSON.parse(text);
  } catch {
    fail("Invalid JSON. Supply an array of records, a header matrix, or {columns, rows}.");
  }
  if (obj && !Array.isArray(obj) && Array.isArray(obj.rows)) return obj;
  if (!Array.isArray(obj) || !obj.length) fail("Use a nonempty array of records or a table with columns and rows.");
  if (Array.isArray(obj[0])) return { columns: obj[0], rows: obj.slice(1) };
  const names = new Set();
  for (const row of obj) {
    if (!row || typeof row !== "object" || Array.isArray(row)) fail("Use one JSON object per row.");
    for (const key of Object.keys(row)) names.add(key);
    checkSize(obj.length, names.size);
  }
  const columns = [...names];
  const rows = obj.map((r) => columns.map((key) => Object.hasOwn(r, key) ? r[key] : null));
  return { columns, rows };
}

/** Import CSV/TSV or JSON as literal data. An equals sign in an imported
 * cell is text, never an expression. Caller also enforces document limits. */
export function parseData(text, format = "auto") {
  if (typeof text !== "string" || text.length > 8 * 1024 * 1024 || new TextEncoder().encode(text).length > 8 * 1024 * 1024) fail("Supply a text dataset up to 8 MiB.");
  const source = text.replace(/^\uFEFF/, "");
  let mode = format.toLowerCase();
  if (mode === "auto") mode = /^\s*[\[{]/.test(source) ? "json" : "csv";
  if (!["csv", "tsv", "json"].includes(mode)) fail("Use csv, tsv or json format.");
  const { columns, rows } = mode === "json" ? jsonData(source) : delimited(source, mode === "tsv" ? "\t" : ",");
  if (!Array.isArray(columns) || !columns.length) fail("Add a header row with column names.");
  checkSize(rows.length, columns.length);
  const headers = columns.map((col, i) => {
    if (typeof col !== "string" || !col.trim()) fail(`Give column ${i + 1} a name.`);
    return col.trim();
  });
  if (new Set(headers).size !== headers.length) fail("Use unique column names.");
  rows.forEach((row, i) => {
    if (!Array.isArray(row) || row.length !== headers.length) fail(`Row ${i + 1} must contain ${headers.length} cells.`);
    for (const v of row) {
      if (v !== null && typeof v !== "string" && typeof v !== "boolean" && !Number.isFinite(v)) {
        fail(`Row ${i + 1} contains a nested value or a nonfinite number. Use text, numbers, booleans or null.`);
      }
    }
  });
  return { columns: headers, rows };
}
