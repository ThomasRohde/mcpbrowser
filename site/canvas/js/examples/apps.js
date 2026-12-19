// These are plain, editable imports. All behavior is expressed through public
// block properties, including the illustrations and control bindings.
import { block, field, image, select, stat, text } from "./blocks.js";

function drawing(id,width,height,shapes,alt,span) {
  const svg='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 '+width+' '+height+'">'+shapes+'</svg>';
  const art=image(id,"data:image/svg+xml,"+encodeURIComponent(svg),alt,span);
  if (span<6) Object.assign(art.props,{height,fit:"contain"});
  return art;
}
const headline=(title,eyebrow,style,span=12)=>block("heading","heading",{text:title,level:1,eyebrow},span,style);
const run=(id,label,run,span=12,variant="secondary")=>block(id,"button",{label,run,variant},span);
const go=(id,label,surface,span)=>run(id,label,{action:"surface",surface},span);
const live=(id,caption,source,options,span=12,props={})=>block(id,"table",{caption,live:{source,...options},...props},span);
const group=(id,span,children,style={},title="")=>[block(id,"group",{title},span,style),...children.map(b=>({...b,parent:id}))];
const rule=id=>block(id,"divider",{});
const activate={action:"activate"};
const swatches=["#3b6b9b","#2563eb","#2d7a5f","#5b5fc7","#b45309","#525b66"];
const theme=(background,text,accent,surface,extra={})=>({background,text,accent,surface,maxWidth:1020,radius:12,...extra});

const personal={
  id:"my-ternlet",icon:"home",title:"My Ternlet",description:"A personal start page",
  theme:theme("#faf9f4","#203a38","#216052","#e9eee7",{maxWidth:1000,radius:15}),
  blocks:[
    ...group("intro",6,[
      headline("My Ternlet","A place to begin",{font:"serif",size:55,weight:470}),
      text("glance","{{COUNT(work)}} open tabs   ·   {{COUNT(saved)}} favorites",12,{color:"#52665e",size:15}),
    ]),
    drawing("islands",440,154,
      '<circle fill="#eda44c" cx="287" cy="50" r="41"/>'+
      '<path fill="#bdd5c7" d="M17 98Q97 48 170 63T413 71L440 110H0Z"/>'+
      '<path fill="#417467" d="M150 103Q194 72 287 79T429 74L440 110H139Z"/>'+
      '<path fill="#244c45" d="M0 75Q112 89 179 110H0Z"/>'+
      '<path fill="#92bec1" d="M0 108H440V154H0Z"/>'+
      '<path fill="#fffbec" d="M190 80l20-19 20 19v23h-40z"/>'+
      '<path fill="#b4492d" d="M210 60h30l20 20v23h-31V80Z"/>'+
      '<path fill="#123d3d" d="M202 86h8v17h-8ZM178 63l-11 38h22zM374 35l-17 57h34zM402 49l-12 45h24z"/>'+
      '<path stroke="#f8f6e8" stroke-width="3" d="M0 122h108m15 13h68m40-16h130m-81 19h119m-164-12h31"/>'+
      '<path stroke="#1b4848" stroke-width="2.4" fill="none" stroke-linecap="round" d="M58 31q9-2 16 6 4-9 13-11m30-13q7-1 12 4 5-7 12-7"/>',
      "A quiet inlet with a red boathouse in the morning sun",6),
    run("search","Search the web or enter an address",{action:"open"}),
    live("saved","Favorites","favorites",{view:"tiles",title:"title",detail:"folder",limit:8,empty:"Star a site in Ternlet to keep it here.",run:{action:"openFavorite"}}),
    rule("line"),
    live("work","Pick up where you left off","tabs",{title:"title",detail:"domain",limit:6,run:activate,empty:"Your open websites will appear here."},7),
    ...group("aside",5,[
      live("recent","Agent activity","tasks",{title:"title",detail:"provider",badge:"status",limit:3,run:activate,empty:"No tasks yet. Start one from a tab."}),
      go("agent","Ask an agent","agent",6),go("studio","Canvas","canvas",6),
    ]),
  ],
};

const mission={
  id:"mission-control",icon:"agent",title:"Mission Control",description:"Follow agent work",
  theme:theme("#141e29","#eef6f4","#74e0bd","#21313f",{mode:"dark",maxWidth:1080,radius:8}),
  blocks:[
    headline("Mission Control","Agents   /   Current session",{size:43,weight:590},8),
    drawing("pulse",314,88,
      '<path stroke="#2f4a54" stroke-width="1" d="M0 18H314M0 44H314M0 70H314M45 0V88M105 0V88M165 0V88M225 0V88M285 0V88"/>'+
      '<path fill="none" stroke="#74e0bd" stroke-width="2" d="M1 52H66L82 39 96 53H107L123 14 146 75 164 30 180 53H205L216 41 226 52H298"/>'+
      '<circle fill="#74e0bd" cx="298" cy="52" r="5"/>',"A mint signal trace on a dark grid",4),
    rule("boundary"),
    stat("current","In progress","SUM(tasks.Active)","integer",3),
    stat("finished","Completed","SUM(tasks.Done)","integer",3),
    stat("steps","Tool calls","SUM(tasks.calls)","integer",3),
    go("ask","Open agent","agent",3),
    rule("ledger"),
    live("tasks","Task log","tasks",{title:"title",detail:"provider",meta:"domain",groupBy:"status",badge:"started",run:activate,
      empty:"No tasks in this session. Start an agent in a tab and return here to follow its work."},7,
      {computed:[field("Active","IF(running,1,0)"),field("Done","IF(status=='Completed',1,0)")]}),
    ...group("details",5,[
      block("calls","chart",{title:"Tool calls by provider",source:"tasks",kind:"bar",x:"provider",y:["calls"],aggregate:"sum",height:160,
        series:[{name:"Calls",values:[],color:"#74e0bd"}],when:"=steps>0"}),
      live("capabilities","Available website tools","tools",{title:"name",detail:"domain",badge:"access",limit:3,run:activate,
        empty:"Tools from open websites appear as they register."},12,{filter:"status=='Available'"}),
    ],{background:"#1b2936",padding:"md"}),
  ],
};

const gardener={
  id:"tab-gardener",icon:"layers",title:"Tab Gardener",description:"Tend your workspace",
  theme:theme("#f2f6ec","#243f2b","#2c6642","#dfead5",{radius:9,maxWidth:1040}),
  blocks:[
    ...group("intro",8,[
      headline("Tab Gardener","Workspace   /   Grouped by site",{font:"serif",weight:510,size:49}),
      text("blurb","Find a tab, pin a keeper or check which pages you’ve opened twice.",12,{size:16}),
    ]),
    drawing("botanical",300,138,
      '<path fill="#abc885" d="M0 138Q0 24 96 45Q138 53 130 138Z"/>'+
      '<path fill="#649565" d="M106 138Q116 43 219 71T300 138Z"/>'+
      '<path fill="#295d39" d="M157 128Q99 113 108 56Q156 56 157 128ZM162 84Q140 12 202 0Q207 57 162 84ZM161 109Q197 51 238 92Q212 120 161 109Z"/>'+
      '<path stroke="#294f32" stroke-width="4" fill="none" d="M160 138Q152 74 174 38m70 100q-6-52 10-86M48 138V69"/>'+
      '<circle fill="#eda338" cx="49" cy="62" r="25"/><circle fill="#ce5a34" cx="255" cy="49" r="32"/>'+
      '<circle fill="#f3e7ad" cx="255" cy="49" r="10"/>',"A small green garden with marigolds",4),
    rule("divide"),
    stat("shown","Tabs shown","COUNT(garden)","integer",3),
    stat("pinnedCount","Pinned","SUM(garden.Keepers)","integer",3),
    stat("duplicatesCount","With copies","SUM(garden.Doubles)","integer",3),
    select("subset","Show","All tabs",["All tabs","Duplicates","Pinned","Unpinned"],3),
    live("garden","Open tabs","tabs",{title:"title",detail:"status",groupBy:"domain",badge:"copies",search:true,
      empty:"No tabs in this view. Try All tabs.",run:activate,extra:{action:"pin"}},12,{
        computed:[field("Keepers","IF(pinned,1,0)"),field("Doubles","IF(duplicates>1,1,0)")],
        filter:"OR(subset=='All tabs',AND(subset=='Duplicates',duplicates>1),AND(subset=='Pinned',pinned),AND(subset=='Unpinned',NOT(pinned)))",
      }),
  ],
};

const pref=(id,label,preference,value,span=12)=>block(id,"control",{label,kind:"toggle",preference,value},span);
const designer={
  id:"browser-designer",icon:"control",title:"Browser Designer",description:"Shape the browser",
  theme:theme("#fcfaf7","#392e29","#9d4529","#f4eae3",{maxWidth:940,radius:10}),
  blocks:[
    headline("Browser Designer","Ternlet   /   Preferences",{size:39,weight:605},9),
    drawing("fan",207,86,swatches.map((color,i)=>'<rect x="'+(8+i*26)+'" y="12" rx="6" width="57" height="65" fill="'+color+'" stroke="#fcfaf7" stroke-width="3" transform="rotate('+(i*4-10)+' '+(34+i*26)+' 44)"/>').join(""),"Six overlapping color samples",3),
    block("palette","control",{kind:"select",label:"Color theme",preference:"themePreset",
      options:["nordic","ocean","sage","lavender","warm","graphite"],labels:["Nordic","Ocean","Sage","Lavender","Warm","Graphite"],swatches,value:"nordic"}),
    rule("divider"),
    ...group("appearance",6,[
      pref("night","Dark appearance","darkMode",false),
      pref("bar","Show favorites bar","showBookmarksBar",true),
      pref("resume","Restore tabs on startup","restoreSession",true),
    ]),
    ...group("searchOptions",6,[
      block("engine","control",{label:"Search engine",kind:"select",preference:"searchEngine",value:"google",
        options:["google","duckDuckGo","bing","perplexity","kagi"],labels:["Google","DuckDuckGo","Bing","Perplexity","Kagi"]}),
      text("summary","{{IF(night,'Dark','Light')}} appearance. {{IF(resume,'Reopen your tabs','Start fresh')}} next time.",12,{size:16}),
    ],{padding:"md",background:"#f4eae3"}),
    rule("lower"),
    run("apply","Preview changes",{action:"preferences",params:{themePreset:{control:"palette"},darkMode:{control:"night"},
      showBookmarksBar:{control:"bar"},restoreSession:{control:"resume"},searchEngine:{control:"engine"}}},6,"primary"),
    run("undo","Restore previous settings",{action:"restore"},6),
    text("note","Review the exact changes before applying them to this profile.",12,{size:14,color:"#6d5f57"}),
  ],
};

const companion={
  id:"site-companion",icon:"inspect",title:"Site Companion",description:"Read and act on a site",
  theme:theme("#fff7ee","#382e40","#823750","#f5e5db",{radius:8,maxWidth:640,density:"compact"}),
  blocks:[
    drawing("books",540,94,
      '<path stroke="#ad805e" stroke-width="4" d="M0 89H540"/>'+
      [[5,22,18,"#99474b"],[26,6,25,"#244c52"],[54,18,14,"#d7904d"],[72,11,29,"#783e55"],[107,30,18,"#849a83"],[150,9,21,"#a14638"],[177,29,25,"#d89b58"],[204,23,14,"#e8c68a"],[224,5,30,"#314e5b"],[260,21,23,"#8d394a"],[383,26,22,"#334f4e"],[407,12,16,"#c57b43"],[429,16,30,"#914255"],[462,32,14,"#c09672"],[491,7,24,"#295357"],[519,33,14,"#bf714a"]]
        .map(([x,y,w,c],i)=>'<g transform="rotate('+(i%5===4?-12:0)+' '+x+' 86)"><rect rx="2" x="'+x+'" y="'+y+'" width="'+w+'" height="'+(87-y)+'" fill="'+c+'"/><path d="M'+(x+3)+' '+(y+10)+'h'+(w-6)+'M'+(x+3)+' 77h'+(w-6)+'" stroke="#f9deaf" stroke-width="2"/></g>').join("")+
      '<circle cx="331" cy="57" r="29" fill="#e1a255"/><path d="M332 78Q296 34 347 36Q366 61 332 78Z" fill="#fff7ee"/>',
      "A row of clothbound books and a sunny bookend",12),
    headline("Reading desk","",{font:"serif",weight:520,size:37}),
    select("shelf","Browse a shelf","Architecture",["Architecture","Nature","Fiction"],12),
    live("catalogue","Bookshop","website",{tool:"browse_shelf",params:{shelf:{control:"shelf"}},title:"title",detail:"author",
      badge:"status",extra:{action:"invoke",tool:"save_book",params:{bookId:{field:"id"}},label:"Save"},
      empty:"No books in this collection."},12,{columns:["id","title","author","status"]}),
    rule("line"),
    text("help","Read a shelf from Harbor Books. Review each title before saving it to the shop’s reading list.",12,{size:14,color:"#705563"}),
  ],
};

export const APPS=[personal,mission,gardener,designer,companion];
