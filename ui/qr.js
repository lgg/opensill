"use strict";
const $=id=>document.getElementById(id),invoke=window.__TAURI__.core.invoke;
(async()=>{
 $("qr").hidden=true;
 try{
  const svg=await invoke("qr_data");
  if(typeof svg!=="string"||!svg.includes("<svg"))throw Error("Invalid QR data");
  $("qr").addEventListener("load",()=>{$("qr").hidden=false;$("status").textContent="Generated locally";});
  $("qr").addEventListener("error",()=>{$("qr").hidden=true;$("status").textContent="QR image could not be displayed";});
  $("qr").src="data:image/svg+xml;charset=utf-8,"+encodeURIComponent(svg);
 }catch(e){$("status").textContent=String(e);}
})();
