"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let busy=false,token=null,hasImages=false,ocrToken=null,knownLanguages=[],jobCounter=0,activeJob=null,outputEpoch=0;
async function job(work){
 const id=expected()+":"+(++jobCounter);
 activeJob=id;$("cancel-operation").disabled=false;
 try{return await work(id);}
 finally{activeJob=null;$("cancel-operation").disabled=true;}
}
$("cancel-operation").addEventListener("click",async()=>{
 const id=activeJob;
 if(id===null||$("cancel-operation").disabled)return;
 $("cancel-operation").disabled=true;
 try{
  const accepted=await invoke("cancel_image_operation",{operationId:id});
  if(activeJob!==id)return;
  $("status").textContent=accepted?"Cancellation requested…":"Operation has not started or already completed";
  if(!accepted)$("cancel-operation").disabled=false;
 }catch(e){if(activeJob===id){$("status").textContent=String(e);$("cancel-operation").disabled=false;}}
});
async function loadLanguages(){
 const previous=$("ocr-language").value;
 try{
  const languages=await invoke("ocr_languages");
  if(!Array.isArray(languages))throw Error("Invalid OCR language list");
  knownLanguages=languages.filter(x=>typeof x?.tag==="string"&&x.tag&&typeof x.name==="string");
  const auto=document.createElement("option");auto.value="";auto.textContent="Windows preferred language";
  $("ocr-language").replaceChildren(auto,...knownLanguages.map(item=>{
   const option=document.createElement("option");option.value=item.tag;option.textContent=item.name+" ("+item.tag+")";return option;
  }));
  const keep=knownLanguages.some(x=>x.tag===previous);
  $("ocr-language").value=keep?previous:"";
  if(previous&&!keep)resetOcr();
  $("ocr-language-status").textContent=knownLanguages.length?(!keep&&previous?"Previous language unavailable; using Windows preference. ":"")+knownLanguages.length+" installed OCR languages":"No installed OCR languages reported. Install a Windows OCR language pack.";
 }catch(e){
  // A transient enumeration error must not silently switch a manually
  // selected language. Existing choices are revalidated by the OCR worker.
  $("ocr-language-status").textContent="Could not list installed languages: "+String(e);
 }
}
$("reload-ocr-languages").addEventListener("click",()=>run(loadLanguages));
$("ocr-language").addEventListener("change",()=>{if(!busy){resetOcr();$("copy-ocr").disabled=true;}});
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
function clearOutput(){outputEpoch++;list("output",[]);}
function resetSelection(){
 token=null;hasImages=false;
 list("files",[]);clearOutput();resetOcr();
}
function applySelection(selection){
 token=selection.token;hasImages=selection.files.length>0;
 const reviewed=token;
 $("files").replaceChildren(...selection.files.map((file,index)=>{
  const li=document.createElement("li"),label=document.createElement("span");
  label.textContent=(index+1)+". "+file.path;li.append(label);
  for(const [operation,title,disabled] of [["up","Up",index===0],["down","Down",index===selection.files.length-1],["remove","Remove",false]]){
   const b=document.createElement("button");b.type="button";b.textContent=title;b.disabled=disabled;
   b.addEventListener("click",()=>run(async()=>{
    if(token!==reviewed)throw Error("Selection changed; reload images");
    try{applySelection(await invoke("edit_image_batch",{expectedToken:reviewed,index,operation}));}
    catch(e){resetSelection();try{await reload();}catch(_){}throw e;}
   }));li.append(b);
  }return li;
 }));clearOutput();resetOcr();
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
$("form").addEventListener("submit",e=>{e.preventDefault();return run(async()=>{$("status").textContent="Processing locally…";clearOutput();const resizeEnabled=$("resize-enabled").checked,format=$("format").value;const out=await job(operationId=>invoke("process_images",{format,resizeEnabled,width:resizeEnabled?Number($("width").value):0,height:resizeEnabled?Number($("height").value):0,quality:["jpg","pdf"].includes(format)?Number($("quality").value):100,expectedToken:expected(),operationId}));showOutput(out);$("status").textContent=(out.cancelled?"Cancelled · ":"")+out.saved.length+" files saved · "+out.failed.length+" failed";});});
function showOutput(out){
 const epoch=++outputEpoch,reviewed=token;
 const outputToken=typeof out.token==="string"&&out.token?out.token:null;
 const rows=out.saved.map((path,index)=>{
  const li=document.createElement("li"),label=document.createElement("span"),b=document.createElement("button");
  label.textContent=path;b.type="button";b.textContent="Reveal";b.disabled=outputToken===null;
  b.addEventListener("click",()=>run(()=>{
   if(outputToken===null||epoch!==outputEpoch||reviewed!==token||document.hidden)throw Error("Output list changed; choose a current result");
   return invoke("reveal_output",{expectedToken:outputToken,index});
  }));
  li.append(label,b);return li;
 });
 for(const failure of out.failed){const li=document.createElement("li");li.textContent="Failed: "+failure.file+" — "+failure.error;rows.push(li);}
 $("output").replaceChildren(...rows);
}
async function reload(){resetSelection();applySelection(await invoke("image_files"));}
$("reload-images").addEventListener("click",()=>run(reload));
run(async()=>{try{await reload();}finally{await loadLanguages();}});

$("ocr").addEventListener("click",()=>run(async()=>{$("status").textContent="Recognizing…";resetOcr();const language=$("ocr-language").value||null;if(language!==null&&!knownLanguages.some(x=>x.tag===language))throw Error("Choose an installed OCR language");
 const result=await job(operationId=>invoke("recognize_images",{expectedToken:expected(),language,operationId}));if(typeof result.token!=="string")throw Error("OCR result identity unavailable");ocrToken=result.token;$("ocr-result").value=result.text;list("ocr-errors",result.failed.map(f=>f.file+" — "+f.error));$("status").textContent=(result.cancelled?"Cancelled · ":"")+result.recognized+" recognized · "+result.empty+" no text · "+result.failed.length+" failed";}));
$("copy-ocr").addEventListener("click",()=>run(async()=>{
 if(ocrToken===null||!$("ocr-result").value.trim())throw Error("No recognized text to copy");
 if(await invoke("copy_ocr_text",{expectedToken:ocrToken})){$("status").textContent="Copied";return;}
 resetOcr();$("status").textContent="OCR result changed; recognize the images again";
}));
