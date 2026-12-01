"use strict";
const $=id=>document.getElementById(id),invoke=window.__TAURI__.core.invoke;
let generation=0;
function reset(){
 generation++;const image=$("qr");image.hidden=true;
 image.removeAttribute("src");
}
async function load(){
 reset();const reviewed=generation;
 $("status").textContent="Loading QR…";
 try{
  const svg=await invoke("qr_data");
  if(reviewed!==generation||document.hidden)return;
  if(typeof svg!=="string"||!svg.includes("<svg"))throw Error("Invalid QR data");
  const source="data:image/svg+xml;charset=utf-8,"+encodeURIComponent(svg);
  // A new element owns each decode, so old queued events cannot be
  // delivered to listeners attached to the replacement image.
  const old=$("qr"),image=document.createElement("img");
  image.id="qr";image.alt=old.alt||"QR code";image.hidden=true;
  const current=()=>reviewed===generation&&!document.hidden&&$("qr")===image;
  image.addEventListener("load",()=>{if(current()){image.hidden=false;$("status").textContent="Generated locally";}});
  image.addEventListener("error",()=>{if(current()){image.hidden=true;$("status").textContent="QR image could not be displayed";}});
  old.replaceWith(image);image.src=source;
 }catch(e){if(reviewed===generation&&!document.hidden)$("status").textContent=String(e);}
}
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){reset();$("status").textContent="QR hidden";}else void load();
});
if(document.hidden)reset();else void load();
