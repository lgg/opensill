"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let busy=false;
function list(id,values){$(id).replaceChildren(...values.map(v=>{const li=document.createElement("li");li.textContent=v;return li;}));}
async function run(fn){if(busy)return;busy=true;$("controls").disabled=true;try{await fn();}catch(e){$("status").textContent=String(e);}finally{busy=false;$("controls").disabled=false;}}
$("choose").addEventListener("click",()=>run(async()=>{const picked=await invoke("choose_images");if(picked===null){$("status").textContent="Cancelled";return;}list("files",picked.map(x=>x.path));list("output",[]);list("ocr-errors",[]);$("ocr-result").value="";$("status").textContent=picked.length+" images selected";}));
$("form").addEventListener("submit",e=>{e.preventDefault();run(async()=>{$("status").textContent="Processing locally…";list("output",[]);const out=await invoke("process_images",{format:$("format").value,width:Number($("width").value),height:Number($("height").value),quality:Number($("quality").value)});list("output",[...out.saved,...out.failed.map(f=>"Failed: "+f.file+" — "+f.error)]);$("status").textContent=out.cancelled?"Cancelled":out.saved.length+" files saved · "+out.failed.length+" failed";});});
run(async()=>list("files",(await invoke("image_files")).map(x=>x.path)));

$("ocr").addEventListener("click",()=>run(async()=>{$("status").textContent="Recognizing…";$("ocr-result").value="";list("ocr-errors",[]);const result=await invoke("recognize_images");$("ocr-result").value=result.text;list("ocr-errors",result.failed.map(f=>f.file+" — "+f.error));$("status").textContent=result.recognized+" recognized · "+result.empty+" no text · "+result.failed.length+" failed";}));
$("copy-ocr").addEventListener("click",()=>run(async()=>{if(!$("ocr-result").value.trim())throw Error("No recognized text to copy");await invoke("copy_text",{text:$("ocr-result").value});$("status").textContent="Copied";}));
