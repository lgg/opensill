"use strict";
const $=id=>document.getElementById(id),invoke=window.__TAURI__.core.invoke;
let generation=0,token=null,busy=false,loading=false;
function controls(){const disabled=busy||loading||document.hidden||token===null;$("copy-qr").disabled=$("save-qr").disabled=disabled;$("reload-qr").disabled=busy||loading||document.hidden;}
function reset(){
 generation++;token=null;loading=false;controls();const image=$("qr");image.hidden=true;
 image.removeAttribute("src");
}
async function load(){
 if(document.hidden)return;
 reset();const reviewed=generation;loading=true;controls();
 $("status").textContent="Loading QR…";
 try{
  const view=await invoke("qr_data");
  if(reviewed!==generation||document.hidden)return;
  if(typeof view?.svg!=="string"||view.svg.length>2*1024*1024||!view.svg.includes("<svg")||typeof view.token!=="string"||!view.token)throw Error("Invalid QR data");
  const {svg}=view;
  const source="data:image/svg+xml;charset=utf-8,"+encodeURIComponent(svg);
  // A new element owns each decode, so old queued events cannot be
  // delivered to listeners attached to the replacement image.
  const old=$("qr"),image=document.createElement("img");
  image.id="qr";image.alt=old.alt||"QR code";image.hidden=true;
  const current=()=>reviewed===generation&&!document.hidden&&$("qr")===image;
  image.addEventListener("load",()=>{if(current()){image.hidden=false;token=view.token;controls();$("status").textContent="Generated locally";}});
  image.addEventListener("error",()=>{if(current()){image.hidden=true;token=null;controls();$("status").textContent="QR image could not be displayed";}});
  old.replaceWith(image);image.src=source;
 }catch(e){if(reviewed===generation&&!document.hidden)$("status").textContent=String(e);}
 finally{if(reviewed===generation){loading=false;controls();}}
}
async function exportQr(save){
 if(busy||loading||document.hidden||token===null)return;
 const expectedToken=token,reviewed=generation;busy=true;controls();
 try{
  const path=save?await invoke("save_qr",{expectedToken}):await invoke("copy_qr",{expectedToken});
  if(reviewed===generation&&!document.hidden){
    if(save&&path!==null&&(typeof path!=="string"||!path))throw Error("QR save outcome unavailable; check the destination");
    $("status").textContent=save?(path===null?"Cancelled":"Saved: "+path):"QR copied as image";
  }
 }catch(e){if(reviewed===generation&&!document.hidden)$("status").textContent=String(e);}
 finally{busy=false;controls();}
}
$("reload-qr").addEventListener("click",()=>{if(!busy&&!loading&&!document.hidden)return load();});
$("copy-qr").addEventListener("click",()=>exportQr(false));
$("save-qr").addEventListener("click",()=>exportQr(true));
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){reset();$("status").textContent="QR hidden";}else void load();
});
if(document.hidden)reset();else void load();
