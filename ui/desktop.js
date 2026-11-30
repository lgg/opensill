"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let deadline=0;
const now=new Date();$("calendar").value=[now.getFullYear(),String(now.getMonth()+1).padStart(2,"0"),String(now.getDate()).padStart(2,"0")].join("-");
for(const [id,name] of [["explorer","Explorer"],["notepad","Notepad"],["calculator","Calculator"],["terminal","PowerShell"],["task_manager","Task Manager"]]){
 const b=document.createElement("button");b.textContent=name;b.addEventListener("click",async()=>{try{await invoke("quick_launch",{id});}catch(e){$("status").textContent=String(e);}});$("launch").append(b);
}
function tick(){ $("date").textContent=new Date().toLocaleString();if(deadline){const left=Math.max(0,Math.ceil((deadline-Date.now())/1000));$("timer").textContent=Math.floor(left/60)+":"+String(left%60).padStart(2,"0");if(left===0){deadline=0;$("status").textContent="Time is up!";document.title="Time is up — OpenSill";}}}
$("start").addEventListener("click",()=>{const n=Number($("minutes").value);if(!Number.isInteger(n)||n<1||n>1440)return;deadline=Date.now()+n*60000;$("status").textContent="Countdown running while this window stays open";tick();});
$("stop").addEventListener("click",()=>{deadline=0;$("timer").textContent="Stopped";});
let polling=false;async function metrics(){if(polling)return;polling=true;try{const m=await invoke("system_metrics");$("metrics").textContent="CPU "+m.cpu.toFixed(0)+"% · RAM "+(m.memory_used/1073741824).toFixed(1)+" / "+(m.memory_total/1073741824).toFixed(1)+" GiB";}catch(e){$("status").textContent=String(e);}finally{polling=false;}}
tick();metrics();setInterval(tick,1000);setInterval(metrics,2000);
