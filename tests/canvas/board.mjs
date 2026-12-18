// Synthetic board for the browser, offline reader and native WebMCP tests.
// This fixture never reads anyone's locally saved document or comments.
import { block, colors, field, section, select, slider, text } from "../../site/canvas/js/examples/blocks.js";

const rows = [
  ["Mill Lane", "Harbour", 252, 5800, 62000, .62],
  ["Pier House", "Harbour", 315, 6500, 74000, .65],
  ["Orchard St", "Market", 238, 5100, 46000, .61],
  ["Town Hall", "Market", 278, 6200, 55400, .64],
  ["The Arcade", "Market", 228, 4900, 52500, .62],
  ["West Park", "Uptown", 215, 4750, 41500, .66],
  ["Station Rd", "Uptown", 306, 6800, 77600, .64],
  ["Bell Court", "Uptown", 194, 4500, 38500, .61],
];
const green = "#185548", amber = "#b65026";
const card = {padding:"md", background:"#eeeee5"};
const chart = (id,kind,title,x,y,extra={},span=6) => block(id,"chart",{
  title, kind, source:"sites", x, y, height:232, series:colors(...[green,amber].slice(0,y.length)), ...extra,
},span);
const risk = (id,x,title,copy) => ({
  ...text(id,"**"+title+"**\n\n"+copy,4,{padding:"md",border:true,background:"#fffdf8"}),
  parent:"risks",box:{x,y:0,h:7},
});
const bean = "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 185">
  <rect width="480" height="185" fill="#ecdbc1"/><circle cx="241" cy="93" r="80" fill="#b65026"/>
  <ellipse cx="240" cy="93" rx="45" ry="64" fill="#40281f" transform="rotate(42 240 93)"/>
  <path d="M183 137C232 128 218 53 294 49" stroke="#ecdbc1" fill="none" stroke-width="6"/>
  <path d="M-20 177Q0 21 148 18Q128 148-20 177 M500 14Q468 173 330 174Q342 44 500 14" fill="#185548"/>
  <path d="M-5 160L115 44 M365 148L485 38" stroke="#ecdbc1" stroke-width="3"/>
</svg>`);

export const board = {
  title:"Harbour Roast · Site review",
  theme:{background:"#fffdf8",surface:"#eff1e9",text:"#242e29",accent:green,radius:10,maxWidth:1200,density:"compact"},
  css:".cv-stat-label { letter-spacing: .06em }",
  blocks:[
    block("headline","heading",{text:"Where should we open next?",level:1,eyebrow:"Harbour Roast    /    Investment committee    ·    Illustrative figures"},12,{font:"serif",size:49}),
    text("brief","Compare eight leases. Start with a rent ceiling, then try shorter weeks or a different cup price. We need **€3,000 monthly profit per site**."),
    slider("ceiling","Monthly rent ceiling",6500,4500,9000,100,"€"),
    block("price","control",{kind:"number",label:"Price per cup",value:4.2,min:1,max:10,step:.1,unit:"€"},4),
    select("region","Region","All",["All","Harbour","Market","Uptown"]),
    slider("labour","Staff per site",9800,7000,14000,100,"€"),
    block("opening","control",{kind:"date",label:"First opening",value:"2027-06-01"},4),
    block("weekdays","control",{kind:"toggle",label:"Weekdays only",value:false},4),
    block("sales","stat",{label:"Monthly sales",value:"=SUM(shortlist.Sales)",format:"eur"},4,card),
    block("profit","stat",{label:"Monthly profit",value:"=SUM(shortlist.Profit)",format:"eur",trend:"=profit-3000*COUNT(shortlist)",delta:"Against target"},4,{...card,background:green,color:"#ffffff"}),
    block("margin","stat",{label:"Operating margin",value:"=IF(sales > 0, profit / sales, 0)",format:"percent"},4,card),
    section("comparison","The eight leases"),
    block("sites","table",{
      caption:"Site economics",columns:["Site","Region","Cups","Rent","Fit-out","Gross margin"],rows,
      computed:[
        field("Sales","ROUND(Cups * price * IF(weekdays,22,30),2)"),
        field("Profit","ROUND(Sales * [Gross margin] - Rent - labour,2)"),
        field("Payback","IF(Profit>0,ROUND([Fit-out]/Profit,1),'—')"),
      ],
      formats:{Rent:"eur","Gross margin":"percent",Sales:"eur",Profit:"eur"},
    },7),
    chart("ranking","bar","Monthly profit by site (€)","Site",["Profit"],{height:305},5),
    block("shortlist","table",{source:"sites",columns:["Site","Region","Rent","Sales","Profit","Payback"],caption:"Shortlist",collapsed:true,
      filter:"(region == 'All' || Region == region) && Rent <= ceiling"}),
    text("status","**{{COUNT(shortlist)}} sites** match the filters. Payback is in months. A dash means the site loses money or breaks even."),
    section("mix","How demand varies","Market comparison"),
    chart("regions","bar","Select a region to filter the shortlist","Region",["Profit"],{aggregate:"sum",target:"region"}),
    chart("activity","area","Daily cups by site","Site",["Cups"]),
    chart("quotes","scatter","Fit-out cost by daily cups","Cups",["Fit-out"]),
    chart("share","pie","Share of sales by region","Region",["Sales"],{aggregate:"sum"}),
    chart("fixed","stacked","First rent and fit-out by site (€)","Site",["Rent","Fit-out"],{},12),
    text("period","The model uses {{IF(weekdays,22,30)}} trading days per month. Fixed costs continue on closed days."),
    block("divide","divider",{}),
    section("launch","From lease to first cup","Delivery"),
    block("timeline","timeline",{title:"Illustrative launch schedule",items:[
      {label:"Landlord checks",start:"2027-02-01",end:"2027-03-01",progress:60},
      {label:"Build and fit-out",start:"2027-03-02",end:"2027-05-22",progress:0},
      {label:"Opening rehearsal",start:"2027-05-23",end:"2027-05-29",progress:0},
    ]}),
    block("supply","diagram",{title:"Supply chain",nodes:[
      {id:"farm",label:"Farm",detail:"Contracts and harvest dates"},
      {id:"roast",label:"Roastery",detail:"Reserve a third shift",priority:"high"},
      {id:"shop",label:"Coffee shop",detail:"Deliver twice a week"},
    ],edges:[{from:"farm",to:"roast"},{from:"roast",to:"shop"}]}),
    block("risks","group",{title:"Risks to resolve",layout:"board"}),
    risk("shift",0,"Capacity","Confirm whether another shift is needed before committing to a second site."),
    risk("summer",4,"Seasonality","Count weekday footfall outside the summer holidays."),
    risk("lease",8,"Lease terms","Confirm which landlord pays for the ventilation upgrade."),
    section("checks","Before signing"),
    block("tasks","list",{items:["Obtain a binding rent quote.","Count passing customers on a wet Tuesday.","Request the fit-out schedule."],ordered:true},6),
    block("advice","quote",{text:"The first lease should still work on a quiet morning.",cite:"Investment brief"},6),
    block("breath","spacer",{height:16}),
    section("appendix","Working assumptions","Appendix"),
    block("method","code",{code:"sales  = cups × price × trading days\nprofit = sales × gross margin − rent − staff",language:"text"},7),
    block("mark","image",{src:bean,alt:"Roasted coffee bean between two green leaves"},5),
    text("location","The proposed opening date is **{{opening}}**. The map is an optional reference. All site names and numbers are fictional."),
    block("mapLink","button",{href:"https://www.openstreetmap.org/",label:"Open Street Map",variant:"secondary"}),
    block("map","embed",{title:"Map reference",url:"https://www.openstreetmap.org/export/embed.html?bbox=12.4,55.6,12.7,55.75",height:235}),
    block("rule","divider",{}),
    block("caution","callout",{title:"Costs still to confirm",text:"Financing, tax and launch promotions are excluded.",tone:"info"}),
    text("decision","**Decision requested**  Approve a landlord meeting for the strongest site on the shortlist."),
    text("end","Harbour Roast  ·  End of site review"),
  ],
};
export const buildBoard = [
  {action:"title",value:board.title},
  {action:"theme",value:board.theme},{action:"css",value:board.css},
  ...board.blocks.map(b=>({action:"add",...b})),
  {action:"comment",target:"profit",text:"What happens if we add a third shift?"},
];
