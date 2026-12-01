"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let token=null,busy=false;
$("copy").disabled=true;
function reset(){token=null;$("result").value="";$("copy").disabled=true;}
async function load(){
 reset();$("status").textContent="Loading result…";
 const result=await invoke("action_result");
 if(result===null){$("status").textContent="Result no longer available";return;}
 if(typeof result?.text!=="string"||typeof result.token!=="string"||!result.token)throw Error("Invalid action result");
 $("result").value=result.text;token=result.token;
 $("status").textContent=result.text.length?"Result received":"Empty result";
}
async function run(fn){
 if(busy)return;busy=true;$("copy").disabled=$("reload-result").disabled=true;
 try{await fn();}catch(e){$("status").textContent=String(e);}
 finally{busy=false;$("reload-result").disabled=false;$("copy").disabled=token===null||!$("result").value.length;}
}
$("copy").addEventListener("click",()=>run(async()=>{
 if(token===null||!$("result").value.length)return;
 if(await invoke("copy_action_result",{expectedToken:token})){$("status").textContent="Copied";return;}
 // Do not copy a replacement result without the user reviewing it.
 await load();
 $("status").textContent="Result changed or closed. Review the current result before copying.";
}));
$("reload-result").addEventListener("click",()=>run(load));
run(load);
