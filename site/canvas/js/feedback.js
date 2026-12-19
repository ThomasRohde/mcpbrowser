import { missingInputs, renderedText } from "./render.js";

export const markdownGuide="Text and callout bodies support **bold**, *italic*, `code` and links. Heading and quote text, list items and local table cells support inline Markdown. Connected canvases display interpolated text and table cells as plain text to prevent live links. Other fields, including callout titles and all stat fields, are plain text. Use =COUNT(tabs) for a stat value, {{COUNT(tabs)}} in body text. Validate before proposing.";

// Match paired markers, not standalone asterisks, multiplication or code blocks.
const markup=/\*\*[^*\n]+\*\*|\*[^*\s][^*\n]*\*|`[^`\n]+`|\[[^\]\n]+\]\([^)]*\)|(?:^|\n)(?:#{1,3}|[-*]|\d+\.) /;

function checkFields(b,p,connected,warn) {
  function check(field,value) {
    if (typeof value==="string" && markup.test(value)) warn(field);
  }
  for(const key of ["title","caption","label","eyebrow","cite","delta","unit","alt"]) check(key,p[key]);
  if (b.type==="stat") check("value",p.value); // Includes formatted prefix and suffix.
  if (connected && p.text!==b.props.text) check("text",p.text);
  if (connected && p.rows) for (const [i,row] of p.rows.entries())
    row.forEach((value,j)=>check(`rows[${i}][${j}]`,value));
  for (const key of ["columns","labels","options","nodes","edges","series","items"]) {
    if (key==="items" && b.type==="list") continue;
    p[key]?.forEach((item,i)=>{
      if (typeof item==="string") check(`${key}[${i}]`,item);
      else for(const field of ["label","name","group","status","detail"]) check(`${key}[${i}].${field}`,item[field]);
    });
  }
  check("live.empty",p.live?.empty);
}

export function displayFeedback({doc,ids},model,observe=[]) {
  const blocks=new Map(doc.blocks.map(b=>[b.id,b]));
  const connected=doc.blocks.some(({props:p})=>p.live || p.run || p.preference);
  const rendered=Object.create(null), warnings=[];
  const missing=missingInputs(doc,model);
  let warningCount=0, count=0;
  // Explicit observations take priority in large batches.
  for (const id of new Set([...observe,...ids])) {
    const b=blocks.get(id);
    if (!b) continue;
    const props=model.resolved[id];
    checkFields(b,props,connected,field=>{
      if (++warningCount<=50) warnings.push({id,field,code:"plain_text_markdown",
        message:"Markdown markers display literally in this plain text field"+(field==="text" || field.startsWith("rows[")?" when connected.":".")});
    });
    if (++count>50) continue;
    const text=renderedText(b,doc,model,missing);
    const live=connected && (props.text!==b.props.text || b.type==="table" && !props.live)
      ?renderedText(b,doc,model,missing,true):text;
    rendered[id]={text:text.slice(0,800),...(live!==text && {connectedText:live.slice(0,800)}),
      ...(model.hidden.has(id) && {hiddenInPresent:true}),
      ...(text.length>800 || live.length>800 ? {truncated:true}:{})};
  }
  return {rendered,warnings,warningCount,...(count>50 && {renderedTruncated:true}),
    ...(warningCount>50 && {warningsTruncated:true}),
    ...(connected && {previewData:"Authored defaults and empty live sources only. connectedText shows plain text handling without private data."})};
}
