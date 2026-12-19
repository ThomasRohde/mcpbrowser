// Report capabilities independently from a document's current access. A tool
// provider may be present even in a browser with no native Canvas support.
import { client } from "./runtime.js";
import { isOriginal, manualAdvice } from "./handoff.js";

export function environment(ui) {
  const {editor,native,handoffAvailable,restricted,older,ternlet}=client;
  const {s,runtime:rt}=ui;
  const active=!!rt?.active;
  const preview=!!ui.preview;
  const connected=!preview && active && rt.connected;
  // Never identify matching websites or include their results in agent context.
  const sites=connected?rt.defs.filter(d=>d.live?.source==="website").map(d=>rt.status(d.id)):[];
  const siteState=["restricted","source_unavailable","awaiting_read"].find(s=>sites.includes(s));
  const wantsActions=rt?.defs.some(d=>[d.run,d.live?.run,d.live?.extra].some(a=>a && a.action!=="refresh"));
  const permission=preview?"not_applicable":!active?"not_requested":!native?"unsupported":
    connected?"granted":rt.data.permission??(rt.data.status==="unauthorized"?"required":"unknown");
  const state={
    editor,host:native || ternlet?"ternlet":ui.host?"webmcp":"browser",
    nativeConnections:native,handoffAvailable,installationAvailable:editor==="built_in",
    capability:restricted?"restricted":native?"native":handoffAvailable?"through_handoff":"unsupported",
    permission,actionsAllowed:!!(connected && rt.data.actions),actionsRequested:!!wantsActions,
    connection:preview?"disconnected_preview":!active?"no_bindings":!native?"disconnected_preview":
      siteState??rt.data.status,
  };
  const next=(recommendedAction,guidance)=>({...state,recommendedAction,guidance});
  if (ui.transferring || ui.receiving) return next("wait","Wait for the built-in editor to confirm the copy.");
  if (isOriginal(ui)) return next("continue_in_builtin_tab","This is the web original. End this turn. Continue in the built-in tab with fresh tools, canvas_context, id and revision.");
  if (ui.offer) return next("await_user","The invitation is open. End this turn and let the user decide.");
  if (preview) return next("finish_review","This is a disconnected preview. Wait for the user to finish reviewing it.");
  if (restricted) return next("use_regular_tab",manualAdvice());
  if (!native) {
    if (s.editing() || ui.drawing) return next("finish_edits","Finish unsaved edits or notes in this tab before making a copy.");
    if (s.pending.length) return next("review_proposals","Ask the user to resolve pending proposals here first. Only saved changes transfer.");
    if (handoffAvailable) return next("open_in_ternlet_canvas","For browser data or installation, call canvas_request_handoff with the current revision before authoring. Ask the user to choose Open in Ternlet Canvas and end this turn. Only the built-in copy can connect.");
    return next(older?"update_or_import":"import_json_in_ternlet",manualAdvice());
  }
  if (editor==="installed") return next("edit_original","Use App options to edit the original in Ternlet Canvas.");
  if (!active) return next("author_here","Build here. Validate and propose definitions. The user reviews access after saving.");
  if (siteState==="restricted") return next("review_site_permission","The document has access, but the website tool is locked. Only the user can allow the site in Ternlet.");
  if (siteState==="source_unavailable" || rt.data.status==="unavailable") return next("retry_source","A source is unavailable. Check the target tab and retry. Do not assume access was revoked.");
  if (siteState==="awaiting_read") return next("choose_website","Ask the user to select a website tab and review the Read request. Document access alone does not run website tools.");
  if (rt.data.status==="paused") return next("activate_tab","Bring this tab to the foreground and recheck canvas_context.");
  if (rt.data.status==="loading") return next("wait","Recheck canvas_context when sources are ready.");
  if (!connected) return next("review_connections","Only the user can choose Connections → Connect. Actions require a separate opt-in. Respect revoked access.");
  return next("continue_here",wantsActions && !rt.data.actions?
    "Read access only. The user can opt into actions separately in Connections.":
    "Use canvas_inspect for definitions. Live values are private. Only the user can run actions.");
}
