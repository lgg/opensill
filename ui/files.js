"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let busy=false;
function list(id,values){$(id).replaceChildren(...values.map(v=>{const li=document.createElement("li");li.textContent=v;return li;}));}
async function run(fn){if(busy)return;busy=true;try{await fn();}catch(e){$("status").textContent=String(e);}finally{busy=false;}}
$("choose").addEventListener("click",()=>run(async()=>{await invoke("choose_images");list("files",(await invoke("image_files")).map(x=>x.path));}));
$("form").addEventListener("submit",e=>{e.preventDefault();run(async()=>{$("status").textContent="Processing locally…";const out=await invoke("process_images",{format:$("format").value,width:Number($("width").value),height:Number($("height").value),quality:Number($("quality").value)});list("output",out);$("status").textContent=out.length?out.length+" files saved":"Cancelled";});});
run(async()=>list("files",(await invoke("image_files")).map(x=>x.path)));

$("ocr").addEventListener("click",()=>run(async()=>{$("status").textContent="Recognizing…";$("ocr-result").value=await invoke("recognize_images");$("status").textContent="OCR complete";}));
$("copy-ocr").addEventListener("click",()=>run(async()=>{await invoke("copy_text",{text:$("ocr-result").value});$("status").textContent="Copied";}));
