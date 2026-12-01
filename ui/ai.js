"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
const providers=["ollama","llama_cpp","lm_studio","local_ai","open_ai","gemini","anthropic","open_router","deep_seek","groq","mistral","compatible"];
for(const p of providers){const o=document.createElement("option");o.value=p;o.textContent=p.replaceAll("_"," ");$("provider").append(o);}
function config(){if(loadedProvider!==$("provider").value)throw Error("Load provider settings first");return {provider:$("provider").value,endpoint:$("endpoint").value,model:$("model").value};}
let busy=false,loadedProvider=null,loadedConfig=null,resultText="",resultEpoch=0;
function dirtyConfig(){return loadedConfig!==null&&($("endpoint").value!==loadedConfig.endpoint||$("model").value!==loadedConfig.model);}
function invalidateResult(){resultEpoch++;resultText="";$("result").value="";$("copy").disabled=true;}
const controls=["provider","endpoint","model","key","preset","instruction","text","store","delete","run","copy","save","reload-provider"];
async function run(work){
 if(busy)return;busy=true;for(const id of controls)$(id).disabled=true;
 try{await work();}catch(e){$("status").textContent=String(e);}
 finally{busy=false;for(const id of controls)$(id).disabled=false;for(const id of ["store","delete","run","save"])$(id).disabled=loadedProvider!==$("provider").value;$("copy").disabled=!resultText.trim();}
}
async function loadProvider(selected,invalidateOnError=false){
 $("key").value="";
 try{
  const saved=await invoke("get_ai_config",selected?{provider:selected}:undefined);
  if(!providers.includes(saved.provider)||(selected&&saved.provider!==selected))throw Error("Provider settings do not match selection");
  $("provider").value=saved.provider;$("endpoint").value=saved.endpoint;$("model").value=saved.model;loadedProvider=saved.provider;loadedConfig={endpoint:saved.endpoint,model:saved.model};
  invalidateResult();$("status").textContent="Loaded provider settings";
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
$("endpoint").addEventListener("input",()=>{$("key").value="";invalidateResult();});
$("reload-provider").addEventListener("click",()=>run(async()=>{
 if(loadedProvider!==null&&!window.confirm("Reload provider settings and discard unsaved endpoint/model changes and typed key?"))return;
 await loadProvider(loadedProvider===null?null:$("provider").value,true);
}));
$("preset").addEventListener("change",()=>{$("instruction").value=$("preset").value;invalidateResult();});
$("store").addEventListener("click",()=>run(async()=>{
 const key=$("key").value;
 // Keep the password field available for retry on a failed credential
 // write. Clear it only after the native store acknowledges success.
 await invoke("ai_store_key",{config:config(),key});$("key").value="";
 $("status").textContent="Key stored";
}));
$("delete").addEventListener("click",()=>run(async()=>{if(!window.confirm("Delete key for this endpoint?"))return;await invoke("ai_delete_key",{config:config()});$("status").textContent="Key deleted";}));
$("run").addEventListener("click",()=>run(async()=>{
 $("status").textContent="Waiting for confirmation / response…";invalidateResult();const epoch=resultEpoch;
 const result=await invoke("ai_run",{config:config(),instruction:$("instruction").value,text:$("text").value});
 if(epoch!==resultEpoch){$("status").textContent="Input changed; previous response discarded";return;}
 if(typeof result!=="string"||!result.trim())throw Error("No usable response");
 resultText=result;$("result").value=resultText;$("status").textContent="Response received";
}));
$("copy").addEventListener("click",()=>run(async()=>{const text=resultText;if(!text.trim())throw Error("No response to copy");await invoke("copy_text",{text});$("status").textContent="Copied";}));
$("save").addEventListener("click",()=>run(async()=>{const saved=config();await invoke("save_ai_config",{config:saved});loadedConfig={endpoint:saved.endpoint,model:saved.model};$("status").textContent="Provider settings saved";}));
run(async()=>{
 let seedError=null;
 try{
  const seed=await invoke("ai_seed");$("text").value=seed.text;$("instruction").value=seed.instruction||$("preset").value;
  if(seed.instruction){$("preset").value=Array.from($("preset").options).some(o=>o.value===seed.instruction)?seed.instruction:"";}
 }catch(e){seedError=e;$("instruction").value=$("preset").value;}
 await loadProvider(null);
 if(seedError)throw Error("Could not load initial selection; enter text manually. "+seedError);
});
