"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let items=[],busy=false,folder=null;
async function run(fn){if(busy)return;busy=true;try{await fn();}catch(e){$("status").textContent=String(e);}finally{busy=false;}}
function control(name,fn){const b=document.createElement("button");b.textContent=name;b.addEventListener("click",()=>run(fn));return b;}
function render(){
 $("items").replaceChildren();
 for(const item of items){
   const li=document.createElement("li"),label=document.createElement("span");
   label.textContent=(item.directory?"Folder: ":"File: ")+item.path;li.append(label);
   li.append(control("Copy",async()=>{await invoke("copy_text",{text:item.path});$("status").textContent="Path copied";}),control("Reveal",()=>invoke("reveal_path",{text:item.path})),control("Terminal here",()=>invoke("terminal_here",{text:item.path})));
   if(item.image)li.append(control("Image tools",()=>invoke("context_images",{paths:[item.path]})));
   $("items").append(li);
 }
 $("copy-all").disabled=!items.length;
 $("images").disabled=!items.some(x=>x.image);
 $("status").textContent=items.length+" local items";
}
$("copy-all").addEventListener("click",()=>run(async()=>{await invoke("copy_text",{text:items.map(x=>x.path).join("\n")});$("status").textContent="Paths copied";}));
$("images").addEventListener("click",()=>run(()=>invoke("context_images",{paths:items.filter(x=>x.image).map(x=>x.path).slice(0,20)})));
$("folder-open").addEventListener("click",()=>run(()=>invoke("open_folder",{text:folder})));
$("folder-terminal").addEventListener("click",()=>run(()=>invoke("terminal_here",{text:folder})));
$("folder-copy").addEventListener("click",()=>run(async()=>{await invoke("copy_text",{text:folder});$("status").textContent="Folder path copied";}));
run(async()=>{[items,folder]=await Promise.all([invoke("selected_paths"),invoke("selected_folder")]);$("folder").hidden=!folder;$("folder-path").textContent=folder||"";render();});
