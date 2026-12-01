"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let items=[],busy=false,folder=null,omitted=0,token=null,epoch=0,resumePending=false,checked=new Set(),visibilityEpoch=0,rowControls=[];
async function run(fn){
 if(busy||document.hidden)return;busy=true;const visibility=visibilityEpoch;updateControls();
 try{await fn();}catch(e){if(visibility===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{busy=false;updateControls();if(resumePending&&!document.hidden){resumePending=false;void run(reload);}}
}
function reset(){epoch++;checked.clear();items=[];folder=null;omitted=0;token=null;$("folder").hidden=true;$("folder-path").textContent="";render();}
async function dispatch(expectedToken,expectedEpoch,action,index=null){
 if(expectedToken===null||expectedToken!==token||expectedEpoch!==epoch||document.hidden)throw Error("Reload file selection first");
 try{const status=await invoke("selected_path_action",{expectedToken,action,index});if(expectedEpoch===epoch&&!document.hidden){if(typeof status!=="string"||!status)throw Error("Path action outcome unavailable");$("status").textContent=status;}}
 catch(e){if(expectedEpoch!==epoch||document.hidden)return;if(String(e).includes("File selection changed"))reset();throw e;}
}
function control(name,action,index){const b=document.createElement("button"),expected=token,reviewed=epoch;b.textContent=name;rowControls.push(b);b.addEventListener("click",()=>run(()=>dispatch(expected,reviewed,action,index)));return b;}
function subsetControls(){
 const count=checked.size,images=[...checked].every(i=>items[i]?.image),unavailable=busy||document.hidden||!token;
 $("checked-count").textContent=count+" checked";
 $("copy-checked").disabled=unavailable||!count;
 $("images-checked").disabled=unavailable||!count||count>20||!images;
 $("check-all").disabled=unavailable||!items.length||count===items.length;
 $("check-images").disabled=unavailable||!items.some(x=>x.image);
 $("clear-checked").disabled=unavailable||!count;
}
function updateControls(){
 const unavailable=busy||document.hidden||!token;
 $("reload-paths").disabled=busy||document.hidden;
 for(const control of rowControls)control.disabled=unavailable;
 $("copy-all").disabled=unavailable||!items.length;
 const imageCount=items.filter(x=>x.image).length;
 $("images").disabled=unavailable||!imageCount||imageCount>20;
 for(const id of ["folder-open","folder-terminal","folder-copy"])$(id).disabled=unavailable||!folder;
 subsetControls();
}
function render(){
 $("items").replaceChildren();rowControls=[];
 for(const [index,item] of items.entries()){
   const li=document.createElement("li"),label=document.createElement("span");
   const check=document.createElement("input"),reviewed=epoch;check.type="checkbox";rowControls.push(check);check.checked=checked.has(index);check.setAttribute("aria-label","Check "+item.path);
   check.addEventListener("change",()=>{if(busy||document.hidden||reviewed!==epoch){check.checked=checked.has(index);return;}if(check.checked)checked.add(index);else checked.delete(index);subsetControls();});
   label.textContent=(item.directory?"Folder: ":"File: ")+item.path;li.append(label,check);
   li.append(control("Copy","copy",index),control("Reveal","reveal",index),control("Terminal here","terminal",index));
   if(item.directory)li.append(control("Open folder","open_folder",index));
   else if(item.document)li.append(control("Open document","open_document",index));
   if(item.image)li.append(control("Image tools","images",index));
   $("items").append(li);
 }
 updateControls();
 const imageCount=items.filter(x=>x.image).length;
 $("copy-all").textContent=omitted?"Copy shown paths":"Copy all paths";
 $("status").textContent=items.length+" local items"+(omitted?" · "+omitted+" unavailable or beyond selection limit":"")+(imageCount>20?" · Batch limit: 20 images; use individual tools or select fewer":"");
}
$("check-all").addEventListener("click",()=>{if(busy||document.hidden||!token)return;checked=new Set(items.map((_,i)=>i));epoch++;render();});
$("check-images").addEventListener("click",()=>{if(busy||document.hidden||!token)return;checked=new Set(items.flatMap((item,i)=>item.image?[i]:[]));epoch++;render();});
$("clear-checked").addEventListener("click",()=>{if(busy||document.hidden||!token)return;checked.clear();epoch++;render();});
async function subset(action){
 const expectedToken=token,reviewed=epoch,indices=[...checked].sort((a,b)=>a-b);
 if(!expectedToken||!indices.length||document.hidden)return;
 if(action==="images"&&(indices.length>20||indices.some(i=>!items[i]?.image)))return;
 try{
  const result=await invoke("selected_subset_action",{expectedToken,indices,action});
  if(reviewed===epoch&&!document.hidden){if(typeof result!=="string"||!result)throw Error("Path action outcome unavailable");$("status").textContent=result;}
 }catch(e){if(reviewed!==epoch||document.hidden)return;if(String(e).includes("File selection changed"))reset();throw e;}
}
$("copy-checked").addEventListener("click",()=>run(()=>subset("copy")));
$("images-checked").addEventListener("click",()=>run(()=>subset("images")));
$("copy-all").addEventListener("click",()=>run(()=>{if(!items.length)throw Error("No local paths to copy");return dispatch(token,epoch,"copy_all");}));
$("images").addEventListener("click",()=>run(()=>{const count=items.filter(x=>x.image).length;if(!count||count>20)throw Error("Choose 1–20 images");return dispatch(token,epoch,"images");}));
for(const [id,action] of [["folder-open","open_folder"],["folder-terminal","terminal"],["folder-copy","copy_folder"]])$(id).addEventListener("click",()=>run(()=>{if(!folder)throw Error("No local folder selected");return dispatch(token,epoch,action);}));
async function reload(){
 reset();const requested=epoch;$("status").textContent="Loading selection…";
 const result=await invoke("selected_paths");
 if(requested!==epoch||document.hidden)return;
 if(typeof result?.token!=="string"||!result.token||!Array.isArray(result.items)||result.items.length>100||
    !Number.isSafeInteger(result.omitted)||result.omitted<0||
    !(result.folder===null||typeof result.folder==="string"&&result.folder.length>0)||
    result.items.some(item=>typeof item?.path!=="string"||!item.path||typeof item.directory!=="boolean"||
      typeof item.image!=="boolean"||typeof item.document!=="boolean"||item.directory&&(item.image||item.document)))throw Error("Invalid file selection");
 ({items,folder,omitted,token}=result);
 $("folder").hidden=!folder;$("folder-path").textContent=folder||"";render();
}
$("reload-paths").addEventListener("click",()=>run(reload));
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){visibilityEpoch++;reset();resumePending=false;$("status").textContent="Selection hidden";return;}
 if(busy){resumePending=true;return;}void run(reload);
});
if(document.hidden)reset();else run(reload);
