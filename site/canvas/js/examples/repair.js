import { block, field, lead, section, select, slider, stat, text } from "./blocks.js";
import { repair } from "./plates.js";

// Keep the investment ledger and the initial map in sync by construction.
// Each later stage includes the stages before it.
const capabilities = [
  {
    id: "passport", label: "Product identity", group: "Intake", status: "Patchy", priority: "high",
    detail: "Stores can scan new labels only. Index nine seasons of archived styles so every technician can identify the fabric and zip.",
    owner: "Catalogue", stage: "Foundation", cost: 36,
  },
  {
    id: "triage", label: "Damage triage", group: "Intake", status: "Manual", priority: "high",
    detail: "Photos arrive in a shared inbox. Capture seam, lining and zip damage separately and estimate bench minutes before dispatch.",
    owner: "Stores", stage: "Foundation", cost: 21,
  },
  {
    id: "claims", label: "Warranty check", group: "Intake", status: "Stable", priority: "low",
    detail: "The store already checks proof of purchase. Reuse its eligibility result to waive charges without asking for a second receipt.",
    owner: "Care", stage: "Pilot", cost: 6,
  },
  {
    id: "parts", label: "Parts matching", group: "Workshop", status: "Missing", priority: "high",
    detail: "A shop cannot reserve a matching zip. Link style codes to stocked replacements and release a reservation when a repair is cancelled.",
    owner: "Supply", stage: "Foundation", cost: 48,
  },
  {
    id: "slots", label: "Bench capacity", group: "Workshop", status: "Patchy", priority: "high",
    detail: "Five repairers each keep a calendar. Pool time by skill and hold a slot only when the matching part is on hand.",
    owner: "Operations", stage: "Pilot", cost: 39,
  },
  {
    id: "estimate", label: "Repair quote", group: "Workshop", status: "Manual", priority: "medium",
    detail: "Customers phone for prices. Combine time and coverage into one total with a seven-day expiry.",
    owner: "Care", stage: "Pilot", cost: 18,
  },
  {
    id: "promise", label: "Return promise", group: "Customer", status: "Missing", priority: "high",
    detail: "A parcel scan is too late to plan a trip. Offer a collection date only after both a part and bench time are reserved.",
    owner: "Delivery", stage: "Pilot", cost: 32,
  },
  {
    id: "consent", label: "Quote approval", group: "Customer", status: "Manual", priority: "medium",
    detail: "Take approval on the same screen as the collection date. Retain the accepted price and terms with the job.",
    owner: "Digital", stage: "Pilot", cost: 16,
  },
  {
    id: "outcomes", label: "Wear feedback", group: "Customer", status: "Missing", priority: "low",
    detail: "Contact owners 90 days after collection. Feed failed repairs back to the pattern team by style and damage type.",
    owner: "Design", stage: "Follow-up", cost: 24,
  },
];

export const aftercare = {
  id: "repair",
  title: "A second life",
  category: "Strategy & architecture",
  description: "Trace a jacket through eight shops and one repair workshop. Decide what to fund first.",
  theme: { accent: "#226042", text: "#153e33", background: "#fbfcf5", surface: "#eaf1dd", radius: 5, maxWidth: 1110 },
  blocks: [
    ...lead("A second life", "Fieldwork · Fictional strategy and costs",
      "Eight shops want to offer jacket repairs in ten days. The workshop tracks zips by hand. Select a capability to see what the team needs before it can commit to a date.",
      repair, "A green jacket with a contrasting gold patch and a threaded needle.", { font: "serif", weight: 500, size: 56 }, true),
    block("capabilities", "diagram", {
      title: "Repair service · readiness and investment priority",
      nodes: capabilities.map(({ id, label, group, status, priority, detail }) => ({ id, label, group, status, priority, detail })),
      edges: [
        { from: "passport", to: "parts", label: "Style number" },
        { from: "triage", to: "parts", label: "Damaged component" },
        { from: "triage", to: "slots", label: "Bench minutes" },
        { from: "triage", to: "estimate", label: "Repair type" },
        { from: "claims", to: "estimate", label: "Eligibility" },
        { from: "parts", to: "promise", label: "Reserved part" },
        { from: "slots", to: "promise", label: "Available date" },
        { from: "estimate", to: "consent", label: "Agreed price" },
        { from: "estimate", to: "outcomes", label: "Job and repair type" },
      ],
    }),
    section("gates", "How far can we get?", "Funding review"),
    text("sequence", "Start with product identity, triage and parts. The pilot also funds workshop slots, quotes and customer commitments. Follow-up adds the wear study. Each stage includes the earlier work."),
    select("stage", "Fund through", "Pilot", ["Foundation", "Pilot", "Follow-up"]),
    slider("budget", "Budget (€ thousands)", 210, 80, 320, 5, "k", 4),
    stat("headroom", "Unallocated budget (€ thousands)", "budget - SUM(ledger.Funded)", "integer", 4, { suffix: "k" }),
    text("funding",
      "**{{stage}} costs €{{SUM(ledger.Funded)}}k.** {{IF(headroom < 0, 'This exceeds the budget. Revisit scope before promising dates.', IF(stage == 'Foundation', 'The team can identify and reserve parts. Wait for the pilot before offering a date.', 'Funding covers the service. Test the return promise with one store first.'))}}"),
    block("ledger", "table", {
      caption: "Investment by stage · estimates in thousands of euros",
      columns: ["Capability", "Lead", "Stage", "Cost"],
      rows: capabilities.map(c => [c.label, c.owner, c.stage, c.cost]),
      computed: [field("Funded", "IF(Stage == 'Foundation' || stage == 'Follow-up' || (stage == 'Pilot' && Stage == 'Pilot'), Cost, 0)")],
    }),
    section("schedule", "A test before the rollout"),
    block("roadmap", "timeline", {
      title: "Full roadmap if approved · 2027",
      items: [
        { label: "Catalogue + triage", start: "2027-01-04", end: "2027-01-29", group: "Foundation", detail: "Match archived labels against 40 damaged jackets and agree a short intake form." },
        { label: "Parts reservation", start: "2027-02-01", end: "2027-02-26", group: "Foundation", detail: "Pass if 38 of the 40 test jobs reserve the right part without a call." },
        { label: "Slots + estimates", start: "2027-03-01", end: "2027-03-26", group: "Pilot", detail: "Publish workshop calendars and agreed prices. Confirm warranty waivers." },
        { label: "One-store trial", start: "2027-03-29", end: "2027-04-23", group: "Pilot", detail: "Collect 20 paid or warranty-approved jobs. Record the collection date and cost." },
        { label: "Rollout decision", start: "2027-04-26", group: "Pilot", detail: "Expand to all eight stores only if 18 of 20 pilot jobs were ready in ten days." },
        { label: "Wear survey", start: "2027-06-27", end: "2027-07-22", group: "Follow-up", detail: "Ask each trial customer about the repair 90 days after collection." },
      ],
    }),
    text("gate", "**Rollout rule** · Require at least 18 of 20 jobs back in ten days. Review every miss against the map before expanding beyond the pilot shop."),
  ],
};
