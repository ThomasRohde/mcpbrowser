import { block, image, text } from "./blocks.js";
import { dawn, flood, kitchen, mile } from "./plates.js";

function frame(id, time, title, src, alt, copy) {
  const contents = [
    image(id + "_plate", src, alt),
    block(id + "_title", "heading", { text: title, eyebrow: time, level: id === "dawn" ? 1 : 2 }, 5,
      { font: "serif", size: 52, weight: 500 }),
    text(id + "_copy", copy, 7, { font: "serif", size: 22 }),
  ];
  return [
    block(id, "group", { layout: "grid", frame: true }),
    ...contents.map(child => ({ ...child, parent: id })),
  ];
}

export const journal = {
  id: "tide",
  title: "The borrowed road",
  category: "Illustrated story",
  description: "Follow the tide across a causeway in four scenes. Open Present to turn the pages.",
  theme: { accent: "#8e3927", text: "#1d2b45", background: "#fffaf0", surface: "#f6e8d5", radius: 0, maxWidth: 1110, density: "airy" },
  blocks: [
    ...frame("dawn", "08.08 · A short fiction", "The borrowed road",
      dawn, "A low island at sunrise. A pale causeway bends towards two houses and a stand of trees.",
      "Twice a day the sea lends us a road. For a few hours you can walk from our kitchen door to the mainland without getting your feet wet.\n\nFrom the window, the road looks like a piece of thread drawn almost tight."),
    ...frame("morning", "10.22 · Low water", "Forty-three",
      mile, "A child in a red coat rides towards a roadside sign bearing the number 43.",
      "As a child I would ride out to the sign at the edge of our village. It gave the population of our island. I could name everyone on it.\n\nWhen Dad saw my red coat turn for home he would put a second cup beside the stove."),
    ...frame("evening", "15.30 · Flood tide", "One fewer",
      flood, "Blue water covers the road. Only the striped tops of the posts show where it ran.",
      "Dad died in March. A man from the county comes today with a new sign wrapped in brown paper. He has a flask of coffee and half a packet of screws.\n\nBy the time he finds the right screwdriver, the road has gone."),
    ...frame("supper", "16.35 · High water", "Two cups",
      kitchen, "Two cups on the kitchen table. The new sign rests by the window, its number turned away.",
      "I ask him in for supper. He sets the sign against the wall, number facing in. Neither of us turns it round.\n\nFor the next four hours, I tell him, the old one is right."),
  ],
};
