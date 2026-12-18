import { block, colors, field, lead, section, select, stat, text } from "./blocks.js";
import { covers } from "./plates.js";

const ink = "#45329c", sun = "#c1491c";
export const experiment = {
  id: "signal",
  title: "Which cover won?",
  category: "Data exploration",
  description: "Investigate an apparent winner that loses in every audience segment.",
  theme: { accent: ink, text: "#281c44", background: "#fdfbff", surface: "#f1ecf8", radius: 7, maxWidth: 1050 },
  blocks: [
    ...lead("Which cover won?", "Edition 19 · Synthetic reader data",
      "Ten thousand people saw one of two magazine covers. We measured who opened the issue. Choose a channel on the chart and watch the lead change hands.",
      covers, "The violet Ink cover with nested ellipses and the orange Sun cover with a seascape.", { font: "serif", weight: 500, size: 52 }),
    select("channel", "Traffic channel", "All", ["All", "Newsletter", "Search", "Social"], 3),
    { ...stat("inkRate", "Ink · open rate", "IF(SUM(view.[Ink views]), SUM(view.[Ink opens]) / SUM(view.[Ink views]), 0)", "percent", 3), style: { color: ink } },
    { ...stat("sunRate", "Sun · open rate", "IF(SUM(view.[Sun views]), SUM(view.[Sun opens]) / SUM(view.[Sun views]), 0)", "percent", 3), style: { color: sun } },
    stat("lead", "Gap in points", "100 * ABS(inkRate - sunRate)", "number", 3),
    block("rates", "chart", {
      kind: "bar", title: "Opens per 100 views", height: 224,
      source: "sample", x: "Channel", y: ["Ink", "Sun"], target: "channel", series: colors(ink, sun),
    }, 6),
    block("audience", "chart", {
      kind: "stacked", title: "Audience split by cover", height: 224,
      source: "view", x: "Channel", y: ["Ink views", "Sun views"], series: colors(ink, sun),
    }, 6),
    text("finding",
      "**{{IF(lead == 0, 'A tie', IF(inkRate > sunRate, 'Ink leads', 'Sun leads'))}}** across {{SUM(view.[Ink views]) + SUM(view.[Sun views])}} views. {{IF(channel == 'All', 'Look at the newsletter audience. Readers there are more likely to open either cover, but one design reached many more of them.', 'Check the other channels, then switch to All. Does the same cover still win?')}}",
      12, { background: "#f1ecf8", padding: "md" }),
    section("weighting", "Give both covers the same audience"),
    text("reason",
      "The pooled rates give each view equal weight. That mixes the effect of the cover with the effect of where it appeared. Try a second comparison. Give **each channel one third** of each cover’s audience, regardless of the filter above."),
    stat("balancedInk", "Ink · equal mix", "AVERAGE(sample.Ink) / 100", "percent", 3),
    stat("balancedSun", "Sun · equal mix", "AVERAGE(sample.Sun) / 100", "percent", 3),
    text("conclusion",
      "**{{IF(balancedInk == balancedSun, 'A tie', IF(balancedInk > balancedSun, 'Ink leads', 'Sun leads'))}} with equal weights.** A pooled result that reverses within every group is Simpson’s paradox. Randomize both covers within each channel to test the design itself.", 6),
    block("sample", "table", {
      caption: "Editable observations · the last two columns calculate opens per 100 views",
      columns: ["Channel", "Ink views", "Ink opens", "Sun views", "Sun opens"],
      rows: [["Newsletter", 2800, 336, 500, 75], ["Search", 1500, 90, 1600, 112], ["Social", 700, 14, 2900, 87]],
      computed: [
        field("Ink", "IF([Ink views], 100 * [Ink opens] / [Ink views], 0)"),
        field("Sun", "IF([Sun views], 100 * [Sun opens] / [Sun views], 0)"),
      ],
    }),
    block("view", "table", {
      caption: "Rows used for the selected channel", source: "sample", collapsed: true,
      columns: ["Channel", "Ink views", "Ink opens", "Sun views", "Sun opens"],
      filter: "channel == 'All' || Channel == channel",
    }),
  ],
};
