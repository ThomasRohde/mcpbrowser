import { block, colors, field, lead, section, slider, stat, text } from "./blocks.js";
import { waves } from "./plates.js";

const mint = "#8debd9", peach = "#ffae91";
const amplitude = angle => `ROUND(SQRT(MAX(0, 1 + (strength/100)^2 + 2 * (strength/100) * COS(${angle} * PI()/180))), 4)`;

export const lesson = {
  id: "waves",
  title: "The vanishing wave",
  category: "Interactive lesson",
  description: "Move two waves out of step until they cancel, then bring them back.",
  theme: { mode: "dark", accent: mint, text: "#f2f6fc", background: "#0d1d35", surface: "#172e4a", radius: 8, maxWidth: 1060 },
  blocks: [
    ...lead("The vanishing wave", "Physics lab · Simulated motion",
      "At one point on a rope, two waves arrive together. One can erase the other. Move the phase slider until the **combined** line goes flat.",
      waves, "Mint and apricot traces of waves at different phases."),
    slider("phase", "Phase of the second wave", 120, 0, 360, 15, "°"),
    slider("strength", "Second wave height", 100, 0, 150, 5, "%"),
    slider("frequency", "Cycles per second", 3, 1, 5, 1, " Hz"),
    block("trace", "chart", {
      title: "Rope displacement over one second", kind: "line", height: 258,
      source: "samples", x: "Seconds", y: ["First", "Second", "Combined"],
      series: colors("#82a5dc", peach, mint),
    }),
    stat("peak", "Combined amplitude", amplitude("phase"), "number", 4),
    text("feedback",
      "**{{IF(peak == 0, 'Perfect cancellation.', IF(strength == 0, 'One wave remains.', IF(phase == 180, 'The waves are opposite, but unequal.', IF(phase == 0 || phase == 360, 'The crests line up.', 'The crests arrive at different times.'))))}}** {{IF(peak == 0, 'Now increase the frequency. The two waves still sum to zero at every instant.', IF(phase == 180, 'Match their heights at 100%.', 'A half turn puts each crest over a trough. Try 180° and equal heights.'))}}", 8),
    section("experiment", "What changes the height?"),
    text("explain",
      "At every instant, add the two signed displacements. At **0°** both waves push the same way. At **180°** they push in opposite directions. A full turn of **360°** returns to the start.\n\nSet the second wave to 50%. Even at half a turn, it can only cancel half the first wave. Try changing frequency. Only the spacing of the crests changes.", 6),
    block("envelope", "chart", {
      title: "Amplitude at each phase angle (°)", kind: "area", height: 206,
      source: "scan", x: "Angle", y: ["Amplitude"], series: colors(mint),
    }, 6),
    text("equation", "**Inside the model** · The first wave is sin(2πft). The second is a × sin(2πft + φ), where a is the height ratio, f is the frequency in hertz and φ is the phase in radians. The amplitude of their sum is √(1 + a² + 2a cos φ)."),
    block("samples", "table", {
      caption: "Displacement samples · one reading every 10 milliseconds", collapsed: true,
      columns: ["Seconds"], rows: Array.from({ length: 101 }, (_, i) => [i / 100]),
      computed: [
        field("First", "ROUND(SIN(2 * PI() * frequency * Seconds), 4)"),
        field("Second", "ROUND(strength/100 * SIN(2 * PI() * frequency * Seconds + phase * PI()/180), 4)"),
        field("Combined", "ROUND(First + Second, 4)"),
      ],
    }),
    block("scan", "table", {
      caption: "Amplitude by phase angle", collapsed: true,
      columns: ["Angle"], rows: Array.from({ length: 25 }, (_, i) => [i * 15]),
      computed: [field("Amplitude", amplitude("Angle"))],
    }),
  ],
};
