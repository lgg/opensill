"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let token=null,busy=false,epoch=0,resumePending=false;
$("copy").disabled=true;
function reset(){epoch++;token=null;$("result").value="";$("copy").disabled=true;}
async function load(){
 reset();const requested=epoch;$("status").textContent="Loading result…";
 const result=await invoke("action_result");
 if(requested!==epoch||document.hidden)return;
 if(result===null){$("status").textContent="Result no longer available";return;}
 if(typeof result?.text!=="string"||typeof result.token!=="string"||!result.token)throw Error("Invalid action result");
 $("result").value=result.text;token=result.token;
 $("status").textContent=result.text.length?"Result received":"Empty result";
}
async function run(fn){
 if(busy||document.hidden)return;busy=true;$("copy").disabled=$("reload-result").disabled=true;
 try{await fn();}catch(e){if(!document.hidden)$("status").textContent=String(e);}
 finally{busy=false;$("reload-result").disabled=false;$("copy").disabled=document.hidden||token===null||!$("result").value.length;if(resumePending&&!document.hidden){resumePending=false;void run(load);}}
}
$("copy").addEventListener("click",()=>run(async()=>{
 if(token===null||!$("result").value.length)return;
 const reviewed=epoch;
 const copied=await invoke("copy_action_result",{expectedToken:token});
 if(reviewed!==epoch||document.hidden)return;
 if(copied){$("status").textContent="Copied";return;}
 // Do not copy a replacement result without the user reviewing it.
 await load();
 if(!document.hidden)$("status").textContent="Result changed or closed. Review the current result before copying.";
}));
$("reload-result").addEventListener("click",()=>run(load));
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){reset();resumePending=false;$("status").textContent="Result hidden";return;}
 if(busy){resumePending=true;return;}void run(load);
});
if(document.hidden)reset();else run(load);
