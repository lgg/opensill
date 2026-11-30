"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let settings, current="";
const flags=["enabled","autohide","reserve_space","show_media","show_clipboard","show_context","show_call","show_clock","show_desktop","show_files","context_first","prefer_selection","show_quick_apps","show_preview"];
function profile(){return current?(settings.profiles[current]??=structuredClone(settings.default_profile)):settings.default_profile;}
function capture(){const p=profile();for(const key of flags)p[key]=$(key).checked;p.edge=$("edge").value;p.thickness=Number($("thickness").value);p.theme=$("theme").value;p.accent=$("accent").value;p.density=$("density").value;p.surface=$("surface").value;}
function display(){const p=profile();for(const key of flags)$(key).checked=p[key];for(const key of ["edge","thickness","theme","accent","density","surface"])$(key).value=p[key];renderOrder();}
async function load(){const [s,ids]=await Promise.all([invoke("get_settings"),invoke("display_info")]);settings=s;for(const id of [...new Set([...ids.map(d=>d.id),...Object.keys(s.profiles)])]){const option=document.createElement("option");option.value=id;const d=ids.find(x=>x.id===id);option.textContent=d?d.name+" · "+d.width+"×"+d.height+" · "+Math.round(d.scale*100)+"% · "+(d.panel_status||"unknown"):id.slice(0,24)+" (disconnected)";$("profile").append(option);}for(const k of ["mode","translation_language","browser","terminal_directory","shortcut"])$(k).value=s[k];$("excluded_apps").value=s.excluded_apps.join("\n");$("extra_translation_languages").value=s.extra_translation_languages.join(", ");for(const g of ["text","links","files","developer","ai"])$("builtin-"+g).checked=!s.disabled_builtin_groups.includes(g);display();}
$("profile").addEventListener("change",()=>{if(!settings)return;capture();current=$("profile").value;display();});
$("form").addEventListener("submit",async e=>{e.preventDefault();if(!settings)return;try{capture();for(const k of ["mode","translation_language","browser","terminal_directory","shortcut"])settings[k]=$(k).value;settings.disabled_builtin_groups=["text","links","files","developer","ai"].filter(g=>!$("builtin-"+g).checked);settings.extra_translation_languages=$("extra_translation_languages").value.split(",").map(x=>x.trim()).filter(Boolean);settings.excluded_apps=$("excluded_apps").value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean);if(!settings.default_profile.enabled&&settings.mode==="mirrored")throw Error("Keep the default mirrored panel enabled");await invoke("save_settings",{value:settings});$("status").textContent="Saved";}catch(e){$("status").textContent=String(e);}});
load().catch(e=>$("status").textContent=String(e));

function renderOrder(){
 const order=profile().widget_order,root=$("widget-order");root.replaceChildren();
 for(const [i,name] of order.entries()){
  const li=document.createElement("li"),label=document.createElement("span");label.textContent=name;li.append(label);
  for(const [title,delta] of [["Move up",-1],["Move down",1]]){
   const b=document.createElement("button");b.type="button";b.textContent=title;b.disabled=i+delta<0||i+delta>=order.length;
   b.addEventListener("click",()=>{const j=i+delta;[order[i],order[j]]=[order[j],order[i]];renderOrder();});li.append(b);
  }root.append(li);
 }
}

async function diagnostics(){try{const report=await invoke("diagnostics");$("diagnostics").value=JSON.stringify(report,null,2);return true;}catch(e){$("status").textContent=String(e);return false;}}
$("diagnostics-refresh").addEventListener("click",diagnostics);
$("diagnostics-copy").addEventListener("click",async()=>{if(!await diagnostics())return;try{await invoke("copy_text",{text:$("diagnostics").value});$("status").textContent="Diagnostic report copied";}catch(e){$("status").textContent=String(e);}});
