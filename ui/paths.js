"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let items=[],busy=false,folder=null,omitted=0,token=null;
async function run(fn){if(busy)return;busy=true;try{await fn();}catch(e){$("status").textContent=String(e);}finally{busy=false;}}
function reset(){items=[];folder=null;omitted=0;token=null;$("folder").hidden=true;$("folder-path").textContent="";render();}
async function checked(expectedToken,fn){
 if(expectedToken===null||expectedToken!==token)throw Error("Reload file selection first");
 try{await invoke("validate_selected_paths",{expectedToken});}
 catch(e){reset();throw e;}
 return fn();
}
function control(name,fn){const b=document.createElement("button"),expected=token;b.textContent=name;b.addEventListener("click",()=>run(()=>checked(expected,fn)));return b;}
function render(){
 $("items").replaceChildren();
 for(const item of items){
   const li=document.createElement("li"),label=document.createElement("span");
   label.textContent=(item.directory?"Folder: ":"File: ")+item.path;li.append(label);
   li.append(control("Copy",async()=>{await invoke("copy_text",{text:item.path});$("status").textContent="Path copied";}),control("Reveal",()=>invoke("reveal_path",{text:item.path})),control("Terminal here",()=>invoke("terminal_here",{text:item.path})));
   if(item.directory)li.append(control("Open folder",()=>invoke("open_folder",{text:item.path})));
   else if(item.document)li.append(control("Open document",()=>invoke("open_document",{text:item.path})));
   if(item.image)li.append(control("Image tools",()=>invoke("context_images",{paths:[item.path]})));
   $("items").append(li);
 }
 $("copy-all").disabled=!items.length;
 const imageCount=items.filter(x=>x.image).length;
 $("images").disabled=imageCount===0||imageCount>20;
 $("copy-all").textContent=omitted?"Copy shown paths":"Copy all paths";
 $("status").textContent=items.length+" local items"+(omitted?" · "+omitted+" unavailable or beyond selection limit":"")+(imageCount>20?" · Batch limit: 20 images; use individual tools or select fewer":"");
}
$("copy-all").addEventListener("click",()=>run(()=>checked(token,async()=>{if(!items.length)throw Error("No local paths to copy");await invoke("copy_text",{text:items.map(x=>x.path).join("\n")});$("status").textContent="Paths copied";})));
$("images").addEventListener("click",()=>run(()=>checked(token,()=>{const paths=items.filter(x=>x.image).map(x=>x.path);if(!paths.length||paths.length>20)throw Error("Choose 1–20 images");return invoke("context_images",{paths});})));
function selectedFolder(){if(!folder)throw Error("No local folder selected");return folder;}
$("folder-open").addEventListener("click",()=>run(()=>checked(token,()=>invoke("open_folder",{text:selectedFolder()}))));
$("folder-terminal").addEventListener("click",()=>run(()=>checked(token,()=>invoke("terminal_here",{text:selectedFolder()}))));
$("folder-copy").addEventListener("click",()=>run(()=>checked(token,async()=>{if(!folder)throw Error("No local folder to copy");await invoke("copy_text",{text:folder});$("status").textContent="Folder path copied";})));
async function reload(){
 reset();$("status").textContent="Loading selection…";
 const result=await invoke("selected_paths");({items,folder,omitted,token}=result);
 $("folder").hidden=!folder;$("folder-path").textContent=folder||"";render();
}
$("reload-paths").addEventListener("click",()=>run(reload));
run(reload);
