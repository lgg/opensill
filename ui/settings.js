"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let settings, current="";
const flags=["enabled","autohide","show_media","show_clipboard","show_context"];
function profile(){return current?(settings.profiles[current]??=structuredClone(settings.default_profile)):settings.default_profile;}
function capture(){const p=profile();for(const key of flags)p[key]=$(key).checked;p.edge=$("edge").value;p.thickness=Number($("thickness").value);p.theme=$("theme").value;}
function display(){const p=profile();for(const key of flags)$(key).checked=p[key];for(const key of ["edge","thickness","theme"])$(key).value=p[key];}
async function load(){const [s,ids]=await Promise.all([invoke("get_settings"),invoke("panel_ids")]);settings=s;for(const id of [...new Set([...ids,...Object.keys(s.profiles)])]){const option=document.createElement("option");option.value=id;option.textContent=id;$("profile").append(option);}for(const k of ["mode","translation_language","browser","terminal_directory","shortcut"])$(k).value=s[k];display();}
$("profile").addEventListener("change",()=>{if(!settings)return;capture();current=$("profile").value;display();});
$("form").addEventListener("submit",async e=>{e.preventDefault();if(!settings)return;try{capture();for(const k of ["mode","translation_language","browser","terminal_directory","shortcut"])settings[k]=$(k).value;if(!settings.default_profile.enabled&&settings.mode==="mirrored")throw Error("Keep the default mirrored panel enabled");await invoke("save_settings",{value:settings});$("status").textContent="Saved";}catch(e){$("status").textContent=String(e);}});
load().catch(e=>$("status").textContent=String(e));
