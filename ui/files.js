"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let busy=false,token=null,hasImages=false,ocrToken=null;
function resetOcr(){ocrToken=null;$("ocr-result").value="";list("ocr-errors",[]);}
function updateOptions(){
 const resize=$("resize-enabled").checked;
 $("width").disabled=$("height").disabled=!resize;
 $("quality").disabled=!["jpg","pdf"].includes($("format").value);
}
$("resize-enabled").addEventListener("change",updateOptions);
$("format").addEventListener("change",updateOptions);
updateOptions();
$("copy-ocr").disabled=true;
function resetSelection(){
 token=null;hasImages=false;
 list("files",[]);list("output",[]);resetOcr();
}
function applySelection(selection){
 token=selection.token;hasImages=selection.files.length>0;
 list("files",selection.files.map(x=>x.path));list("output",[]);resetOcr();
 $("status").textContent=selection.files.length+" images selected";
}
function expected(){if(!hasImages||token===null)throw Error("Choose or reload images first");return token;}
function list(id,values){$(id).replaceChildren(...values.map(v=>{const li=document.createElement("li");li.textContent=v;return li;}));}
async function run(fn){if(busy)return;busy=true;$("controls").disabled=true;try{await fn();}catch(e){$("status").textContent=String(e);}finally{busy=false;$("controls").disabled=false;$("process").disabled=$("ocr").disabled=!hasImages;$("copy-ocr").disabled=ocrToken===null||!$("ocr-result").value.trim();}}
$("choose").addEventListener("click",()=>run(async()=>{
 let picked;
 try{picked=await invoke("choose_images");}
 catch(e){resetSelection();try{await reload();}catch(_){}throw e;}
 if(picked===null){$("status").textContent="Cancelled";return;}applySelection(picked);
}));
$("form").addEventListener("submit",e=>{e.preventDefault();run(async()=>{$("status").textContent="Processing locally…";list("output",[]);const resizeEnabled=$("resize-enabled").checked,format=$("format").value;const out=await invoke("process_images",{format,resizeEnabled,width:resizeEnabled?Number($("width").value):0,height:resizeEnabled?Number($("height").value):0,quality:["jpg","pdf"].includes(format)?Number($("quality").value):100,expectedToken:expected()});list("output",[...out.saved,...out.failed.map(f=>"Failed: "+f.file+" — "+f.error)]);$("status").textContent=(out.cancelled?"Cancelled · ":"")+out.saved.length+" files saved · "+out.failed.length+" failed";});});
async function reload(){resetSelection();applySelection(await invoke("image_files"));}
$("reload-images").addEventListener("click",()=>run(reload));
run(reload);

$("ocr").addEventListener("click",()=>run(async()=>{$("status").textContent="Recognizing…";resetOcr();const result=await invoke("recognize_images",{expectedToken:expected()});if(typeof result.token!=="string")throw Error("OCR result identity unavailable");ocrToken=result.token;$("ocr-result").value=result.text;list("ocr-errors",result.failed.map(f=>f.file+" — "+f.error));$("status").textContent=result.recognized+" recognized · "+result.empty+" no text · "+result.failed.length+" failed";}));
$("copy-ocr").addEventListener("click",()=>run(async()=>{
 if(ocrToken===null||!$("ocr-result").value.trim())throw Error("No recognized text to copy");
 if(await invoke("copy_ocr_text",{expectedToken:ocrToken})){$("status").textContent="Copied";return;}
 resetOcr();$("status").textContent="OCR result changed; recognize the images again";
}));
