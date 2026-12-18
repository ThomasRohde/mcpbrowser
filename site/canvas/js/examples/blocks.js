// Construction helpers produce the same plain block objects as a WebMCP add.
// The examples have no runtime hooks. All behavior travels in the document.
export const block = (id, type, props, span = 12, style = {}) => ({ id, type, props, span, style });
export const text = (id, text, span, style) => block(id, "text", { text }, span, style);
export const section = (id, text, eyebrow = "") => block(id, "heading", { text, level: 2, eyebrow });
export const image = (id, src, alt, span) => block(id, "image", { src, alt }, span);
export const field = (name, formula) => ({ name, formula });
export const slider = (id, label, value, min, max, step, unit = "", span = 4) =>
  block(id, "control", { label, kind: "slider", value, min, max, step, unit }, span);
export const select = (id, label, value, options, span = 4) =>
  block(id, "control", { label, kind: "select", value, options }, span);
export const stat = (id, label, value, format, span = 4, extra) =>
  block(id, "stat", { label, value: "=" + value, format, ...extra }, span);
export const colors = (...hex) => hex.map(color => ({ color, values: [] }));

export function lead(title, eyebrow, copy, src, alt, style = {}, imageFirst = false) {
  const intro = [
    block("intro", "group", { layout: "grid" }, imageFirst ? 8 : 7),
    { ...block("headline", "heading", { text: title, eyebrow, level: 1 }, 12, { size: 48, ...style }), parent: "intro" },
    { ...text("brief", copy, 12, { size: 17 }), parent: "intro" },
  ];
  const art = image("cover", src, alt, imageFirst ? 4 : 5);
  return imageFirst ? [art, ...intro] : [...intro, art];
}
