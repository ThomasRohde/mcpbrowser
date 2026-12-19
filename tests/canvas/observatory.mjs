// A portable, authored fixture. No live rows, browser settings or grants.
import {block, image, stat, slider} from "../../site/canvas/js/examples/blocks.js";
const night='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 310 94">'+
  '<rect width="310" height="94" fill="#192f4c"/><circle cx="221" cy="39" r="26" fill="#ffd58d"/>'+
  '<circle cx="231" cy="31" r="24" fill="#192f4c"/><path d="M0 94V67L53 49L130 83L181 59L310 75V94" fill="#496d85"/>'+
  '<path d="M0 94V83L47 63L135 75L208 59L310 84V94" fill="#203f62"/>'+
  '<path d="M92 76V51a28 28 0 0 1 56 0v25Z" fill="#9ad0cc"/><path d="M85 51h70M120 43l36-23" stroke="#132842" stroke-width="7"/>'+
  '<path d="M139 30l24-15" stroke="#f8d299" stroke-width="6"/><path d="M20 17h7m-3.5-3.5v7M64 34h6m-3-3v6M271 22h7m-3.5-3.5v7M175 49h5m-2.5-2.5v5" stroke="#fff9e0"/>'+
  '<path d="M0 94V81Q120 62 180 77T310 75V94" fill="#152942"/></svg>';
const live=(id,caption,source,options,span=6)=>block(id,"table",{caption,live:{source,title:"title",detail:"domain",limit:4,run:{action:"activate"},...options}},span);
export const observatory={
  title:"Thomas’s Observatory",
  theme:{background:"#f7f9fc",text:"#172f4a",accent:"#176861",surface:"#e6eff1",maxWidth:1050,radius:12},
  css:"[data-id='heading'] { letter-spacing: -0.02em; }",
  blocks:[
    block("heading","heading",{text:"Thomas’s Observatory",eyebrow:"Copenhagen   /   Workspace",level:1},8,{size:41,weight:570,font:"serif"}),
    image("sky","data:image/svg+xml,"+encodeURIComponent(night),"A telescope beside a crescent moon",4),
    stat("opened","Open pages","COUNT(pages)","integer",3),
    stat("saved","Favorites","COUNT(stars)","integer",3),
    stat("activity","Recent tasks","COUNT(jobs)","integer",3),
    stat("available","Tools","COUNT(catalogue)","integer",3),
    live("pages","Open tabs","tabs",{extra:{action:"pin"}}),
    live("stars","Favorites","favorites",{run:{action:"openFavorite"},detail:"folder"}),
    live("jobs","Agent activity","tasks",{detail:"provider",badge:"status"}),
    live("catalogue","Available tools","tools",{title:"name",badge:"access",limit:3}),
    block("trend","chart",{title:"Tools by page",source:"pages",kind:"bar",x:"title",y:["tools"],aggregate:"sum",height:154,
      series:[{name:"Tools",values:[],color:"#247976"}]},6),
    block("limits","group",{title:"Focus budget"},6,{padding:"md",background:"#e6eff1"}),
    {...slider("capacity","Page limit",2,1,16,1,"",12),parent:"limits"},
    {...block("alert","callout",{title:"Above your limit",tone:"warning",text:"Close a page to make room.",when:"=opened>capacity"}),parent:"limits"},
    block("goals","table",{caption:"Plan",columns:["Area","Hours"],rows:[["Reading",2],["Design",3]]},6),
    stat("total","Hours planned","SUM(goals.Hours)","integer",6),
    block("long","table",{caption:"Long sessions",source:"goals",columns:["Area","Hours"],rows:[],filter:"Hours > 3"},6),
  ],
};
export const editObservatory=[
  {action:"update",id:"heading",props:{eyebrow:"Copenhagen   /   Saturday"}},
  {action:"comment",target:"capacity",text:"Check my limit on Monday."},
  {action:"cells",id:"goals",cells:[{row:0,column:"Hours",value:4}]},
];
