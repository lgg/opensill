"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let entries=[],busy=false;
async function run(work){if(busy)return;busy=true;try{await work();}catch(e){$("status").textContent=String(e);}finally{busy=false;}}
function render(){
  const query=$("search").value.toLocaleLowerCase();
  $("entries").replaceChildren();
  for(const row of entries.filter(r=>r.preview.toLocaleLowerCase().includes(query))){
    const li=document.createElement("li"), span=document.createElement("span");
    span.textContent=row.kind+" · "+row.preview;li.append(span);
    for(const [label,cmd] of [["Copy","history_copy"],["Delete","history_remove"]]){
      const b=document.createElement("button");b.textContent=label;b.addEventListener("click",()=>run(async()=>{await invoke(cmd,{id:row.id});await load();}));li.append(b);
    }
    $("entries").append(li);
  }
}
async function load(){const [enabled,rows]=await Promise.all([invoke("history_enabled"),invoke("history_entries")]);$("enabled").checked=enabled;entries=rows;render();$("status").textContent=entries.length+" items · "+(enabled?"Recording future copies":"Recording disabled");}
$("enabled").addEventListener("change",()=>run(async()=>{await invoke("set_history_enabled",{enabled:$("enabled").checked});await load();}));
$("refresh").addEventListener("click",()=>run(load));
$("clear").addEventListener("click",()=>run(async()=>{if(!window.confirm("Delete all stored clipboard history?"))return;await invoke("history_clear");await load();}));
$("search").addEventListener("input",render);
run(load);

$("native-load").addEventListener("click",()=>run(async()=>{
    $("native-items").replaceChildren();
    const items=await invoke("native_history_entries");
    for(const item of items){const li=document.createElement("li"),span=document.createElement("span"),b=document.createElement("button");span.textContent=item.preview;b.textContent="Copy";b.addEventListener("click",()=>run(async()=>{await invoke("native_history_restore",{id:item.id});$("status").textContent="Restored Windows history item";}));li.append(span,b);$("native-items").append(li);}
    $("status").textContent=items.length+" Windows history items";
}));
