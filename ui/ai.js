"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
const providers=["ollama","llama_cpp","lm_studio","local_ai","open_ai","gemini","anthropic","open_router","deep_seek","groq","mistral","compatible"];
for(const p of providers){const o=document.createElement("option");o.value=p;o.textContent=p.replaceAll("_"," ");$("provider").append(o);}
function config(){if(loadedProvider!==$("provider").value)throw Error("Load provider settings first");return {provider:$("provider").value,endpoint:$("endpoint").value,model:$("model").value};}
let busy=false,loadedProvider=null,loadedConfig=null,resultToken=null,resultEpoch=0,editorToken=null,requestCounter=0,activeRequest=null,keyEpoch=0;
function editorIdentity(){if(editorToken===null)throw Error("AI editor identity unavailable; reopen AI tools");return editorToken;}
function credentialUnknown(){
 keyEpoch++;$("key-status").textContent="Credential status unknown for this endpoint";
}
function credentialScope(){return JSON.stringify([$("provider").value,$("endpoint").value]);}
async function checkKey(){
 if(editorToken===null){credentialUnknown();return;}
 const configAtRequest=config(),scope=credentialScope(),epoch=++keyEpoch;
 $("key-status").textContent="Checking local credential storage…";
 try{
  const stored=await invoke("ai_key_status",{config:configAtRequest,editorToken:editorIdentity()});
  if(epoch!==keyEpoch||credentialScope()!==scope)return;
  if(typeof stored!=="boolean")throw Error("Unknown credential status");
  $("key-status").textContent=stored?"Stored key available for this endpoint":"No stored key for this endpoint";
 }catch(_){if(epoch===keyEpoch&&credentialScope()===scope)$("key-status").textContent="Credential status unavailable";}
}
$("check-key").addEventListener("click",()=>run(checkKey));
$("cancel-ai").addEventListener("click",async()=>{
 const id=activeRequest;if(id===null||$("cancel-ai").disabled)return;
 $("cancel-ai").disabled=true;
 try{
  const accepted=await invoke("ai_cancel",{requestId:id});
  if(activeRequest!==id)return;
  if(accepted){invalidateResult();$("status").textContent="Cancellation requested. A request already sent may still be processed by the provider.";}
  else{$("cancel-ai").disabled=false;$("status").textContent="Request not active or already complete";}
 }catch(e){if(activeRequest===id){$("cancel-ai").disabled=false;$("status").textContent=String(e);}}
});
function dirtyConfig(){return loadedConfig!==null&&($("endpoint").value!==loadedConfig.endpoint||$("model").value!==loadedConfig.model);}
function invalidateResult(){resultEpoch++;resultToken=null;$("result").value="";$("copy").disabled=true;}
const controls=["provider","endpoint","model","key","preset","instruction","text","store","delete","check-key","run","copy","save","reload-provider"];
async function run(work){
 if(busy)return;busy=true;for(const id of controls)$(id).disabled=true;
 try{await work();}catch(e){$("status").textContent=String(e);}
 finally{busy=false;for(const id of controls)$(id).disabled=false;for(const id of ["store","delete","check-key","run","save"])$(id).disabled=loadedProvider!==$("provider").value||editorToken===null;$("copy").disabled=resultToken===null;}
}
async function loadProvider(selected,invalidateOnError=false){
 $("key").value="";credentialUnknown();
 try{
  const saved=await invoke("get_ai_config",selected?{provider:selected}:undefined);
  if(!providers.includes(saved.provider)||(selected&&saved.provider!==selected))throw Error("Provider settings do not match selection");
  $("provider").value=saved.provider;$("endpoint").value=saved.endpoint;$("model").value=saved.model;loadedProvider=saved.provider;loadedConfig={endpoint:saved.endpoint,model:saved.model};
  invalidateResult();$("status").textContent="Loaded provider settings";await checkKey();
 }catch(e){
  if(invalidateOnError){loadedProvider=null;loadedConfig=null;$("endpoint").value="";$("model").value="";invalidateResult();}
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
for(const id of ["model","instruction","text"])$(id).addEventListener("input",invalidateResult);
$("endpoint").addEventListener("input",()=>{$("key").value="";credentialUnknown();invalidateResult();});
$("reload-provider").addEventListener("click",()=>run(async()=>{
 if(loadedProvider!==null&&!window.confirm("Reload provider settings and discard unsaved endpoint/model changes and typed key?"))return;
 await loadProvider(loadedProvider===null?null:$("provider").value,true);
}));
$("preset").addEventListener("change",()=>{$("instruction").value=$("preset").value;invalidateResult();});
$("store").addEventListener("click",()=>run(async()=>{
 const key=$("key").value;
 // Keep the password field available for retry on a failed credential
 // write. Clear it only after the native store acknowledges success.
 const reviewed=config(),scope=credentialScope();credentialUnknown();
 await invoke("ai_store_key",{config:reviewed,key,editorToken:editorIdentity()});$("key").value="";
 if(credentialScope()===scope)$("key-status").textContent="Stored key available for this endpoint";
 $("status").textContent="Key stored";
}));
$("delete").addEventListener("click",()=>run(async()=>{if(!window.confirm("Delete key for this endpoint?"))return;const reviewed=config(),scope=credentialScope();credentialUnknown();await invoke("ai_delete_key",{config:reviewed,editorToken:editorIdentity()});
 if(credentialScope()===scope)$("key-status").textContent="No stored key for this endpoint";
 $("status").textContent="Key deleted";}));
$("run").addEventListener("click",()=>run(async()=>{
 $("status").textContent="Waiting for confirmation / response…";invalidateResult();const epoch=resultEpoch;
 if(editorToken===null)throw Error("AI editor identity unavailable; reopen AI tools");
 const requestId=editorToken+":"+(++requestCounter);activeRequest=requestId;$("cancel-ai").disabled=false;
 try{
  const result=await invoke("ai_run",{config:config(),instruction:$("instruction").value,text:$("text").value,editorToken,requestId});
  if(epoch!==resultEpoch){$("status").textContent="Input changed or cancelled; previous response discarded";return;}
  if(result?.token!==requestId||typeof result.text!=="string"||!result.text.trim())throw Error("No usable response");
  resultToken=result.token;$("result").value=result.text;$("status").textContent="Response received";
 }finally{activeRequest=null;$("cancel-ai").disabled=true;}
}));
$("copy").addEventListener("click",()=>run(async()=>{
 if(resultToken===null)throw Error("No response to copy");
 if(await invoke("ai_copy_result",{expectedToken:resultToken})){$("status").textContent="Copied";return;}
 invalidateResult();$("status").textContent="Result no longer available; submit again";
}));
$("save").addEventListener("click",()=>run(async()=>{const saved=config();await invoke("save_ai_config",{config:saved,editorToken:editorIdentity()});loadedConfig={endpoint:saved.endpoint,model:saved.model};$("status").textContent="Provider settings saved";}));
run(async()=>{
 let seedError=null;
 try{
  const seed=await invoke("ai_seed");if(typeof seed.editor_token!=="string")throw Error("AI editor identity unavailable");editorToken=seed.editor_token;$("text").value=seed.text;$("instruction").value=seed.instruction||$("preset").value;
  if(seed.instruction){$("preset").value=Array.from($("preset").options).some(o=>o.value===seed.instruction)?seed.instruction:"";}
 }catch(e){seedError=e;$("instruction").value=$("preset").value;}
 await loadProvider(null);
 if(seedError)throw Error("Could not load AI editor; reopen AI tools. "+seedError);
});
