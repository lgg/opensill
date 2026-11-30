"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let timerPolling=false;
const now=new Date();$("calendar").value=[now.getFullYear(),String(now.getMonth()+1).padStart(2,"0"),String(now.getDate()).padStart(2,"0")].join("-");
for(const [id,name] of [["explorer","Explorer"],["notepad","Notepad"],["calculator","Calculator"],["terminal","PowerShell"],["task_manager","Task Manager"]]){
 const b=document.createElement("button");b.textContent=name;b.addEventListener("click",async()=>{try{await invoke("quick_launch",{id});}catch(e){$("status").textContent=String(e);}});$("launch").append(b);
}
async function tick(){
 $("date").textContent=new Date().toLocaleString();if(timerPolling)return;timerPolling=true;
 try{const s=await invoke("countdown_status");const left=s.remaining;$("timer").textContent=left===null?(s.expired?"Time is up!":"Stopped"):Math.floor(left/60)+":"+String(left%60).padStart(2,"0");}catch(e){$("status").textContent=String(e);}finally{timerPolling=false;}
}
$("start").addEventListener("click",async()=>{try{await invoke("countdown_start",{minutes:Number($("minutes").value)});$("status").textContent="Countdown running in OpenSill";tick();}catch(e){$("status").textContent=String(e);}});
$("stop").addEventListener("click",async()=>{try{await invoke("countdown_stop");tick();}catch(e){$("status").textContent=String(e);}});
let polling=false;async function metrics(){if(polling)return;polling=true;try{const m=await invoke("system_metrics");$("metrics").textContent="CPU "+m.cpu.toFixed(0)+"% · RAM "+(m.memory_used/1073741824).toFixed(1)+" / "+(m.memory_total/1073741824).toFixed(1)+" GiB";}catch(e){$("status").textContent=String(e);}finally{polling=false;}}
tick();metrics();setInterval(tick,1000);setInterval(metrics,2000);
