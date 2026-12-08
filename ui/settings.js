"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let settings,current="",token="",saving=false,loading=false,picking=false,orderEpoch=0,diagnosticsEpoch=0,displayEpoch=0,aiOpening=false,reloadOnReveal=false,monitorIds=[],monitorInventory=[];
const startupFlags=["clipboard_on_startup","selection_on_startup"];
const panelFields=["mode","default_profile","profiles","translation_language","browser","terminal_directory","shortener","excluded_apps","disabled_builtin_groups","extra_translation_languages","shortcut","clipboard_on_startup","selection_on_startup"];
const widgets=["desktop","custom","files","call","clipboard","media","metrics","countdown"];
const pins=["microphone","call_timer","playback","volume","countdown","metrics","desktop","clipboard","quick_apps"];
const pages=["layout","appearance","widgets","actions","privacy","advanced","diagnostics"];
function selectPage(name){for(const key of pages){$("page-"+key).hidden=key!==name;$("nav-"+key).setAttribute("aria-current",key===name?"page":"false");}$("editor-fields").hidden=name==="diagnostics";const content=document.querySelector(".content");if(content)content.scrollTop=0;}
for(const key of pages)$("nav-"+key).addEventListener("click",()=>selectPage(key));
selectPage("layout");
const choices={mode:["mirrored","independent","follow_focus","hybrid"],edge:["bottom","top","left","right"],theme:["dark","light"],accent:["blue","teal","violet","amber","rose"],density:["comfortable","compact"],surface:["glass","solid","translucent"],shortener:["disabled","is_gd","v_gd"]};
const object=v=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const strings=v=>Array.isArray(v)&&v.every(x=>typeof x==="string");
const profileId=id=>typeof id==="string"&&id.startsWith("panel-")&&id.length>6&&id.length<=512;
function validProfile(p){
 return object(p)&&flags.every(k=>typeof p[k]==="boolean")&&["edge","theme","accent","density","surface"].every(k=>choices[k].includes(p[k]))&&Number.isInteger(p.thickness)&&p.thickness>=64&&p.thickness<=320&&!(p.autohide&&p.reserve_space)&&Array.isArray(p.pinned_widgets)&&new Set(p.pinned_widgets).size===p.pinned_widgets.length&&p.pinned_widgets.every(k=>pins.includes(k))&&Array.isArray(p.widget_order)&&p.widget_order.length===widgets.length&&widgets.every(w=>p.widget_order.includes(w));
}
function panelSettings(value){
 if(!object(value)||!choices.mode.includes(value.mode)||!choices.shortener.includes(value.shortener)||!validProfile(value.default_profile)||!value.default_profile.enabled||!object(value.profiles)||Object.keys(value.profiles).length>64||Object.entries(value.profiles).some(([id,p])=>!profileId(id)||!validProfile(p))||
    !["translation_language","browser","terminal_directory","shortcut"].every(k=>typeof value[k]==="string")||!startupFlags.every(k=>typeof value[k]==="boolean")||!["excluded_apps","disabled_builtin_groups","extra_translation_languages"].every(k=>strings(value[k])))throw Error("Invalid settings snapshot");
 return structuredClone(Object.fromEntries(panelFields.map(key=>[key,value[key]])));
}
function editorControls(){
 const locked=document.hidden||loading||saving||picking;
 $("editor-fields").disabled=$("save-settings").disabled=locked||!settings;
 $("reload-settings").disabled=locked;
 $("open-ai-settings").disabled=$("open-actions-settings").disabled=locked||aiOpening;
}
function statusFor(epoch,message){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=message;}
function invalidateEditor(){settings=null;token="";current="";monitorIds=[];monitorInventory=[];$("profile-state").textContent="";$("display-details").textContent="";$("pin-count").textContent="";orderEpoch++;$("profile").replaceChildren();$("widget-order").replaceChildren();$("copy-target").replaceChildren();$("copy-profile").disabled=true;}
const flags=["enabled","autohide","reserve_space","show_media","show_clipboard","show_context","show_call","show_clock","show_desktop","show_files","context_first","prefer_selection","show_quick_apps","show_preview","show_windows_history","show_metrics","show_countdown","show_context_info","show_brand"];
function profile(){return current?(settings.profiles[current]||settings.default_profile):settings.default_profile;}
function ensureProfileSlot(id){if(id&&!Object.hasOwn(settings.profiles,id)&&Object.keys(settings.profiles).length>=64)throw Error("Display profile limit reached; reset an unused profile first");}
function editableProfile(){ensureProfileSlot(current);return current?(settings.profiles[current]??=structuredClone(settings.default_profile)):settings.default_profile;}
function capture(){const p=structuredClone(profile());for(const key of flags)p[key]=$(key).checked;p.pinned_widgets=pins.filter(key=>$("pin-"+key).checked);p.edge=$("edge").value;p.thickness=Number($("thickness").value);p.theme=$("theme").value;p.accent=$("accent").value;p.density=$("density").value;p.surface=$("surface").value;if(!validProfile(p))throw Error("Invalid profile: choose 64–320 whole pixels and either auto-hide or reserved space, not both");if(!current){p.enabled=true;settings.default_profile=p;}else if(settings.profiles[current]||JSON.stringify(p)!==JSON.stringify(settings.default_profile)){ensureProfileSlot(current);settings.profiles[current]=p;}}
function validLanguage(s){return typeof s==="string"&&s.length<=16&&/^[A-Za-z]+(?:-[A-Za-z]+)*$/.test(s);}
function validGlobalDraft(s){
 if(!choices.mode.includes(s.mode)||!choices.shortener.includes(s.shortener))throw Error("Choose a supported mode and URL shortening service");
 if(!validLanguage(s.translation_language)||s.extra_translation_languages.length>8||s.extra_translation_languages.some(x=>!validLanguage(x)))throw Error("Use language codes such as ru, en, zh-CN; up to eight additional languages");
 if(s.excluded_apps.length>100||s.excluded_apps.some(x=>x.length>260||/[\\/\u0000-\u001f\u007f-\u009f]/.test(x)))throw Error("Use up to 100 executable basenames for capture exclusions");
 if(!s.shortcut.trim()||s.shortcut.length>80||/[\u0000-\u001f\u007f-\u009f]/.test(s.shortcut))throw Error("Enter a valid global shortcut");
 if([s.browser,s.terminal_directory].some(x=>x.length>1024||/[\u0000-\u001f\u007f-\u009f]/.test(x)))throw Error("Invalid browser or terminal path");
}
const pinFeatures={microphone:["show_call"],call_timer:["show_call"],playback:["show_media"],volume:["show_media","show_call"],countdown:["show_countdown"],metrics:["show_metrics"],desktop:["show_desktop"],clipboard:["show_clipboard","show_windows_history"],quick_apps:["show_quick_apps"]};
function updatePinCount(){const selected=pins.filter(key=>$("pin-"+key).checked),inactive=selected.filter(key=>!pinFeatures[key].some(id=>$(id).checked)).length;$("pin-count").textContent=selected.length?selected.length+" pinned"+(inactive?" · "+inactive+" disabled":""):"None pinned";}
for(const key of pins)$("pin-"+key).addEventListener("change",()=>{if($("pin-"+key).checked&&!pinFeatures[key].some(id=>$(id).checked))$(pinFeatures[key][0]).checked=true;updatePinCount();});
for(const id of new Set(Object.values(pinFeatures).flat()))$(id).addEventListener("change",updatePinCount);
function display(){const p=profile();for(const key of flags)$(key).checked=p[key];for(const key of pins)$("pin-"+key).checked=p.pinned_widgets.includes(key);updatePinCount();for(const key of ["edge","thickness","theme","accent","density","surface"])$(key).value=p[key];$("enabled").disabled=!current;$("reset-profile").disabled=!current;showProfileState();showModeHelp();renderOrder();renderCopyTargets();}
function showProfileState(){
 const d=monitorInventory.find(item=>item.id===current);$("display-details").textContent=d?displayDetails(d):"";
 $("profile-state").textContent=!current?"Default profile":(Object.hasOwn(settings.profiles,current)?"Independent override":"Inherits defaults until edited")+(monitorIds.includes(current)?"":" · Disconnected monitor");
}
const modeHelp={
 mirrored:"Every enabled panel uses the default profile and shares the current context.",
 independent:"Each monitor can use its own profile; current clipboard and foreground context are shared.",
 follow_focus:"Only the focused display shows a panel, using the default profile.",
 hybrid:"Per-monitor profiles and shared widgets; contextual actions follow the focused display."
};
function showModeHelp(){const mode=$("mode").value;$("mode-help").textContent=modeHelp[mode]||"";$("profile-mode-help").textContent=current&&(mode==="mirrored"||mode==="follow_focus")?"This monitor override is saved for Independent or Hybrid mode; the current mode uses the default profile.":"";}
function validDisplay(d){
 if(!profileId(d?.id)||typeof d.name!=="string"||!["width","height"].every(k=>Number.isSafeInteger(d[k])&&d[k]>0)||!["x","y","work_x","work_y"].every(k=>Number.isSafeInteger(d[k]))||typeof d.panel_status!=="string"||typeof d.focused!=="boolean")return false;
 const noWork=d.work_width===0&&d.work_height===0;
 const unavailable=["invalid work area","disabled","monitor inventory unavailable"].includes(d.panel_status);
 if(noWork)return unavailable;
 return (unavailable||Number.isFinite(d.scale)&&d.scale>0)&&["work_width","work_height"].every(k=>Number.isSafeInteger(d[k])&&d[k]>0)&&d.work_x>=d.x&&d.work_y>=d.y&&d.work_x+d.work_width<=d.x+d.width&&d.work_y+d.work_height<=d.y+d.height;
}
function renderDisplays(ids){
 if(!Array.isArray(ids)||ids.some(d=>!validDisplay(d))||new Set(ids.map(d=>d.id)).size!==ids.length)throw Error("Invalid monitor inventory");
 monitorIds=ids.map(d=>d.id);monitorInventory=ids;
 renderProfileOptions();
}
function displayDetails(d){return d.name+" · "+d.width+"×"+d.height+" @ ("+d.x+", "+d.y+") · "+(Number.isFinite(d.scale)&&d.scale>0?Math.round(d.scale*100)+"%":"DPI unavailable")+" · "+(d.work_width===0?"work area unavailable":"work "+d.work_width+"×"+d.work_height)+(d.focused?" · focused":"")+" · "+(d.panel_status||"unknown");}
function renderProfileOptions(){
 const ids=monitorInventory;
 const options=[],defaultOption=document.createElement("option");defaultOption.value="";defaultOption.textContent="Default";options.push(defaultOption);
 const known=new Set([...ids.map(d=>d.id),...Object.keys(settings.profiles),...(current?[current]:[])]);
 for(const id of known){
  const option=document.createElement("option");option.value=id;const d=ids.find(x=>x.id===id);
  option.textContent=d?d.name+" · "+d.width+" × "+d.height+" · "+(Number.isFinite(d.scale)&&d.scale>0?Math.round(d.scale*100)+"%":"DPI unavailable")+(d.focused?" · focused":""):id.slice(0,24)+" (disconnected)";
  option.title=d?displayDetails(d):option.textContent;
  options.push(option);
 }
 $("profile").replaceChildren(...options);$("profile").value=current;showProfileState();renderCopyTargets();
}
function renderCopyTargets(){
 const previous=$("copy-target").value,options=[];
 for(const id of ["",...new Set([...monitorIds,...Object.keys(settings.profiles)])]){
  if(id===current)continue;
  const option=document.createElement("option");option.value=id;
  option.textContent=id?([...$("profile").children].find(o=>o.value===id)?.textContent||id):"Default";options.push(option);
 }
 $("copy-target").replaceChildren(...options);
 $("copy-target").value=options.some(o=>o.value===previous)?previous:options[0]?.value??"";
 $("copy-profile").disabled=!options.length;
}
$("copy-profile").addEventListener("click",()=>{
 if(document.hidden||!settings||saving||loading||picking)return;
 try{
  const target=$("copy-target").value;
  if(target===current||target!==""&&!monitorIds.includes(target)&&!Object.hasOwn(settings.profiles,target))throw Error("Choose a different monitor profile");
  capture();
  if(target&&!Object.hasOwn(settings.profiles,target)&&Object.keys(settings.profiles).length>=64)throw Error("Display profile limit reached");
  if(!window.confirm("Replace the destination profile with the current profile? Save settings to apply."))return;
  const copied=structuredClone(profile());
  if(target)settings.profiles[target]=copied;else{copied.enabled=true;settings.default_profile=copied;}
  renderProfileOptions();$("status").textContent="Profile copied; save settings to apply";
 }catch(e){$("status").textContent=String(e);}
});
$("reset-widget-order").addEventListener("click",()=>{
 if(document.hidden||!settings||saving||loading||picking)return;
 try{capture();if(profile().widget_order.join(",")!==widgets.join(",")){editableProfile().widget_order=[...widgets];renderOrder();}$("status").textContent="Default widget order selected; save settings to apply";}catch(e){$("status").textContent=String(e);}
});
$("mode").addEventListener("change",()=>{if(settings&&!document.hidden)showModeHelp();});
async function refreshDisplays(){
 if(document.hidden||!settings||saving||loading||picking)return;
 picking=true;const epoch=displayEpoch;editorControls();
 try{
  const ids=await invoke("display_info");
  if(epoch!==displayEpoch||document.hidden)return;
  // Do not reload preferences or replace the current draft. The selection
  // remains available even if its monitor disconnected during this edit.
  renderDisplays(ids);$("status").textContent="Monitor inventory refreshed; unsaved settings preserved";
 }catch(e){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{picking=false;editorControls();}
}
$("refresh-displays").addEventListener("click",refreshDisplays);
async function load(){
 if(loading||document.hidden)return;
 loading=true;const epoch=displayEpoch;invalidateEditor();editorControls();
 try{
  const [editor,inventory]=await Promise.all([invoke("get_settings_editor"),invoke("display_info").then(ids=>({ids}),error=>({error}))]);
  if(epoch!==displayEpoch||document.hidden)return;
  if(editor?.persistence_available===false)throw Error("Settings file unavailable or invalid. Capture starts paused; repair the file and restart OpenSill before saving.");
  if(typeof editor?.token!=="string"||!editor.token||editor.persistence_available!==true)throw Error("Invalid settings editor response");
  settings=panelSettings(editor.value);token=editor.token;
  let displayWarning="";
  try{if(inventory.error)throw inventory.error;renderDisplays(inventory.ids);}
  catch(e){renderDisplays([]);displayWarning=" · Monitor inventory unavailable; edit defaults or saved profiles, then refresh monitors. "+String(e);}
  for(const k of ["mode","translation_language","browser","terminal_directory","shortcut","shortener"])$(k).value=settings[k];
  for(const k of startupFlags)$(k).checked=settings[k];
  $("excluded_apps").value=settings.excluded_apps.join("\n");$("extra_translation_languages").value=settings.extra_translation_languages.join(", ");
  for(const g of ["text","links","files","developer","ai"])$("builtin-"+g).checked=!settings.disabled_builtin_groups.includes(g);
  $("profile").value="";display();statusFor(epoch,"Settings loaded"+displayWarning);
 }catch(e){if(epoch===displayEpoch&&!document.hidden){invalidateEditor();statusFor(epoch,String(e));}}
 finally{loading=false;editorControls();if(reloadOnReveal&&!document.hidden){reloadOnReveal=false;if(!settings)void load();}}
}
$("profile").addEventListener("change",()=>{if(document.hidden||!settings||saving||loading||picking)return;const next=$("profile").value;try{if(next&&!monitorIds.includes(next)&&!Object.hasOwn(settings.profiles,next))throw Error("Unknown display profile");capture();current=next;renderProfileOptions();display();}catch(e){$("profile").value=current;$("status").textContent=String(e);}});
$("form").addEventListener("submit",async e=>{e.preventDefault();if(document.hidden||!settings||saving||loading||picking)return;saving=true;const epoch=displayEpoch;editorControls();try{capture();for(const k of ["mode","translation_language","browser","terminal_directory","shortcut","shortener"])settings[k]=$(k).value;for(const k of startupFlags)settings[k]=$(k).checked;settings.disabled_builtin_groups=["text","links","files","developer","ai"].filter(g=>!$("builtin-"+g).checked);settings.extra_translation_languages=$("extra_translation_languages").value.split(",").map(x=>x.trim()).filter(Boolean);settings.excluded_apps=$("excluded_apps").value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean);validGlobalDraft(settings);const next=await invoke("save_settings",{value:structuredClone(settings),expectedToken:token});if(typeof next!=="string"||!next){invalidateEditor();throw Error("Save response unavailable; reload settings before editing");}token=next;showProfileState();renderProfileOptions();statusFor(epoch,"Saved");}catch(e){statusFor(epoch,String(e));}finally{saving=false;editorControls();}});
$("reload-settings").addEventListener("click",async()=>{if(document.hidden||saving||loading||picking||!window.confirm("Reload settings and discard unsaved changes?"))return;await load();});
$("reset-profile").addEventListener("click",()=>{if(document.hidden||saving||loading||picking||!current||!settings)return;if(!window.confirm("Reset this monitor profile to defaults? Unsaved edits to this profile will be discarded."))return;delete settings.profiles[current];display();renderProfileOptions();$("status").textContent="Profile will inherit defaults after saving";});
// Initial load is started after all listeners are registered.

function renderOrder(){
 const epoch=++orderEpoch,order=profile().widget_order,root=$("widget-order");root.replaceChildren();
 for(const [i,name] of order.entries()){
  const li=document.createElement("li"),label=document.createElement("span");label.textContent=name;li.append(label);
  for(const [title,delta] of [["Move up",-1],["Move down",1]]){
   const b=document.createElement("button");b.type="button";b.textContent=title;b.disabled=i+delta<0||i+delta>=order.length;
   b.addEventListener("click",()=>{if(document.hidden||epoch!==orderEpoch||saving||loading||picking||!settings)return;const j=i+delta;if(j<0||j>=order.length)return;try{const editable=editableProfile().widget_order;[editable[i],editable[j]]=[editable[j],editable[i]];$("reset-profile").disabled=!current;showProfileState();renderOrder();}catch(e){$("status").textContent=String(e);}});li.append(b);
  }root.append(li);
 }
}

let diagnosticsBusy=false;
async function diagnostics(copy=false){
 if(document.hidden||diagnosticsBusy)return;diagnosticsBusy=true;const epoch=diagnosticsEpoch;$("diagnostics-refresh").disabled=$("diagnostics-copy").disabled=true;
 $("diagnostics").value="";
 try{
  const report=await invoke("diagnostics");if(!object(report))throw Error("Diagnostic report unavailable");const text=JSON.stringify(report,null,2);
  if(epoch!==diagnosticsEpoch||document.hidden)return;
  if(!text)throw Error("Diagnostic report unavailable");
  $("diagnostics").value=text;
  if(copy){await invoke("copy_text",{text});if(epoch===diagnosticsEpoch&&!document.hidden)$("status").textContent="Diagnostic report copied";}
  else $("status").textContent="Diagnostic report refreshed";
 }catch(e){if(epoch===diagnosticsEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{diagnosticsBusy=false;$("diagnostics-refresh").disabled=$("diagnostics-copy").disabled=document.hidden;}
}
$("diagnostics-refresh").addEventListener("click",()=>diagnostics());
$("diagnostics-copy").addEventListener("click",()=>diagnostics(true));
document.addEventListener("visibilitychange",()=>{$("diagnostics-refresh").disabled=$("diagnostics-copy").disabled=document.hidden||diagnosticsBusy;if(document.hidden){displayEpoch++;diagnosticsEpoch++;$("diagnostics").value="";orderEpoch++;reloadOnReveal=false;}else if(settings){renderOrder();renderCopyTargets();}else if(loading){reloadOnReveal=true;}else if(!saving){void load();}editorControls();});

async function choosePath(kind){
 if(document.hidden||!settings||saving||loading||picking)return;
 picking=true;const epoch=displayEpoch;editorControls();
 try{
  const path=await invoke("choose_setting_path",{kind});
  if(epoch!==displayEpoch||document.hidden)return;
  if(path!==null){if(typeof path!=="string"||!path||path.length>1024)throw Error("Invalid picked path");$(kind).value=path;$("status").textContent="Path selected; save to apply";}
 }catch(e){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{picking=false;editorControls();}
}
$("choose-browser").addEventListener("click",()=>choosePath("browser"));
$("choose-terminal-directory").addEventListener("click",()=>choosePath("terminal_directory"));

async function openSeparateEditor(work){if(document.hidden||saving||loading||picking||aiOpening)return;aiOpening=true;const epoch=displayEpoch;editorControls();try{await work();}catch(e){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=String(e);}finally{aiOpening=false;editorControls();}}
$("open-ai-settings").addEventListener("click",()=>openSeparateEditor(()=>invoke("show_ai_settings")));
$("open-actions-settings").addEventListener("click",()=>openSeparateEditor(()=>invoke("show_actions")));
if(document.hidden)editorControls();else void load();
