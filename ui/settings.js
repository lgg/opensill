"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let settings,current="",token="",saving=false,loading=false,picking=false,orderEpoch=0,diagnosticsEpoch=0,displayEpoch=0,aiOpening=false;
const startupFlags=["clipboard_on_startup","selection_on_startup"];
const panelFields=["mode","default_profile","profiles","translation_language","browser","terminal_directory","shortener","excluded_apps","disabled_builtin_groups","extra_translation_languages","shortcut","clipboard_on_startup","selection_on_startup"];
function panelSettings(value){return Object.fromEntries(panelFields.map(key=>[key,value[key]]));}
const flags=["enabled","autohide","reserve_space","show_media","show_clipboard","show_context","show_call","show_clock","show_desktop","show_files","context_first","prefer_selection","show_quick_apps","show_preview","show_windows_history","show_metrics","show_countdown"];
function profile(){return current?(settings.profiles[current]||settings.default_profile):settings.default_profile;}
function editableProfile(){return current?(settings.profiles[current]??=structuredClone(settings.default_profile)):settings.default_profile;}
function capture(){const p=structuredClone(profile());for(const key of flags)p[key]=$(key).checked;p.edge=$("edge").value;p.thickness=Number($("thickness").value);p.theme=$("theme").value;p.accent=$("accent").value;p.density=$("density").value;p.surface=$("surface").value;if(!current){p.enabled=true;settings.default_profile=p;}else if(settings.profiles[current]||JSON.stringify(p)!==JSON.stringify(settings.default_profile)){settings.profiles[current]=p;}}
function display(){const p=profile();for(const key of flags)$(key).checked=p[key];for(const key of ["edge","thickness","theme","accent","density","surface"])$(key).value=p[key];$("enabled").disabled=!current;$("reset-profile").disabled=!current;showModeHelp();renderOrder();}
const modeHelp={
 mirrored:"Every enabled panel uses the default profile and shares the current context.",
 independent:"Each monitor can use its own profile; current clipboard and foreground context are shared.",
 follow_focus:"Only the focused display shows a panel, using the default profile.",
 hybrid:"Per-monitor profiles and shared widgets; contextual actions follow the focused display."
};
function showModeHelp(){const mode=$("mode").value;$("mode-help").textContent=modeHelp[mode]||"";$("profile-mode-help").textContent=current&&(mode==="mirrored"||mode==="follow_focus")?"This monitor override is saved for Independent or Hybrid mode; the current mode uses the default profile.":"";}
function renderDisplays(ids){
 if(!Array.isArray(ids)||ids.some(d=>typeof d?.id!=="string"||!d.id.startsWith("panel-")))throw Error("Invalid monitor inventory");
 const options=[],defaultOption=document.createElement("option");defaultOption.value="";defaultOption.textContent="Default";options.push(defaultOption);
 const known=new Set([...ids.map(d=>d.id),...Object.keys(settings.profiles),...(current?[current]:[])]);
 for(const id of known){
  const option=document.createElement("option");option.value=id;const d=ids.find(x=>x.id===id);
  option.textContent=d?d.name+" · "+d.width+"×"+d.height+" @ ("+d.x+", "+d.y+") · "+Math.round(d.scale*100)+"% · work "+d.work_width+"×"+d.work_height+(d.focused?" · focused":"")+" · "+(d.panel_status||"unknown"):id.slice(0,24)+" (disconnected)";
  options.push(option);
 }
 $("profile").replaceChildren(...options);$("profile").value=current;
}
$("mode").addEventListener("change",()=>{if(settings&&!document.hidden)showModeHelp();});
async function refreshDisplays(){
 if(document.hidden||!settings||saving||loading||picking)return;
 picking=true;const epoch=displayEpoch;$("editor-fields").disabled=$("save-settings").disabled=$("reload-settings").disabled=true;
 try{
  const ids=await invoke("display_info");
  if(epoch!==displayEpoch||document.hidden)return;
  // Do not reload preferences or replace the current draft. The selection
  // remains available even if its monitor disconnected during this edit.
  renderDisplays(ids);$("status").textContent="Monitor inventory refreshed; unsaved settings preserved";
 }catch(e){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{picking=false;$("editor-fields").disabled=$("save-settings").disabled=!settings;$("reload-settings").disabled=false;}
}
$("refresh-displays").addEventListener("click",refreshDisplays);
async function load(){if(loading)return;loading=true;settings=null;token="";$("editor-fields").disabled=true;$("save-settings").disabled=true;try{const [editor,ids]=await Promise.all([invoke("get_settings_editor"),invoke("display_info")]);if(editor.persistence_available===false){settings=null;token="";throw Error("Settings file unavailable or invalid. Capture starts paused; repair the file and restart OpenSill before saving.");}const s=panelSettings(editor.value);settings=s;token=editor.token;current="";renderDisplays(ids);for(const k of ["mode","translation_language","browser","terminal_directory","shortcut","shortener"])$(k).value=s[k];for(const k of startupFlags)$(k).checked=s[k]===true;$("excluded_apps").value=s.excluded_apps.join("\n");$("extra_translation_languages").value=s.extra_translation_languages.join(", ");for(const g of ["text","links","files","developer","ai"])$("builtin-"+g).checked=!s.disabled_builtin_groups.includes(g);$("profile").value="";display();}catch(e){settings=null;token="";throw e;}finally{loading=false;$("editor-fields").disabled=!settings;$("save-settings").disabled=!settings;}}
$("profile").addEventListener("change",()=>{if(document.hidden||!settings||saving||loading||picking)return;capture();current=$("profile").value;display();});
$("form").addEventListener("submit",async e=>{e.preventDefault();if(document.hidden||!settings||saving||loading||picking)return;saving=true;$("editor-fields").disabled=true;$("save-settings").disabled=true;try{capture();for(const k of ["mode","translation_language","browser","terminal_directory","shortcut","shortener"])settings[k]=$(k).value;for(const k of startupFlags)settings[k]=$(k).checked;settings.disabled_builtin_groups=["text","links","files","developer","ai"].filter(g=>!$("builtin-"+g).checked);settings.extra_translation_languages=$("extra_translation_languages").value.split(",").map(x=>x.trim()).filter(Boolean);settings.excluded_apps=$("excluded_apps").value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean);if(!settings.default_profile.enabled&&settings.mode==="mirrored")throw Error("Keep the default mirrored panel enabled");token=await invoke("save_settings",{value:structuredClone(settings),expectedToken:token});$("status").textContent="Saved";}catch(e){$("status").textContent=String(e);}finally{saving=false;$("editor-fields").disabled=false;$("save-settings").disabled=false;}});
$("reload-settings").addEventListener("click",async()=>{if(document.hidden||saving||loading||picking||!window.confirm("Reload settings and discard unsaved changes?"))return;try{await load();$("status").textContent="Reloaded";}catch(e){$("status").textContent=String(e);}});
$("reset-profile").addEventListener("click",()=>{if(document.hidden||saving||loading||picking||!current||!settings)return;delete settings.profiles[current];display();$("status").textContent="Profile will inherit defaults after saving";});
load().catch(e=>$("status").textContent=String(e));

function renderOrder(){
 const epoch=++orderEpoch,order=profile().widget_order,root=$("widget-order");root.replaceChildren();
 for(const [i,name] of order.entries()){
  const li=document.createElement("li"),label=document.createElement("span");label.textContent=name;li.append(label);
  for(const [title,delta] of [["Move up",-1],["Move down",1]]){
   const b=document.createElement("button");b.type="button";b.textContent=title;b.disabled=i+delta<0||i+delta>=order.length;
   b.addEventListener("click",()=>{if(document.hidden||epoch!==orderEpoch||saving||loading||picking||!settings)return;const j=i+delta;const editable=editableProfile().widget_order;[editable[i],editable[j]]=[editable[j],editable[i]];$("reset-profile").disabled=!current;renderOrder();});li.append(b);
  }root.append(li);
 }
}

let diagnosticsBusy=false;
async function diagnostics(copy=false){
 if(document.hidden||diagnosticsBusy)return;diagnosticsBusy=true;const epoch=diagnosticsEpoch;$("diagnostics-refresh").disabled=$("diagnostics-copy").disabled=true;
 $("diagnostics").value="";
 try{
  const report=await invoke("diagnostics");const text=JSON.stringify(report,null,2);
  if(epoch!==diagnosticsEpoch||document.hidden)return;
  if(!text)throw Error("Diagnostic report unavailable");
  $("diagnostics").value=text;
  if(copy){await invoke("copy_text",{text});if(epoch===diagnosticsEpoch&&!document.hidden)$("status").textContent="Diagnostic report copied";}
  else $("status").textContent="Diagnostic report refreshed";
 }catch(e){if(epoch===diagnosticsEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{diagnosticsBusy=false;$("diagnostics-refresh").disabled=$("diagnostics-copy").disabled=false;}
}
$("diagnostics-refresh").addEventListener("click",()=>diagnostics());
$("diagnostics-copy").addEventListener("click",()=>diagnostics(true));
document.addEventListener("visibilitychange",()=>{if(document.hidden){displayEpoch++;diagnosticsEpoch++;$("diagnostics").value="";orderEpoch++;}else if(settings)renderOrder();});

async function choosePath(kind){
 if(document.hidden||!settings||saving||loading||picking)return;
 picking=true;const epoch=displayEpoch;$("editor-fields").disabled=true;$("save-settings").disabled=true;$("reload-settings").disabled=true;
 try{
  const path=await invoke("choose_setting_path",{kind});
  if(epoch!==displayEpoch||document.hidden)return;
  if(path!==null&&path!==undefined){if(typeof path!=="string"||!path)throw Error("Invalid picked path");$(kind).value=path;$("status").textContent="Path selected; save to apply";}
 }catch(e){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{picking=false;$("editor-fields").disabled=!settings;$("save-settings").disabled=!settings;$("reload-settings").disabled=false;}
}
$("choose-browser").addEventListener("click",()=>choosePath("browser"));
$("choose-terminal-directory").addEventListener("click",()=>choosePath("terminal_directory"));

$("open-ai-settings").addEventListener("click",async()=>{if(document.hidden||saving||loading||picking||aiOpening)return;aiOpening=true;const epoch=displayEpoch;$("open-ai-settings").disabled=true;try{await invoke("show_ai_settings");}catch(e){if(epoch===displayEpoch&&!document.hidden)$("status").textContent=String(e);}finally{aiOpening=false;$("open-ai-settings").disabled=false;}});
