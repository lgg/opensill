"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let token=null,busy=false,epoch=0,resumePending=false,visibilityEpoch=0;
$("copy").disabled=true;
function reset(){epoch++;token=null;$("result").value="";$("copy").disabled=true;}
async function load(){
 reset();const requested=epoch;$("status").textContent="Loading result…";
 const result=await invoke("action_result");
 if(requested!==epoch||document.hidden)return;
 if(result===null){$("status").textContent="Result no longer available";return;}
 if(typeof result?.text!=="string"||result.text.includes("\0")||result.text.length>512*1024||typeof result.token!=="string"||!result.token)throw Error("Invalid action result");
 let bytes=0;for(const char of result.text){const code=char.codePointAt(0);bytes+=code<=0x7f?1:code<=0x7ff?2:code<=0xffff?3:4;}
 if(bytes>512*1024)throw Error("Invalid action result: text exceeds byte limit");
 $("result").value=result.text;token=result.token;
 $("status").textContent=result.text.length?"Result received":"Empty result";
}
async function run(fn){
 if(busy||document.hidden)return;busy=true;const visibility=visibilityEpoch;$("copy").disabled=$("reload-result").disabled=true;
 try{await fn();}catch(e){if(visibility===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{busy=false;$("reload-result").disabled=document.hidden;$("copy").disabled=document.hidden||token===null||!$("result").value.length;if(resumePending&&!document.hidden){resumePending=false;void run(load);}}
}
$("copy").addEventListener("click",()=>run(async()=>{
 if(token===null||!$("result").value.length)return;
 const reviewed=epoch;
 const copied=await invoke("copy_action_result",{expectedToken:token});
 if(reviewed!==epoch||document.hidden)return;
 if(typeof copied!=="boolean"){reset();throw Error("Copy outcome unavailable; reload result before retrying");}
 if(copied){$("status").textContent="Copied";return;}
 // Do not copy a replacement result without the user reviewing it.
 const visibility=visibilityEpoch;await load();
 if(visibility===visibilityEpoch&&!document.hidden)$("status").textContent="Result changed or closed. Review the current result before copying.";
}));
$("reload-result").addEventListener("click",()=>run(load));
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){visibilityEpoch++;reset();$("reload-result").disabled=true;resumePending=false;$("status").textContent="Result hidden";return;}
 if(busy){resumePending=true;return;}void run(load);
});
if(document.hidden)reset();else run(load);
