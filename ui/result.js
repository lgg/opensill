"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let loaded=false,busy=false;
$("copy").disabled=true;
async function load(){
 try{
  const result=await invoke("action_result");
  if(typeof result!=="string")throw Error("Invalid action result");
  $("result").value=result;loaded=true;
  $("copy").disabled=result.length===0;
  $("status").textContent=result.length?"Result received":"Empty result";
 }catch(e){$("result").value="";$("status").textContent=String(e);}
}
$("copy").addEventListener("click",async()=>{
 if(!loaded||busy||!$("result").value.length)return;
 busy=true;$("copy").disabled=true;
 try{await invoke("copy_text",{text:$("result").value});$("status").textContent="Copied";}
 catch(e){$("status").textContent=String(e);}
 finally{busy=false;$("copy").disabled=!$("result").value.length;}
});
load();
