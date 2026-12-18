import { block, lead, section, slider, stat, text } from "./blocks.js";
import { studio } from "./plates.js";

const script = { font: "serif", size: 21 };
const aside = { size: 14, color: "#863827", weight: 600 };
const spoken = id => `WORDS(${id}) * 60 / pace`;

// Each movable card keeps its own projected running time. Drafts affect the
// forecast, while the actual clock still follows the chosen script above.
const takes = [
  ["usher", "Usher", "#f7e7b6", "Two dots dance on the ceiling. The usher’s keys are catching the light as she walks the aisle. Mara gives her the smallest bow."],
  ["father", "Father", "#f9d5c6", "Mara peels an orange. In the front row, her father blinks his torch twice. She leans out of the booth and waves."],
  ["children", "Children", "#e7dff4", "Two pinpricks of light rise from the aisle. The children have come back with torches, ready to change the reel."],
];

const cards = takes.flatMap(([id, title, background, copy], i) => [
  {
    ...block(id, "group", { layout: "grid" }, 4, { background, padding: "sm" }),
    parent: "alternates", box: { x: i * 4, y: 0, h: 7 },
  },
  {
    ...text(id + "_time", `**${title}** · {{ROUND(runtime + (WORDS(${id}_copy) - WORDS(closing)) * 60 / pace, 1)}} s`, 12, { size: 14 }),
    parent: id,
  },
  { ...text(id + "_copy", copy, 12, { size: 15, font: "serif" }), parent: id },
]);

export const edit = {
  id: "air",
  title: "Ninety seconds to air",
  category: "Co-editing challenge",
  description: "Cut a radio story with an agent. Every word buys or spends time on the clock.",
  theme: { accent: "#af3125", text: "#35212c", background: "#fff9f3", surface: "#f7e8df", radius: 4, maxWidth: 1000 },
  blocks: [
    ...lead("Ninety seconds to air", "Radio desk · Fictional production exercise",
      "The slot is fixed. The script runs long. Open the notes, then ask an agent to propose a shorter middle or cut the copy yourself. The clock follows every edit.",
      studio, "A film countdown beside a sound waveform and a red playhead.", { size: 46, weight: 700 }, true),
    stat("runtime", "Estimated running time", "(WORDS(opening) + WORDS(middle) + WORDS(closing)) * 60 / pace + 5 + projector + quiet + 6", "number", 4, { suffix: " s" }),
    stat("budget", "Words available in the middle", "MAX(0, FLOOR((90 - 5 - projector - quiet - 6) * pace / 60) - WORDS(opening) - WORDS(closing))", "integer"),
    stat("count", "Words in the middle", "WORDS(middle)", "integer"),
    text("desk",
      "**{{IF(runtime > 90, 'Over time', IF(runtime == 90, 'On time', 'Under time'))}}** · {{ROUND(ABS(90 - runtime), 2)}} s from target. {{IF(runtime > 90, 'Keep the opening and closing intact. Cut the changeover scene first.', IF(runtime == 90, 'Read it aloud once before recording.', 'Use the spare time to let the projector run.'))}}",
      12, { background: "#f7e8df", padding: "sm" }),
    slider("pace", "Reading pace", 120, 100, 160, 5, " wpm"),
    slider("projector", "Projector sound", 8, 2, 15, 1, " s"),
    slider("quiet", "Silence before close", 4, 1, 6, 1, " s"),
    section("story", "The last reel", "Sunday feature · The Rialto"),
    text("firstCue", "Station ident · 5 s\nOpening · {{WORDS(opening)}} words", 3, aside),
    text("opening", "Mara Voss unlocks a room that smells of hot dust and oranges. The dust is from the projector. The oranges are hers. Tonight she is threading the last reel the Rialto will ever show.", 9, script),
    text("secondCue", "Projector · {{projector}} s\nChangeover · {{count}} words", 3, aside),
    text("middle", "For thirty years Mara has watched for two little circles in the corner of the screen. The first is a warning. At the second she switches projectors, carrying the audience from one reel to the next without losing a frame. Once, during a snowstorm, a whole room of children applauded the change. They had been told about the circles. She remembers laughing so hard she nearly missed the next one. Tomorrow the films arrive on a drive the size of her hand.", 9, script),
    text("thirdCue", "Silence · {{quiet}} s\nClose · {{WORDS(closing)}} words", 3, aside),
    text("closing", "When the house lights come up, she stays in the booth. She peels her last orange in a single strip. Downstairs, somebody has stayed through the credits. Two white dots of light blink up at her from the aisle.", 9, script),
    block("cues", "chart", {
      title: "Cue lengths in playback order · seconds", kind: "bar", height: 194,
      labels: ["Ident", "Opening", "Projector", "Changeover", "Silence", "Close", "Credits"],
      series: [{ name: "Seconds", values: [5, "=" + spoken("opening"), "=projector", "=" + spoken("middle"), "=quiet", "=" + spoken("closing"), 6] }],
    }),
    text("handoff", "**Producer’s handoff** · The station ident takes five seconds and recorded credits take six. Cues play in sequence. Timing counts words separated by whitespace. Read the piece aloud to check the pauses."),
    section("ideas", "Three ways to end it"),
    text("try", "Each card shows the full running time if its copy replaces the close. Edit a draft or drag your favourite to the left. To use it, paste the paragraph into the script or ask an agent to propose the change."),
    block("alternates", "group", { layout: "board" }),
    ...cards,
  ],
  threads: [
    {
      id: "cut", target: "middle", actor: "example", at: 1797408000000, resolved: false,
      text: "Propose a cut to fit the current middle word budget. Keep the cue marks, the children’s applause and the switch to digital. Keep the opening, ending and clock settings as they are.",
    },
    {
      id: "echo", target: "closing", actor: "example", at: 1797408060000, resolved: false,
      quote: "Two white dots of light blink up at her from the aisle.",
      text: "Compare the three endings on the board. Which one best explains the lights and echoes an earlier scene? Reply here before changing the script.",
    },
    {
      id: "timing", target: "cues", actor: "example", at: 1797408120000, resolved: false,
      text: "After the producer accepts a cut, total the seven cues. Leave the next editor a timing note with the remaining gap or overrun and one recommendation.",
    },
  ],
};
