// A fictional dispatch desk with the same input mix and reference totals as
// the dashboard report. Keep each of the seven edit batches usable on its own.
import { block, colors, field, section, select, slider, text } from "../../site/canvas/js/examples/blocks.js";

const mint = "#61e1c4", apricot = "#ffb178", blue = "#86aeff", lilac = "#c8a9ff";
const palette = {Atlas:mint,Vale:lilac,Luma:apricot,Kite:blue};
const rows = [
  ["2026-10-05","Atlas","EMEA",6,9800],
  ["2026-10-20","Kite","APAC",2,14000],
  ["2026-10-28","Vale","EMEA",3,16087.5],
  ["2026-11-07","Luma","Americas",4,8377],
  ["2026-11-12","Atlas","APAC",4,9800],
  ["2026-11-23","Kite","Americas",5,14000],
  ["2026-12-03","Luma","EMEA",5,2387.5],
  ["2026-12-14","Vale","Americas",2,6419],
  ["2026-12-21","Luma","APAC",2,8377],
];
const arm = "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 360 112">
  <defs><pattern id="grid" width="12" height="12" patternUnits="userSpaceOnUse"><circle cx="6" cy="6" r="0.9" fill="#466168"/></pattern></defs>
  <rect width="360" height="112" fill="url(#grid)"/>
  <g stroke="#77a2a3" fill="none"><path d="M12 92H349M31 96H86M241 96H321M11 16h10m-5-5v10M339 16h10m-5-5v10"/>
  <rect x="217" y="77" width="119" height="15" rx="7"/><path d="M224 84H328" stroke-width="5" stroke-dasharray="3 5"/></g>
  <g fill="#173136" stroke="#61e1c4" stroke-width="3">
    <path d="M43 90v-8l13-10h48l13 10v8zM67 71V56h26v15z"/>
    <path d="M80 57 143 20 235 47" fill="none" stroke-width="16" stroke-linejoin="round"/>
    <circle cx="80" cy="57" r="15"/><circle cx="143" cy="20" r="14"/><circle cx="235" cy="47" r="10"/>
    <path d="m244 47 23-19h18m-9 0v9m-17 10v-6l8-5h19l7 5v6" fill="none"/>
  </g><g fill="#ffb178"><circle cx="80" cy="57" r="6"/><circle cx="143" cy="20" r="5"/>
  <path d="M264 45h24v22h-24z"/><path fill="#173136" d="M273 45h6v9l-3-2-3 2z"/></g>
</svg>`);
const card = {background:"#192e37",padding:"md"};
const metric = (id,label,value,format="eur",extra={}) => block(id,"stat",{label,value:"="+value,format,...extra},3,card);
const plot = (id,kind,title,props,span=6) => block(id,"chart",{kind,title,height:212,...props},span,{border:true,padding:"md"});
const add = b=>({action:"add",...b});
const ahead = b=>({...add(b),position:{before:"orders"}});
const pin = (b,x)=>({...b,parent:"briefing",box:{x,y:0,h:8}});
const periods = Array.from({length:13},(_,i)=>String(i));
export const opsName = "Northstar Robotics · Q4 dispatch";
export const batches = [
  [
    {action:"title",value:opsName},
    {action:"theme",value:{mode:"dark",accent:mint,background:"#102128",surface:"#1a323b",text:"#f4f9fa",density:"compact",maxWidth:1240,radius:12}},
    {action:"css",value:".cv-stat-label { letter-spacing: .03em }"},
    ...[
      block("title","heading",{text:"Q4 dispatch",level:1,eyebrow:"Northstar Robotics    /    Operations    ·    2026"},8,{size:56,weight:650}),
      block("arm","image",{src:arm,alt:"A pick-and-place robot lifting a parcel above a conveyor",fit:"contain",height:105},4),
      select("region","Region","All",["All","EMEA","Americas","APAC"],2),
      slider("volume","Volume",1,.5,1.5,.05,"×",3),
      block("discount","control",{kind:"number",label:"Discount",value:2.5,min:0,max:100,step:.5,unit:"%"},2),
      block("offer","control",{kind:"toggle",label:"Apply offer",value:true},2),
      block("cutoff","control",{kind:"date",label:"Ship by",value:"2026-12-31"},3),
    ].map(add),
  ],
  [
    add(block("orders","table",{caption:"Order book · agreed prices",columns:["Ship","Product","Region","Units","Price"],rows,
      computed:[field("Revenue","Units * Price")],formats:{Price:"eur",Revenue:"eur"},striped:true})),
    add(block("view","table",{caption:"Selected orders · after volume and discount",source:"orders",collapsed:true,
      filter:"(region == 'All' OR Region == region) AND Ship <= cutoff",
      computed:[field("Net","ROUND(Revenue * volume * IF(offer, 1 - discount / 100, 1), 2)"),field("Saving","ROUND(Revenue * volume - Net, 2)")],
      columns:["Ship","Product","Region","Units","Revenue","Saving","Net"],formats:{Net:"eur",Saving:"eur"}})),
  ],
  [
    metric("booked","Booked","SUM(view.Revenue)"),
    metric("net","Projected","SUM(view.Net)","eur",{trend:"=net - booked",delta:"against booked"}),
    metric("median","Median order","IF(COUNT(view),MEDIAN(view.Net),0)"),
    metric("machines","Units ordered","SUM(view.Units)","integer"),
    block("win","callout",{title:"Largest order",tone:"success",text:"{{IF(COUNT(view),AT(view.Product,MATCH(MAX(view.Net),view.Net)),'No shipments')}} · **{{FORMAT(IF(COUNT(view),MAX(view.Net),0),'eur')}}** after adjustments. {{COUNT(view)}} orders through {{cutoff}}."}),
  ].map(ahead),
  [
    plot("market","bar","Bookings by region",{source:"orders",x:"Region",y:["Revenue"],aggregate:"sum",target:"region",series:colors(mint)}),
    plot("mix","pie","Projected sales by product",{source:"view",x:"Product",y:["Net"],aggregate:"sum",colors:palette}),
  ].map(ahead),
  [
    section("sensitivity","Price sensitivity","Scenario analysis"),
    text("method","If the same discount applied each month, **{{FORMAT(booked * (1 - discount / 100) ^ 12,'eur',0)}}** of the original bookings would remain after a year. This test holds volume constant and uses the discount even when the offer is off."),
    plot("stress","area","Remaining bookings · months 0–12",{labels:periods,series:[{name:"EUR",color:apricot,values:periods.map(n=>"=booked * (1 - discount / 100) ^ "+n)}]}),
    plot("size","scatter","Projected sales by order size",{source:"view",x:"Units",y:["Net"],series:colors(lilac)}),
    plot("split","stacked","Offer cost by product",{source:"view",x:"Product",y:["Net","Saving"],aggregate:"sum",series:colors(mint,apricot)}),
    plot("demand","line","Units by ship date",{source:"view",x:"Ship",y:["Units"],series:colors(blue)}),
  ].map(add),
  [
    section("delivery","From order to invoice","Production"),
    block("route","diagram",{title:"Ownership at each handoff",nodes:[
      {id:"sign",label:"Release order",group:"Commercial",detail:"Check the negotiated unit price."},
      {id:"invoice",label:"Invoice",group:"Commercial",detail:"Bill only after the carrier pickup scan."},
      {id:"build",label:"Assemble",group:"Factory",detail:"Confirm all components are in stock."},
      {id:"check",label:"Test",group:"Factory",detail:"Log the final stop test."},
      {id:"pack",label:"Pack",group:"Distribution",detail:"Seal and weigh the crate."},
      {id:"ship",label:"Ship",group:"Distribution",detail:"Send the pickup scan to Commercial."},
    ],edges:[{from:"sign",to:"build"},{from:"build",to:"check"},{from:"check",to:"pack"},{from:"pack",to:"ship"},{from:"ship",to:"invoice",label:"Pickup confirmed"}]}),
    block("schedule","timeline",{title:"Final dispatch window",items:[
      {label:"Bench tests",start:"2026-12-01",end:"2026-12-11",progress:100},
      {label:"Crating",start:"2026-12-08",end:"2026-12-17",progress:65},
      {label:"Carrier pickup",start:"2026-12-14",end:"2026-12-21",progress:25},
      {label:"Last invoice",start:"2026-12-22"},
    ]}),
    block("briefing","group",{layout:"board",title:"Shift handover"}),
    pin(block("risk","callout",{title:"Pickup window",tone:"warning",text:"The last APAC consignment leaves on 21 December. Confirm collection before closing the order."},4),0),
    pin(block("checklist","list",{items:["Match serials to the order.","Photograph the packing seal.","File the pickup receipt."],ordered:true},4,{padding:"md",border:true}),4),
    pin(block("reminder","quote",{text:"Keep the invoice with the pickup record. We need both to close the month.",cite:"Night shift lead"},4,{padding:"md",border:true}),8),
  ].map(add),
  [
    block("rule","divider",{}),
    block("math","code",{language:"Pricing rule",code:"gross = units × agreed price\nnet   = gross × volume × (1 − offer rate)\n\nExample orders and shipping dates are fictional."},8),
    block("link","button",{label:"Open freight map",href:"https://www.openstreetmap.org/#map=12/55.70/12.61"},4),
    block("port","embed",{title:"Copenhagen · sample port",url:"https://www.openstreetmap.org/export/embed.html?bbox=12.56,55.68,12.66,55.74",height:235},8),
    block("guide","button",{label:"Map credits",href:"https://www.openstreetmap.org/copyright",variant:"secondary"},4),
  ].map(add),
];
