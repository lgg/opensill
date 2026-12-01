"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
const providers=["ollama","llama_cpp","lm_studio","local_ai","open_ai","gemini","anthropic","open_router","deep_seek","groq","mistral","compatible"];
for(const p of providers){const o=document.createElement("option");o.value=p;o.textContent=p.replaceAll("_"," ");$("provider").append(o);}
function config(){if(loadedProvider!==$("provider").value)throw Error("Load provider settings first");return {provider:$("provider").value,endpoint:$("endpoint").value,model:$("model").value};}
let busy=false,loadedProvider=null,loadedConfig=null,resultToken=null,resultEpoch=0,editorToken=null,requestCounter=0,activeRequest=null,keyEpoch=0,cancelPending=false;
const privateFields=["instruction","text","result"];
const privateDraft=Object.fromEntries(privateFields.map(id=>[id,""]));
let concealed=!!document.hidden,statusMessage="",keyMessage=$("key-status").textContent,seedDraftEdited=false;
function field(id){return concealed?privateDraft[id]:$(id).value;}
function setField(id,value){privateDraft[id]=value;if(!concealed)$(id).value=value;}
function utf8Size(value){let bytes=0;for(const char of value){const code=char.codePointAt(0);bytes+=code<=0x7f?1:code<=0x7ff?2:code<=0xffff?3:4;}return bytes;}
function inputBudget(){
 const instruction=utf8Size(field("instruction")),text=utf8Size(field("text"));
 $("input-budget").textContent=concealed?"":instruction+" / 4096 instruction bytes · "+text+" / 65536 text bytes";
 return instruction<=4096&&text<=65536;
}
function status(message){statusMessage=message;if(!concealed)$("status").textContent=message;}
function keyStatus(message){keyMessage=message;if(!concealed)$("key-status").textContent=message;}
function editorIdentity(){if(editorToken===null)throw Error("AI editor identity unavailable; reopen AI tools");return editorToken;}
function credentialUnknown(){
 keyEpoch++;keyStatus("Credential status unknown for this endpoint");
}
function credentialScope(){return JSON.stringify([$("provider").value,$("endpoint").value]);}
async function checkKey(){
 if(editorToken===null){credentialUnknown();return;}
 const configAtRequest=config(),scope=credentialScope(),epoch=++keyEpoch;
 keyStatus("Checking local credential storage…");
 try{
  const stored=await invoke("ai_key_status",{config:configAtRequest,editorToken:editorIdentity()});
  if(epoch!==keyEpoch||credentialScope()!==scope)return;
  if(typeof stored!=="boolean")throw Error("Unknown credential status");
  keyStatus(stored?"Stored key available for this endpoint":"No stored key for this endpoint");
 }catch(_){if(epoch===keyEpoch&&credentialScope()===scope)keyStatus("Credential status unavailable");}
}
$("check-key").addEventListener("click",()=>run(checkKey));
$("cancel-ai").addEventListener("click",async()=>{
 const id=activeRequest;if(concealed||id===null||cancelPending||$("cancel-ai").disabled)return;
 cancelPending=true;updateControls();
 try{
  const accepted=await invoke("ai_cancel",{requestId:id});
  if(activeRequest!==id)return;
  if(typeof accepted!=="boolean")throw Error("Cancellation outcome unavailable; request may still be active");
  if(accepted){invalidateResult();status("Cancellation requested. A request already sent may still be processed by the provider.");}
  else{cancelPending=false;updateControls();status("Request not active or already complete");}
 }catch(e){if(activeRequest===id){cancelPending=false;updateControls();status(String(e));}}
});
function dirtyConfig(){return loadedConfig!==null&&($("endpoint").value!==loadedConfig.endpoint||$("model").value!==loadedConfig.model);}
function invalidateResult(){resultEpoch++;resultToken=null;setField("result","");$("copy").disabled=true;}
const controls=["provider","endpoint","model","key","preset","instruction","text","store","delete","check-key","run","copy","save","reload-provider"];
function updateControls(){
 for(const id of controls)$(id).disabled=busy||concealed;
 for(const id of ["store","delete","check-key","run","save"])$(id).disabled=busy||concealed||loadedProvider!==$("provider").value||editorToken===null;
 $("copy").disabled=busy||concealed||resultToken===null;
 $("clear-key").disabled=busy||concealed||!$("key").value;
 inputBudget();
 $("cancel-ai").disabled=concealed||activeRequest===null||cancelPending;
 $("retry-editor").hidden=editorToken!==null;
 $("retry-editor").disabled=busy||concealed||editorToken!==null;
}
async function run(work,initial=false){
 if(busy||concealed&&!initial)return;busy=true;updateControls();
 try{await work();}catch(e){status(String(e));}
 finally{busy=false;updateControls();}
}
async function loadProvider(selected,invalidateOnError=false){
 $("key").value="";credentialUnknown();
 try{
  const saved=selected?await invoke("get_ai_config",{provider:selected}):await invoke("get_ai_config");
  if(!providers.includes(saved?.provider)||(selected&&saved.provider!==selected)||typeof saved.endpoint!=="string"||typeof saved.model!=="string")throw Error("Provider settings do not match selection");
  $("provider").value=saved.provider;$("endpoint").value=saved.endpoint;$("model").value=saved.model;loadedProvider=saved.provider;loadedConfig={endpoint:saved.endpoint,model:saved.model};
  invalidateResult();status("Loaded provider settings");await checkKey();
 }catch(e){
  if(invalidateOnError||loadedProvider===null){loadedProvider=null;loadedConfig=null;$("endpoint").value="";$("model").value="";invalidateResult();}
  else if(loadedProvider!==null)$("provider").value=loadedProvider;
  else{$("endpoint").value="";$("model").value="";}
  throw e;
 }
}
$("provider").addEventListener("change",()=>run(async()=>{
 const next=$("provider").value;
 if((dirtyConfig()||$("key").value)&&!window.confirm("Switch provider and discard unsaved endpoint/model changes and typed key?")){$("provider").value=loadedProvider;return;}
 await loadProvider(next);
}));
for(const id of ["model","instruction","text"])$(id).addEventListener("input",()=>{if(!concealed){if(editorToken===null&&id!=="model")seedDraftEdited=true;invalidateResult();inputBudget();}});
$("key").addEventListener("input",updateControls);
$("clear-key").addEventListener("click",()=>{if(busy||concealed)return;$("key").value="";updateControls();status("Typed key cleared; stored credentials unchanged");});
$("endpoint").addEventListener("input",()=>{if(!concealed){$("key").value="";credentialUnknown();invalidateResult();updateControls();}});
$("reload-provider").addEventListener("click",()=>run(async()=>{
 if(loadedProvider!==null&&!window.confirm("Reload provider settings and discard unsaved endpoint/model changes and typed key?"))return;
 await loadProvider(loadedProvider===null?null:$("provider").value,true);
}));
$("preset").addEventListener("change",()=>{if(!concealed){if(editorToken===null)seedDraftEdited=true;setField("instruction",$("preset").value);invalidateResult();inputBudget();}});
$("store").addEventListener("click",()=>run(async()=>{
 const key=$("key").value;
 // Keep the password field available for retry on a failed credential
 // write. Clear it only after the native store acknowledges success.
 const reviewed=config(),scope=credentialScope();credentialUnknown();
 await invoke("ai_store_key",{config:reviewed,key,editorToken:editorIdentity()});$("key").value="";
 if(credentialScope()===scope)keyStatus("Stored key available for this endpoint");
 status("Key stored");
}));
$("delete").addEventListener("click",()=>run(async()=>{if(!window.confirm("Delete key for this endpoint?"))return;const reviewed=config(),scope=credentialScope();credentialUnknown();await invoke("ai_delete_key",{config:reviewed,editorToken:editorIdentity()});
 if(credentialScope()===scope)keyStatus("No stored key for this endpoint");
 status("Key deleted");}));
$("run").addEventListener("click",()=>run(async()=>{
 if(editorToken===null)throw Error("AI editor identity unavailable; reopen AI tools");
 const reviewed=config(),instruction=field("instruction"),text=field("text");
 if($("key").value)throw Error("Store or clear the typed API key before sending; requests use only stored credentials");
 if(!reviewed.model.trim())throw Error("Configure a model first");
 if(!inputBudget())throw Error("Instruction or text exceeds the UTF-8 byte limit");
 if(!instruction.trim()||!text.trim()||instruction.includes("\0")||text.includes("\0"))throw Error("Enter nonblank instruction and text without NUL");
 status("Waiting for confirmation / response…");invalidateResult();const epoch=resultEpoch;
 const requestId=editorToken+":"+(++requestCounter);activeRequest=requestId;cancelPending=false;updateControls();
 try{
  const result=await invoke("ai_run",{config:reviewed,instruction,text,editorToken,requestId});
  if(epoch!==resultEpoch){status("Input changed or cancelled; previous response discarded");return;}
  if(result?.token!==requestId||typeof result.text!=="string"||!result.text.trim()||result.text.includes("\0")||utf8Size(result.text)>256*1024)throw Error("No usable response");
  resultToken=result.token;setField("result",result.text);status("Response received");
 }finally{activeRequest=null;cancelPending=false;updateControls();}
}));
$("copy").addEventListener("click",()=>run(async()=>{
 if(resultToken===null)throw Error("No response to copy");
 const copied=await invoke("ai_copy_result",{expectedToken:resultToken});
 if(typeof copied!=="boolean"){invalidateResult();throw Error("Copy outcome unavailable; submit again");}
 if(copied){status("Copied");return;}
 invalidateResult();status("Result no longer available; submit again");
}));
$("save").addEventListener("click",()=>run(async()=>{const saved=config();await invoke("save_ai_config",{config:saved,editorToken:editorIdentity()});loadedConfig={endpoint:saved.endpoint,model:saved.model};status("Provider settings saved");}));
async function initializeEditor(){
 const seed=await invoke("ai_seed");
 if(typeof seed?.editor_token!=="string"||!seed.editor_token||typeof seed.text!=="string"||typeof seed.instruction!=="string")throw Error("AI editor identity unavailable");
 editorToken=seed.editor_token;requestCounter=0;invalidateResult();
 if(!seedDraftEdited){
  setField("text",seed.text);setField("instruction",seed.instruction||$("preset").value);
  if(seed.instruction)$("preset").value=Array.from($("preset").options||[]).some(o=>o.value===seed.instruction)?seed.instruction:"";
 }
}
$("retry-editor").addEventListener("click",()=>run(async()=>{
 if(editorToken!==null)return;
 await initializeEditor();
 if(loadedProvider===null)await loadProvider(null);else await checkKey();
 status("AI editor recovered; review the draft before sending");
}));
run(async()=>{
 let seedError=null;
 try{await initializeEditor();}
 catch(e){seedError=e;setField("instruction",$("preset").value);}
 await loadProvider(null);
 if(seedError)throw Error("Could not load AI editor; retry initialization. "+seedError);
},true);
document.addEventListener("visibilitychange",()=>{
 const hidden=!!document.hidden;
 if(hidden===concealed)return;
 if(hidden){
  for(const id of privateFields){privateDraft[id]=$(id).value;$(id).value="";}
  // A typed, unsaved key is not part of the retained draft.
  if($("key").value){$("key").value="";statusMessage="Unsaved API key cleared when editor was hidden";}
  concealed=true;$("status").textContent="AI editor hidden";$("key-status").textContent="Credential status hidden";
 }else{
  concealed=false;for(const id of privateFields)$(id).value=privateDraft[id];
  $("status").textContent=statusMessage;$("key-status").textContent=keyMessage;
 }
 updateControls();
});
