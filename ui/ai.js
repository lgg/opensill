"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
const providers=["ollama","llama_cpp","lm_studio","local_ai","open_ai","gemini","anthropic","open_router","deep_seek","groq","mistral","compatible"];
for(const p of providers){const o=document.createElement("option");o.value=p;o.textContent=p.replaceAll("_"," ");$("provider").append(o);}
function config(){return {provider:$("provider").value,endpoint:$("endpoint").value,model:$("model").value};}
let busy=false;
const controls=["provider","endpoint","model","key","preset","instruction","text","store","delete","run","copy","save"];
async function run(work){
 if(busy)return;busy=true;for(const id of controls)$(id).disabled=true;
 try{await work();}catch(e){$("status").textContent=String(e);}
 finally{busy=false;for(const id of controls)$(id).disabled=false;}
}
$("provider").addEventListener("change",()=>run(async()=>{const selected=$("provider").value;const saved=await invoke("get_ai_config",{provider:selected});$("endpoint").value=saved.endpoint;$("model").value=saved.model;$("key").value="";$("status").textContent="Loaded provider settings";}));
$("preset").addEventListener("change",()=>$("instruction").value=$("preset").value);
$("store").addEventListener("click",()=>run(async()=>{const key=$("key").value;$("key").value="";await invoke("ai_store_key",{config:config(),key});$("status").textContent="Key stored";}));
$("delete").addEventListener("click",()=>run(async()=>{if(!window.confirm("Delete key for this endpoint?"))return;await invoke("ai_delete_key",{config:config()});$("status").textContent="Key deleted";}));
$("run").addEventListener("click",()=>run(async()=>{$("status").textContent="Waiting for confirmation / response…";$("result").value="";$("result").value=await invoke("ai_run",{config:config(),instruction:$("instruction").value,text:$("text").value});$("status").textContent="Response received";}));
$("copy").addEventListener("click",()=>run(async()=>{await invoke("copy_text",{text:$("result").value});$("status").textContent="Copied";}));
$("save").addEventListener("click",()=>run(async()=>{await invoke("save_ai_config",{config:config()});$("status").textContent="Provider settings saved";}));
run(async()=>{const saved=await invoke("get_ai_config");$("provider").value=saved.provider;$("model").value=saved.model;const seed=await invoke("ai_seed");$("text").value=seed.text;$("endpoint").value=saved.endpoint;$("instruction").value=seed.instruction||$("preset").value;if(seed.instruction){$("preset").value=Array.from($("preset").options).some(o=>o.value===seed.instruction)?seed.instruction:"";}});
