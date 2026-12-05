"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let busy=false,token=null,hasImages=false,ocrToken=null,knownLanguages=[],jobCounter=0,activeJob=null,outputEpoch=0;
let selectionModel=null,outputModel=null,ocrModel=null,viewEpoch=0,statusMessage="",cancelPending=false,previewEpoch=0,progressPoll=null,progressFailures=0;
function status(message){statusMessage=message;if(!document.hidden)$("status").textContent=message;}
function updateControls(){
 $("controls").disabled=busy||document.hidden;
 $("append-images").disabled=busy||document.hidden||token===null||(selectionModel?.files.length??0)>=20;
 $("process").disabled=$("ocr").disabled=busy||document.hidden||!hasImages;
 $("copy-ocr").disabled=$("save-ocr").disabled=busy||document.hidden||ocrToken===null||!$("ocr-result").value.trim();
 $("cancel-operation").disabled=document.hidden||activeJob===null||cancelPending;
 $("copy-output-paths").disabled=busy||document.hidden||!outputModel?.token||!outputModel.saved.length;
}
function clearProgress(){
 progressPoll=null;
 progressFailures=0;
 $("job-progress").hidden=true;
 $("job-progress-label").textContent="";
}
function progressUnavailable(id,epoch){
 if(activeJob!==id||epoch!==viewEpoch||document.hidden)return;
 progressFailures++;
 if(progressFailures>=2){
  $("job-progress").hidden=true;
  $("job-progress-label").textContent="Progress unavailable · operation may still be running";
 }
}
async function pollProgress(){
 const id=activeJob,epoch=viewEpoch;
 if(id===null||progressPoll!==null||document.hidden)return;
 // A pending IPC belongs to this view/job only. An obsolete request must
 // neither block the next job nor release a newer request's polling lease.
 const poll={id,epoch};
 progressPoll=poll;
 try{
  const result=await invoke("image_operation_progress",{operationId:id});
  if(progressPoll!==poll||activeJob!==id||epoch!==viewEpoch||document.hidden)return;
  const labels={choose_folder:"Choose output folder",prepare_pdf:"Processing PDF pages",save_pdf:"Saving PDF",convert:"Converting images",ocr:"Recognizing images"};
  if(!result||!Object.hasOwn(labels,result.phase)||typeof result.cancelled!=="boolean"||!Number.isInteger(result.total)||result.total<1||result.total>20||!Number.isInteger(result.completed)||result.completed<0||result.completed>result.total){progressUnavailable(id,epoch);return;}
  progressFailures=0;
  $("job-progress").max=result.total;$("job-progress").value=result.completed;$("job-progress").hidden=false;
  $("job-progress-label").textContent=(result.cancelled?"Cancellation requested · ":"")+labels[result.phase]+" · "+result.completed+"/"+result.total;
 }catch(_){if(progressPoll===poll)progressUnavailable(id,epoch);}
 finally{if(progressPoll===poll)progressPoll=null;}
}
setInterval(pollProgress,500);
async function job(work){
 const id=expected()+":"+(++jobCounter);
 activeJob=id;cancelPending=false;clearProgress();updateControls();
 try{return await work(id);}
 finally{activeJob=null;cancelPending=false;clearProgress();updateControls();}
}
$("cancel-operation").addEventListener("click",async()=>{
 const id=activeJob;
 if(document.hidden||id===null||cancelPending||$("cancel-operation").disabled)return;
 cancelPending=true;updateControls();
 try{
  const accepted=await invoke("cancel_image_operation",{operationId:id});
  if(activeJob!==id)return;
  if(typeof accepted!=="boolean")throw Error("Cancellation outcome unavailable; operation may still be active");
  status(accepted?"Cancellation requested…":"Operation has not started or already completed");
  if(!accepted){cancelPending=false;updateControls();}
 }catch(e){if(activeJob===id){status(String(e));cancelPending=false;updateControls();}}
});
async function loadLanguages(){
 const previous=$("ocr-language").value;
 try{
  const languages=await invoke("ocr_languages");
  if(!Array.isArray(languages)||languages.some(x=>typeof x?.tag!=="string"||!x.tag||typeof x.name!=="string")||new Set(languages.map(x=>x.tag)).size!==languages.length)throw Error("Invalid OCR language list");
  knownLanguages=languages;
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
$("ocr-language").addEventListener("change",()=>{if(!busy&&!document.hidden){resetOcr();updateControls();}});
function resetOcr(){ocrToken=null;ocrModel=null;$("ocr-result").value="";list("ocr-errors",[]);}
function renderOcr(){
 if(document.hidden||!ocrModel){$("ocr-result").value="";list("ocr-errors",[]);return;}
 $("ocr-result").value=ocrModel.text;list("ocr-errors",ocrModel.failed.map(f=>f.file+" — "+f.error));
}
function updateOptions(){
 const resize=$("resize-enabled").checked;
 $("width").disabled=$("height").disabled=!resize;
 $("quality").disabled=!["jpg","pdf"].includes($("format").value);
}
$("resize-enabled").addEventListener("change",updateOptions);
$("format").addEventListener("change",updateOptions);
updateOptions();
$("copy-ocr").disabled=true;
function clearOutput(){outputEpoch++;outputModel=null;list("output",[]);$("output-summary").textContent="";$("copy-output-paths").disabled=true;}
function closePreview(){previewEpoch++;$("image-preview").hidden=true;$("image-preview-photo").removeAttribute("src");$("image-preview-info").textContent="";}
$("close-image-preview").addEventListener("click",closePreview);
function resetSelection(){
 closePreview();token=null;hasImages=false;selectionModel=null;viewEpoch++;
 list("files",[]);clearOutput();resetOcr();
}
function applySelection(selection){
 if(typeof selection?.token!=="string"||!selection.token||!Array.isArray(selection.files)||selection.files.length>20||!selection.files.every(f=>typeof f?.path==="string"&&f.path)){resetSelection();throw Error("Invalid image selection");}
 closePreview();token=selection.token;hasImages=selection.files.length>0;selectionModel=selection;viewEpoch++;
 clearOutput();resetOcr();renderSelection();status(selection.files.length+" images selected");
}
function renderSelection(){
 const selection=selectionModel;
 if(document.hidden||!selection){list("files",[]);return;}
 const reviewed=token,epoch=viewEpoch;
 $("files").replaceChildren(...selection.files.map((file,index)=>{
  const li=document.createElement("li"),label=document.createElement("span");
  label.textContent=(index+1)+". "+file.path;li.append(label);
  for(const [operation,title,disabled] of [["up","Up",index===0],["down","Down",index===selection.files.length-1],["remove","Remove",false]]){
   const b=document.createElement("button");b.type="button";b.textContent=title;b.disabled=disabled;
   b.addEventListener("click",()=>run(async()=>{
    if(token!==reviewed||epoch!==viewEpoch)throw Error("Selection changed; reload images");
    try{applySelection(await invoke("edit_image_batch",{expectedToken:reviewed,index,operation}));}
    catch(e){resetSelection();try{await reload();}catch(_){}throw e;}
   }));li.append(b);
  }
  const preview=document.createElement("button");preview.type="button";preview.textContent="Preview";preview.addEventListener("click",()=>run(()=>inspectImage(reviewed,epoch,index)));li.append(preview);return li;
 }));
}
async function inspectImage(reviewed,epoch,index){
 if(reviewed!==token||epoch!==viewEpoch||document.hidden)return;
 closePreview();const request=previewEpoch;
 const current=()=>request===previewEpoch&&reviewed===token&&epoch===viewEpoch&&!document.hidden;
 try{
  const result=await invoke("preview_image_file",{expectedToken:reviewed,index});
  if(!current())return;
  if(!Number.isSafeInteger(result?.width)||result.width<1||!Number.isSafeInteger(result.height)||result.height<1||!Number.isSafeInteger(result.input_bytes)||result.input_bytes<1||typeof result.thumbnail!=="string"||result.thumbnail.length>700000||!/^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(result.thumbnail))throw Error("Invalid image preview");
  $("image-preview-info").textContent=selectionModel.files[index].path+" · "+result.width+" × "+result.height+" · "+sizeLabel(result.input_bytes);
  $("image-preview-photo").src=result.thumbnail;$("image-preview").hidden=false;
 }catch(e){if(current()){closePreview();status(String(e));}}
}
function expected(){if(!hasImages||token===null)throw Error("Choose or reload images first");return token;}
function list(id,values){$(id).replaceChildren(...values.map(v=>{const li=document.createElement("li");li.textContent=v;return li;}));}
async function run(fn,initial=false){if(busy||document.hidden&&!initial)return;busy=true;updateControls();try{await fn();}catch(e){status(String(e));}finally{busy=false;updateControls();}}
function pickedSelection(reply){
 if(reply?.status==="cancelled"){status("Cancelled");return null;}
 if(reply?.status==="rejected"&&typeof reply.message==="string"){status(reply.message);return null;}
 if(reply?.status==="selected"&&reply.selection)return reply.selection;
 throw Error("Invalid image picker response");
}
$("choose").addEventListener("click",()=>run(async()=>{
 let picked;
 try{picked=pickedSelection(await invoke("choose_images"));}
 catch(e){resetSelection();try{await reload();}catch(_){}throw e;}
 if(picked===null)return;applySelection(picked);
}));
$("append-images").addEventListener("click",()=>run(async()=>{
 if(token===null||(selectionModel?.files.length??0)>=20)return;
 const expectedToken=token;let picked;
 try{picked=pickedSelection(await invoke("append_images",{expectedToken}));}
 catch(e){
  // A lost acknowledgement may have changed the native revision. Reload
  // rather than allowing actions on obsolete results.
  resetSelection();try{await reload();}catch(_){}throw e;
 }
 if(picked===null)return;
 if(picked.token===expectedToken){status("No new images added");return;}
 applySelection(picked);
}));
function imageOptions(){
 const resizeEnabled=$("resize-enabled").checked,format=$("format").value;
 if(!["jpg","png","webp","bmp","pdf"].includes(format))throw Error("Choose a supported output format");
 const width=resizeEnabled?Number($("width").value):0,height=resizeEnabled?Number($("height").value):0;
 if(resizeEnabled&&(!Number.isInteger(width)||!Number.isInteger(height)||width<1||height<1||width>16000||height>16000||width*height>40000000))throw Error("Choose whole dimensions from 1–16000 and at most 40 megapixels");
 const quality=["jpg","pdf"].includes(format)?Number($("quality").value):100;
 if(!Number.isInteger(quality)||quality<1||quality>100)throw Error("Choose a whole quality value from 1–100");
 return {format,resizeEnabled,width,height,quality,expectedToken:expected()};
}
function validOutput(out,operation,format,count){
 if(out?.operation_id!==operation||typeof out.cancelled!=="boolean"||typeof out.preserved!=="boolean"||
    !Array.isArray(out.saved)||out.saved.length>20||out.saved.some(p=>typeof p!=="string"||!p)||new Set(out.saved).size!==out.saved.length||
    !Array.isArray(out.failed)||out.failed.length>count||out.failed.some(f=>typeof f?.file!=="string"||typeof f.error!=="string")||
    !Array.isArray(out.sizes)||out.sizes.length!==out.saved.length||out.sizes.some(s=>!Number.isSafeInteger(s?.input_bytes)||s.input_bytes<1||!Number.isSafeInteger(s.output_bytes)||s.output_bytes<1)||
    !(out.token===null||out.token===operation)||out.token!==null&&!out.saved.length||
    !out.cancelled&&out.saved.length&&out.token===null)return false;
 if(out.preserved)return out.cancelled&&!out.saved.length&&!out.failed.length&&out.token===null;
 if(format==="pdf")return out.failed.length===0&&out.saved.length<=1&&(out.cancelled||out.saved.length===1);
 const completed=out.saved.length+out.failed.length;
 return completed<=count&&(out.cancelled||completed===count);
}
$("form").addEventListener("submit",e=>{e.preventDefault();return run(async()=>{
 const options=imageOptions(),previous=outputModel,reviewed=token,count=selectionModel.files.length;
 status("Processing locally…");clearOutput();
 try{
  const out=await job(operationId=>invoke("process_images",{format:options.format,resizeEnabled:options.resizeEnabled,width:options.width,height:options.height,quality:options.quality,expectedToken:options.expectedToken,operationId}));
  if(reviewed!==token||!validOutput(out,reviewed+":"+jobCounter,options.format,count))throw Error("Invalid processing response");
  if(out.preserved&&previous){showOutput(previous);status("Cancelled · previous results retained");return;}
  showOutput(out);status((out.cancelled?"Cancelled · ":"")+out.saved.length+" files saved · "+out.failed.length+" failed");
 }catch(e){
  if(reviewed!==token||!previous)throw e;
  // A transport error may hide a successful replacement. Never restore
  // actionable paths from JS alone: the native committed token must agree.
  let available=false;
  try{if(previous.token&&!document.hidden)available=(await invoke("image_output_available",{expectedToken:previous.token}))===true;}catch(_){}
  if(reviewed!==token)throw e;
  showOutput(available?previous:{...previous,token:null});
  status(String(e)+(available?" · previous results retained":" · previous result paths shown without actions; check the destination"));
 }
});});
function showOutput(out){outputModel=out;renderOutput();}
function sizeLabel(bytes){
 if(bytes<1024)return bytes+" B";
 if(bytes<1048576)return (bytes/1024).toFixed(1)+" KiB";
 return (bytes/1048576).toFixed(1)+" MiB";
}
function outputSizeLabel(size){
 if(!size||!Number.isSafeInteger(size.input_bytes)||size.input_bytes<=0||!Number.isSafeInteger(size.output_bytes)||size.output_bytes<=0)return "";
 const {input_bytes:input,output_bytes:output,width,height}=size;
 const percent=Math.abs(100*(output-input)/input);
 const change=input===output?"same size":percent<0.1?(output<input?"less than 0.1% smaller":"less than 0.1% larger"):percent.toFixed(1)+"% "+(output<input?"smaller":"larger");
 const dimensions=Number.isSafeInteger(width)&&width>0&&Number.isSafeInteger(height)&&height>0?" · "+width+" × "+height:"";
 return sizeLabel(input)+" → "+sizeLabel(output)+" · "+change+dimensions;
}
function renderOutput(){
 const epoch=++outputEpoch,reviewed=token,out=outputModel;
 if(document.hidden||!out){list("output",[]);$("output-summary").textContent="";$("copy-output-paths").disabled=true;return;}
 const outputToken=typeof out.token==="string"&&out.token?out.token:null;
 const rows=out.saved.map((path,index)=>{
  const li=document.createElement("li"),label=document.createElement("span");
  const stats=outputSizeLabel(out.sizes?.[index]);label.textContent=path+(stats?"\n"+stats:"");li.append(label);
  for(const [title,action] of [["Reveal","reveal"],["Copy path","copy_path"],["Open…","open_document"]]){
   const b=document.createElement("button");b.type="button";b.textContent=title;b.disabled=outputToken===null;
   b.addEventListener("click",()=>run(async()=>{
    const current=()=>outputToken!==null&&epoch===outputEpoch&&reviewed===token&&!document.hidden;
    if(!current())return;
    try{
     if(action==="reveal"){await invoke("reveal_output",{expectedToken:outputToken,index});if(current())status("Output revealed in Explorer");}
     else{const result=await invoke("output_file_action",{expectedToken:outputToken,index,action});if(current()){if(typeof result!=="string"||!result)throw Error("Output action outcome unavailable");status(result);}}
    }catch(e){if(current()){if(String(e).includes("Output changed")){outputModel={...out,token:null};renderOutput();}status(String(e));}}
   }));li.append(b);
  }return li;
 });
 for(const failure of out.failed){const li=document.createElement("li");li.textContent="Failed: "+failure.file+" — "+failure.error;rows.push(li);}
 $("output").replaceChildren(...rows);
 const sizes=out.sizes,complete=Array.isArray(sizes)&&sizes.length===out.saved.length&&sizes.every(s=>Number.isSafeInteger(s?.input_bytes)&&s.input_bytes>0&&Number.isSafeInteger(s.output_bytes)&&s.output_bytes>0);
 const total=complete&&out.saved.length?sizes.reduce((a,s)=>({input_bytes:a.input_bytes+s.input_bytes,output_bytes:a.output_bytes+s.output_bytes}),{input_bytes:0,output_bytes:0}):null;
 $("output-summary").textContent=out.saved.length+" saved · "+out.failed.length+" failed"+(total?" · Total: "+outputSizeLabel(total):"");
 updateControls();
}
$("copy-output-paths").addEventListener("click",()=>run(async()=>{
 const reviewed=outputModel?.token,epoch=outputEpoch;
 if(!reviewed||!outputModel.saved.length)return;
 const current=()=>epoch===outputEpoch&&!document.hidden&&outputModel?.token===reviewed;
 try{
  const result=await invoke("copy_output_paths",{expectedToken:reviewed});
  if(current()){if(typeof result!=="string"||!result)throw Error("Copy result unavailable");status(result);}
 }catch(e){if(current()){if(String(e).includes("Output changed")){outputModel={...outputModel,token:null};renderOutput();}status(String(e));}}
}));
async function reload(){resetSelection();applySelection(await invoke("image_files"));}
$("reload-images").addEventListener("click",()=>run(reload));
run(async()=>{try{await reload();}finally{await loadLanguages();}},true);

$("ocr").addEventListener("click",()=>run(async()=>{const language=$("ocr-language").value||null;if(language!==null&&!knownLanguages.some(x=>x.tag===language))throw Error("Choose an installed OCR language");expected();status("Recognizing…");resetOcr();
 const reviewed=token,count=selectionModel.files.length;
 const result=await job(operationId=>invoke("recognize_images",{expectedToken:reviewed,language,operationId}));
 const completed=result?.recognized+result?.empty+(result?.failed?.length??0);
 if(reviewed!==token||result?.operation_id!==reviewed+":"+jobCounter||typeof result.token!=="string"||!result.token||typeof result.text!=="string"||result.text.includes("\0")||result.text.length>256*1024||typeof result.cancelled!=="boolean"||!Array.isArray(result.failed)||result.failed.some(f=>typeof f?.file!=="string"||typeof f.error!=="string")||!Number.isInteger(result.recognized)||!Number.isInteger(result.empty)||result.recognized<0||result.empty<0||completed>count||!result.cancelled&&completed!==count||Boolean(result.recognized)!==Boolean(result.text.trim()))throw Error("Invalid OCR result");
 ocrToken=result.text.trim()?result.token:null;ocrModel=result;renderOcr();status((result.cancelled?"Cancelled · ":"")+result.recognized+" recognized · "+result.empty+" no text · "+result.failed.length+" failed");}));
$("copy-ocr").addEventListener("click",()=>run(async()=>{
 if(ocrToken===null||!$("ocr-result").value.trim())throw Error("No recognized text to copy");
 const copied=await invoke("copy_ocr_text",{expectedToken:ocrToken});if(typeof copied!=="boolean"){resetOcr();throw Error("OCR copy outcome unavailable; recognize again");}if(copied){status("Copied");return;}
 resetOcr();status("OCR result changed; recognize the images again");
}));
$("save-ocr").addEventListener("click",()=>run(async()=>{
 if(ocrToken===null||!ocrModel?.text.trim())return;
 const reviewed=ocrToken;
 try{
  const path=await invoke("save_ocr_text",{expectedToken:reviewed});
  if(reviewed!==ocrToken)return;
  if(path!==null&&(typeof path!=="string"||!path))throw Error("OCR save outcome unavailable; check the destination");
  status(path===null?"Cancelled":"OCR saved: "+path);
 }catch(e){if(reviewed===ocrToken&&String(e).includes("OCR result changed"))resetOcr();throw e;}
}));

// A minimized job may finish normally; keep its exact native result token
// and completed results in the live editor model, not in hidden DOM nodes.
// Recreating the DOM revokes detached controls without restarting a job or
// rotating the native batch revision (which would discard completed output).
document.addEventListener("visibilitychange",()=>{
 viewEpoch++;closePreview();clearProgress();
 renderSelection();renderOutput();renderOcr();
 $("status").textContent=document.hidden?"Image tools hidden":statusMessage;
 updateControls();
});
