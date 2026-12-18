import { block, colors, field, lead, section, select, slider, stat, text } from "./blocks.js";
import { ferry } from "./plates.js";

export const route = {
  id: "ferry",
  title: "The island line",
  category: "Business simulation",
  description: "Price a crossing, set the timetable and see which months pay for winter.",
  theme: { accent: "#00627c", text: "#103749", background: "#fbfdfc", surface: "#e5f2f4", radius: 8, maxWidth: 1050 },
  blocks: [
    ...lead("The island line", "Kyst Ferries · Synthetic operating model",
      "A boat with 72 seats serves one island all year. Can you carry **150,000 passengers** and still earn a **10% margin**? Start with the fare.",
      ferry, "A small passenger ferry crossing a band of reflected sunlight."),
    slider("fare", "One-way fare", 10, 6, 20, 1, " €"),
    slider("sailings", "Crossings per day", 10, 6, 18, 2),
    select("market", "Passenger demand", "Expected", ["Down 20%", "Expected", "Up 25%"]),
    stat("riders", "Passengers per year", "SUM(plan.Sold)", "integer"),
    stat("profit", "Operating profit", "SUM(plan.Net)", "integer", 4, { prefix: "€" }),
    stat("margin", "Operating margin", "IF(revenue > 0, profit / revenue, 0)", "percent"),
    text("verdict",
      "**{{IF(riders >= 150000, IF(margin >= 0.1, 'Both targets met.', 'Too little margin.'), IF(margin >= 0.1, 'Too few passengers.', 'Both targets missed.'))}}** {{IF(SUM(plan.Wanted) > riders, 'Some sailings sell out. Extra crossings serve more passengers but run through winter too.', 'Every passenger fits. Try fewer crossings and watch the winter costs.')}}"),
    block("cashflow", "chart", {
      kind: "bar", title: "Monthly operating profit (€)", height: 236,
      source: "plan", x: "Month", y: ["Net"], series: colors("#00718a"),
    }, 6),
    block("season", "chart", {
      kind: "line", title: "Seasonal demand and tickets sold", height: 236,
      source: "plan", x: "Month", y: ["Wanted", "Sold"], series: colors("#be5629", "#00718a"),
    }, 6),
    section("costs", "What if the port raises its fees?"),
    slider("overhead", "Crew, lease and insurance per month", 65000, 40000, 90000, 2500, " €", 5),
    slider("crossing", "Energy and port fees per crossing", 145, 90, 230, 5, " €", 4),
    block("surcharge", "control", { kind: "toggle", label: "Add €35 per crossing", value: false }, 3),
    stat("revenue", "Ticket sales", "SUM(plan.Sales)", "integer", 4, { prefix: "€" }),
    stat("expenses", "Operating expenses", "SUM(plan.Cost)", "integer", 4, { prefix: "€" }),
    stat("occupancy", "Seats filled", "riders / (72 * sailings * SUM(plan.Days))", "percent"),
    text("method",
      "The **Daily** column estimates passengers per day at €11. Each €1 above that price removes 6.5% of baseline demand, and each €1 below adds 6.5%. The market scenario scales that estimate. Sales stop at 72 passengers per crossing. Every ticket costs €1 to process.\n\nEdit a month’s daily estimate below to test a local event. The model assumes even demand across departures within that month."),
    block("plan", "table", {
      caption: "Route budget · ticket sales, costs and net profit in euros",
      columns: ["Month", "Days", "Daily"],
      rows: [
        ["Jan", 31, 175], ["Feb", 28, 195], ["Mar", 31, 260], ["Apr", 30, 335],
        ["May", 31, 505], ["Jun", 30, 685], ["Jul", 31, 945], ["Aug", 31, 805],
        ["Sep", 30, 530], ["Oct", 31, 360], ["Nov", 30, 230], ["Dec", 31, 275],
      ],
      computed: [
        field("Wanted", "ROUND(Days * Daily * (1 - (fare - 11) * 0.065) * IF(market == 'Down 20%', 0.8, IF(market == 'Up 25%', 1.25, 1)))"),
        field("Sold", "MIN(Wanted, Days * sailings * 72)"),
        field("Sales", "Sold * fare"),
        field("Cost", "overhead + Days * sailings * (crossing + IF(surcharge, 35, 0)) + Sold"),
        field("Net", "Sales - Cost"),
      ],
    }),
  ],
};
