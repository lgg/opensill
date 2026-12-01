"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let items=[],busy=false,folder=null,omitted=0,token=null,epoch=0,resumePending=false;
async function run(fn){
 if(busy||document.hidden)return;busy=true;
 try{await fn();}catch(e){if(!document.hidden)$("status").textContent=String(e);}
 finally{busy=false;if(resumePending&&!document.hidden){resumePending=false;void run(reload);}}
}
function reset(){epoch++;items=[];folder=null;omitted=0;token=null;$("folder").hidden=true;$("folder-path").textContent="";render();}
async function dispatch(expectedToken,expectedEpoch,action,index=null){
 if(expectedToken===null||expectedToken!==token||expectedEpoch!==epoch||document.hidden)throw Error("Reload file selection first");
 try{const status=await invoke("selected_path_action",{expectedToken,action,index});if(expectedEpoch===epoch&&!document.hidden)$("status").textContent=status;}
 catch(e){if(expectedEpoch!==epoch||document.hidden)return;if(String(e).includes("File selection changed"))reset();throw e;}
}
function control(name,action,index){const b=document.createElement("button"),expected=token,reviewed=epoch;b.textContent=name;b.addEventListener("click",()=>run(()=>dispatch(expected,reviewed,action,index)));return b;}
function render(){
 $("items").replaceChildren();
 for(const [index,item] of items.entries()){
   const li=document.createElement("li"),label=document.createElement("span");
   label.textContent=(item.directory?"Folder: ":"File: ")+item.path;li.append(label);
   li.append(control("Copy","copy",index),control("Reveal","reveal",index),control("Terminal here","terminal",index));
   if(item.directory)li.append(control("Open folder","open_folder",index));
   else if(item.document)li.append(control("Open document","open_document",index));
   if(item.image)li.append(control("Image tools","images",index));
   $("items").append(li);
 }
 $("copy-all").disabled=!items.length;
 const imageCount=items.filter(x=>x.image).length;
 $("images").disabled=imageCount===0||imageCount>20;
 $("copy-all").textContent=omitted?"Copy shown paths":"Copy all paths";
 for(const id of ["folder-open","folder-terminal","folder-copy"])$(id).disabled=!folder;
 $("status").textContent=items.length+" local items"+(omitted?" · "+omitted+" unavailable or beyond selection limit":"")+(imageCount>20?" · Batch limit: 20 images; use individual tools or select fewer":"");
}
$("copy-all").addEventListener("click",()=>run(()=>{if(!items.length)throw Error("No local paths to copy");return dispatch(token,epoch,"copy_all");}));
$("images").addEventListener("click",()=>run(()=>{const count=items.filter(x=>x.image).length;if(!count||count>20)throw Error("Choose 1–20 images");return dispatch(token,epoch,"images");}));
for(const [id,action] of [["folder-open","open_folder"],["folder-terminal","terminal"],["folder-copy","copy_folder"]])$(id).addEventListener("click",()=>run(()=>{if(!folder)throw Error("No local folder selected");return dispatch(token,epoch,action);}));
async function reload(){
 reset();const requested=epoch;$("status").textContent="Loading selection…";
 const result=await invoke("selected_paths");
 if(requested!==epoch||document.hidden)return;
 if(typeof result?.token!=="string"||!Array.isArray(result.items))throw Error("Invalid file selection");
 ({items,folder,omitted,token}=result);
 $("folder").hidden=!folder;$("folder-path").textContent=folder||"";render();
}
$("reload-paths").addEventListener("click",()=>run(reload));
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){reset();resumePending=false;$("status").textContent="Selection hidden";return;}
 if(busy){resumePending=true;return;}void run(reload);
});
if(document.hidden)reset();else run(reload);
