"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let timerPolling=false,timerBusy=false,timerEpoch=0;
const now=new Date();$("calendar").value=[now.getFullYear(),String(now.getMonth()+1).padStart(2,"0"),String(now.getDate()).padStart(2,"0")].join("-");
for(const [id,name] of [["explorer","Explorer"],["notepad","Notepad"],["calculator","Calculator"],["terminal","PowerShell"],["task_manager","Task Manager"]]){
 const b=document.createElement("button");b.textContent=name;b.addEventListener("click",async()=>{try{await invoke("quick_launch",{id});}catch(e){$("status").textContent=String(e);}});$("launch").append(b);
}
async function tick(){
 $("date").textContent=new Date().toLocaleString();if(timerPolling||timerBusy||document.hidden)return;timerPolling=true;const epoch=timerEpoch;
 try{const s=await invoke("countdown_status");if(epoch!==timerEpoch)return;const left=s.remaining;$("timer").textContent=left===null?(s.expired?"Time is up!":"Stopped"):Math.floor(left/60)+":"+String(left%60).padStart(2,"0");}catch(e){if(epoch===timerEpoch)$("status").textContent=String(e);}finally{timerPolling=false;if(epoch!==timerEpoch)tick();}
}
async function changeTimer(command,args){
 if(timerBusy)return;timerBusy=true;timerEpoch++;$("start").disabled=$("stop").disabled=true;
 try{await invoke(command,args);$("status").textContent=command==="countdown_start"?"Countdown running in OpenSill":"Countdown stopped";}
 catch(e){$("status").textContent=String(e);}
 finally{timerBusy=false;$("start").disabled=$("stop").disabled=false;tick();}
}
$("start").addEventListener("click",()=>changeTimer("countdown_start",{minutes:Number($("minutes").value)}));
$("stop").addEventListener("click",()=>changeTimer("countdown_stop"));
let polling=false;async function metrics(){if(polling||document.hidden)return;polling=true;try{const m=await invoke("system_metrics");$("metrics").textContent="CPU "+m.cpu.toFixed(0)+"% · RAM "+(m.memory_used/1073741824).toFixed(1)+" / "+(m.memory_total/1073741824).toFixed(1)+" GiB";}catch(e){$("status").textContent=String(e);}finally{polling=false;}}
tick();metrics();setInterval(tick,1000);setInterval(metrics,2000);

let volumeBusy=false,volumeDragging=false,volumeEpoch=0,volumePolling=false;
function showSpeaker(s){$("volume").disabled=false;$("speaker-mute").disabled=false;$("volume").value=String(s.volume);$("volume-value").textContent=s.volume+"%";$("speaker-mute").textContent=s.muted?"Unmute":"Mute";}
async function refreshSpeaker(){
 if(volumeBusy||volumeDragging||volumePolling||document.hidden)return;
 volumePolling=true;const epoch=volumeEpoch;
 try{const s=await invoke("speaker_volume",{volume:null,toggle:false});if(epoch===volumeEpoch&&!volumeDragging)showSpeaker(s);}
 catch(_){if(epoch===volumeEpoch&&!volumeDragging){$("volume").disabled=true;$("speaker-mute").disabled=true;$("volume-value").textContent="Unavailable";}}
 finally{volumePolling=false;if(epoch!==volumeEpoch)refreshSpeaker();}
}
async function changeSpeaker(volume,toggle){
 if(volumeBusy)return;volumeBusy=true;volumeEpoch++;$("volume").disabled=$("speaker-mute").disabled=true;
 try{showSpeaker(await invoke("speaker_volume",{volume,toggle}));}
 catch(e){$("status").textContent=String(e);$("volume-value").textContent="Refreshing…";}
 finally{volumeBusy=false;refreshSpeaker();}
}
$("volume").addEventListener("pointerdown",()=>{volumeDragging=true;});
$("volume").addEventListener("pointercancel",()=>{volumeDragging=false;});
$("volume").addEventListener("pointerup",()=>{volumeDragging=false;});
$("volume").addEventListener("input",()=>{$("volume-value").textContent=$("volume").value+"%";});
$("volume").addEventListener("change",()=>{volumeDragging=false;return changeSpeaker(Number($("volume").value),false);});
$("speaker-mute").addEventListener("click",()=>changeSpeaker(null,true));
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
