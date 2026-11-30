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

let volumeBusy=false,volumeDragging=false;
function showSpeaker(s){$("volume").disabled=false;$("speaker-mute").disabled=false;$("volume").value=String(s.volume);$("volume-value").textContent=s.volume+"%";$("speaker-mute").textContent=s.muted?"Unmute":"Mute";}
async function refreshSpeaker(){if(volumeBusy||volumeDragging)return;volumeBusy=true;try{const s=await invoke("speaker_volume",{volume:null,toggle:false});if(!volumeDragging)showSpeaker(s);}catch(_){$("volume").disabled=true;$("speaker-mute").disabled=true;$("volume-value").textContent="Unavailable";}finally{volumeBusy=false;}}
$("volume").addEventListener("pointerdown",()=>{volumeDragging=true;});
$("volume").addEventListener("pointercancel",()=>{volumeDragging=false;});
$("volume").addEventListener("pointerup",()=>{volumeDragging=false;});
$("volume").addEventListener("input",()=>{$("volume-value").textContent=$("volume").value+"%";});
$("volume").addEventListener("change",async()=>{volumeDragging=false;volumeBusy=true;try{showSpeaker(await invoke("speaker_volume",{volume:Number($("volume").value),toggle:false}));}catch(e){$("status").textContent=String(e);}finally{volumeBusy=false;}});
$("speaker-mute").addEventListener("click",async()=>{if(volumeBusy)return;volumeBusy=true;try{showSpeaker(await invoke("speaker_volume",{volume:null,toggle:true}));}catch(e){$("status").textContent=String(e);}finally{volumeBusy=false;}});
refreshSpeaker();setInterval(refreshSpeaker,2000);

let pinBusy=false;
async function pinRun(fn){if(pinBusy)return;pinBusy=true;try{await fn();}catch(e){$("status").textContent=String(e);}finally{pinBusy=false;}}
function pinButton(name,fn){const b=document.createElement("button");b.textContent=name;b.addEventListener("click",()=>pinRun(fn));return b;}
async function loadPins(){
 const items=await invoke("quick_apps");$("pinned").replaceChildren();
 for(const [i,item] of items.entries()){
  const li=document.createElement("li"),label=document.createElement("span");label.textContent=item.name+"\n"+item.executable;li.append(label);
  const up=pinButton("Up",async()=>{await invoke("move_quick_app",{id:item.id,direction:-1});await loadPins();});up.disabled=i===0;
  const down=pinButton("Down",async()=>{await invoke("move_quick_app",{id:item.id,direction:1});await loadPins();});down.disabled=i===items.length-1;
  li.append(pinButton("Launch",()=>invoke("quick_launch",{id:item.id})),up,down,pinButton("Remove",async()=>{await invoke("remove_quick_app",{id:item.id});await loadPins();}));$("pinned").append(li);
 }
}
$("pick-app").addEventListener("click",()=>pinRun(async()=>{const p=await invoke("choose_quick_app");if(!p)return;$("app-path").value=p;if(!$("app-label").value)$("app-label").value=p.split(/[\\/]/).pop().replace(/\.exe$/i,"");}));
$("pin-app").addEventListener("click",()=>pinRun(async()=>{await invoke("add_quick_app",{name:$("app-label").value,executable:$("app-path").value});$("app-label").value="";$("app-path").value="";await loadPins();$("status").textContent="Pinned app saved";}));
pinRun(loadPins);
