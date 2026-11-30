"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let settings, current="";
const flags=["enabled","autohide","reserve_space","show_media","show_clipboard","show_context","show_call","show_clock","show_desktop","show_files","context_first"];
function profile(){return current?(settings.profiles[current]??=structuredClone(settings.default_profile)):settings.default_profile;}
function capture(){const p=profile();for(const key of flags)p[key]=$(key).checked;p.edge=$("edge").value;p.thickness=Number($("thickness").value);p.theme=$("theme").value;}
function display(){const p=profile();for(const key of flags)$(key).checked=p[key];for(const key of ["edge","thickness","theme"])$(key).value=p[key];}
async function load(){const [s,ids]=await Promise.all([invoke("get_settings"),invoke("display_info")]);settings=s;for(const id of [...new Set([...ids.map(d=>d.id),...Object.keys(s.profiles)])]){const option=document.createElement("option");option.value=id;const d=ids.find(x=>x.id===id);option.textContent=d?d.name+" · "+d.width+"×"+d.height+" · "+Math.round(d.scale*100)+"%":id.slice(0,24)+" (disconnected)";$("profile").append(option);}for(const k of ["mode","translation_language","browser","terminal_directory","shortcut"])$(k).value=s[k];$("excluded_apps").value=s.excluded_apps.join("\n");display();}
$("profile").addEventListener("change",()=>{if(!settings)return;capture();current=$("profile").value;display();});
$("form").addEventListener("submit",async e=>{e.preventDefault();if(!settings)return;try{capture();for(const k of ["mode","translation_language","browser","terminal_directory","shortcut"])settings[k]=$(k).value;settings.excluded_apps=$("excluded_apps").value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean);if(!settings.default_profile.enabled&&settings.mode==="mirrored")throw Error("Keep the default mirrored panel enabled");await invoke("save_settings",{value:settings});$("status").textContent="Saved";}catch(e){$("status").textContent=String(e);}});
load().catch(e=>$("status").textContent=String(e));
