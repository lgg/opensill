"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let timerPolling=false,timerBusy=false,timerEpoch=0,timerToken=null;
function showCountdown(s){
 if(typeof s?.token!=="string"||!(s.remaining===null||Number.isSafeInteger(s.remaining)&&s.remaining>=0))throw Error("Countdown unavailable");
 timerToken=s.token;const left=s.remaining;
 $("timer").textContent=left===null?(s.expired?"Time is up!":"Stopped"):Math.floor(left/60)+":"+String(left%60).padStart(2,"0");
 $("start").disabled=$("stop").disabled=timerBusy;
}
function unavailableCountdown(){timerToken=null;$("timer").textContent="Unavailable";$("start").disabled=$("stop").disabled=true;}

function dateKey(d){return [String(d.getFullYear()).padStart(4,"0"),String(d.getMonth()+1).padStart(2,"0"),String(d.getDate()).padStart(2,"0")].join("-");}
function parseDate(value){
 if(!/^\d{4}-\d{2}-\d{2}$/.test(value))return null;
 const [year,month,day]=value.split("-").map(Number);
 if(year<1900||year>9999)return null;
 const date=new Date(year,month-1,day,12);
 return dateKey(date)===value?date:null;
}
let selectedDate=new Date(),visibleMonth=new Date(selectedDate.getFullYear(),selectedDate.getMonth(),1,12),renderedToday=null;
const weekdayFormatter=new Intl.DateTimeFormat(undefined,{weekday:"short"});
const dayFormatter=new Intl.DateTimeFormat(undefined,{dateStyle:"full"});
const monthFormatter=new Intl.DateTimeFormat(undefined,{year:"numeric",month:"long"});
function renderCalendar(focusDay=false){
 const today=dateKey(new Date()),selected=dateKey(selectedDate);renderedToday=today;
 $("calendar").value=selected;
 $("calendar-month").textContent=monthFormatter.format(visibleMonth);
 $("calendar-selected").textContent=dayFormatter.format(selectedDate);
 $("calendar-prev").disabled=visibleMonth.getFullYear()===1900&&visibleMonth.getMonth()===0;
 $("calendar-next").disabled=visibleMonth.getFullYear()===9999&&visibleMonth.getMonth()===11;
 const root=$("calendar-grid");root.replaceChildren();
 for(let i=0;i<7;i++){
  const name=document.createElement("span");name.className="calendar-weekday";
  name.textContent=weekdayFormatter.format(new Date(2024,0,1+i,12));root.append(name);
 }
 const blanks=(visibleMonth.getDay()+6)%7;
 for(let i=0;i<blanks;i++){const blank=document.createElement("span");blank.setAttribute("aria-hidden","true");root.append(blank);}
 const y=visibleMonth.getFullYear(),m=visibleMonth.getMonth(),days=new Date(y,m+1,0,12).getDate();
 for(let d=1;d<=days;d++){
  const date=new Date(y,m,d,12),key=dateKey(date),button=document.createElement("button");
  button.type="button";button.textContent=String(d);button.dataset.date=key;
  button.setAttribute("aria-label",dayFormatter.format(date));button.setAttribute("aria-pressed",String(key===selected));
  if(key===selected)button.className="calendar-active";
  if(key===today)button.setAttribute("aria-current","date");
  button.addEventListener("click",()=>selectDate(date,true));
  button.addEventListener("keydown",event=>{
    const delta={ArrowLeft:-1,ArrowRight:1,ArrowUp:-7,ArrowDown:7}[event.key];
    if(delta===undefined)return;event.preventDefault();
    const next=new Date(y,m,d+delta,12);if(next.getFullYear()>=1900&&next.getFullYear()<=9999)selectDate(next,true);
  });
  root.append(button);if(focusDay&&key===selected)button.focus({preventScroll:true});
 }
}
function selectDate(date,focusDay=false){selectedDate=date;visibleMonth=new Date(date.getFullYear(),date.getMonth(),1,12);renderCalendar(focusDay);}
function moveMonth(delta){
 const next=new Date(visibleMonth.getFullYear(),visibleMonth.getMonth()+delta,1,12);
 if(next.getFullYear()<1900||next.getFullYear()>9999)return;
 visibleMonth=next;renderCalendar();
}
$("calendar-prev").addEventListener("click",()=>moveMonth(-1));
$("calendar-next").addEventListener("click",()=>moveMonth(1));
$("calendar-today").addEventListener("click",()=>selectDate(new Date()));
$("calendar").addEventListener("change",()=>{const date=parseDate($("calendar").value);if(date)selectDate(date);else renderCalendar();});
renderCalendar();
for(const [id,name] of [["explorer","Explorer"],["notepad","Notepad"],["calculator","Calculator"],["terminal","PowerShell"],["task_manager","Task Manager"]]){
 const b=document.createElement("button");b.textContent=name;b.addEventListener("click",async()=>{try{await invoke("quick_launch",{id});}catch(e){$("status").textContent=String(e);}});$("launch").append(b);
}
let commandBusy=false,aiOpening=false;
$("run-command").addEventListener("click",async()=>{
 if(commandBusy)return;
 const text=$("command-text").value;
 if(!text.trim()||Array.from(text).length>500){$("status").textContent="Enter 1–500 command characters";return;}
 commandBusy=true;$("command-text").disabled=$("run-command").disabled=true;
 try{$("status").textContent=await invoke("confirm_terminal",{text,targetToken:null})?"PowerShell launched":"Cancelled";}
 catch(e){$("status").textContent=String(e);}
 finally{commandBusy=false;$("command-text").disabled=$("run-command").disabled=false;}
});
$("desktop-ai").addEventListener("click",async()=>{
 if(aiOpening)return;aiOpening=true;$("desktop-ai").disabled=true;
 try{await invoke("show_ai_settings");}catch(e){$("status").textContent=String(e);}
 finally{aiOpening=false;$("desktop-ai").disabled=false;}
});
async function tick(){
 const now=new Date();$("date").textContent=now.toLocaleString();
 if(!document.hidden&&renderedToday!==dateKey(now)){
  // Do not move an explicitly selected date/month at midnight.
  renderCalendar();
 }
 if(timerPolling||timerBusy||document.hidden)return;timerPolling=true;const epoch=timerEpoch;
 try{const s=await invoke("countdown_status");if(epoch!==timerEpoch)return;showCountdown(s);}catch(_){if(epoch===timerEpoch)unavailableCountdown();}finally{timerPolling=false;if(epoch!==timerEpoch)tick();}
}
async function changeTimer(command,args){
 if(timerBusy||timerToken===null||document.hidden)return;const expectedToken=timerToken;
 timerBusy=true;timerEpoch++;$("start").disabled=$("stop").disabled=true;
 try{showCountdown(await invoke(command,{...args,expectedToken}));$("status").textContent=command==="countdown_start"?"Countdown running in OpenSill":"Countdown stopped";}
 catch(e){unavailableCountdown();$("status").textContent=String(e);}
 finally{timerBusy=false;$("start").disabled=$("stop").disabled=timerToken===null;tick();}
}
$("start").addEventListener("click",()=>changeTimer("countdown_start",{minutes:Number($("minutes").value)}));
$("stop").addEventListener("click",()=>changeTimer("countdown_stop"));
let polling=false;async function metrics(){if(polling||document.hidden)return;polling=true;try{const m=await invoke("system_metrics");$("metrics").textContent="CPU "+m.cpu.toFixed(0)+"% · RAM "+(m.memory_used/1073741824).toFixed(1)+" / "+(m.memory_total/1073741824).toFixed(1)+" GiB";}catch(_){$("metrics").textContent="System metrics unavailable";}finally{polling=false;}}
tick();metrics();setInterval(tick,1000);setInterval(metrics,2000);

let volumeBusy=false,volumeDragging=false,volumeEpoch=0,volumePolling=false,speakerDevice=null,dragDevice=null,dragCancelled=false,speakerMuted=null;
function showSpeaker(s){speakerDevice=s?.device_token||null;if(!speakerDevice||typeof s.muted!=="boolean")throw Error("Speaker identity unavailable");speakerMuted=s.muted;$("volume").disabled=false;$("speaker-mute").disabled=false;$("volume").value=String(s.volume);$("volume-value").textContent=s.volume+"%";$("speaker-mute").textContent=s.muted?"Unmute":"Mute";}
async function refreshSpeaker(){
 if(volumeBusy||volumeDragging||volumePolling||document.hidden)return;
 volumePolling=true;const epoch=volumeEpoch;
 try{const s=await invoke("speaker_volume",{volume:null,muted:null,delta:null,expectedDevice:null});if(epoch===volumeEpoch&&!volumeDragging)showSpeaker(s);}
 catch(_){if(epoch===volumeEpoch&&!volumeDragging){speakerDevice=null;$("volume").disabled=true;$("speaker-mute").disabled=true;$("volume-value").textContent="Unavailable";}}
 finally{volumePolling=false;if(epoch!==volumeEpoch)refreshSpeaker();}
}
async function changeSpeaker(volume,muted,expectedDevice=speakerDevice){
 if(volumeBusy||!expectedDevice||document.hidden)return;volumeBusy=true;volumeEpoch++;$("volume").disabled=$("speaker-mute").disabled=true;
 try{showSpeaker(await invoke("speaker_volume",{volume,muted,delta:null,expectedDevice}));}
 catch(e){speakerDevice=null;$("status").textContent=String(e);$("volume-value").textContent="Refreshing…";}
 finally{volumeBusy=false;refreshSpeaker();}
}
$("volume").addEventListener("pointerdown",()=>{volumeDragging=true;dragDevice=speakerDevice;dragCancelled=false;volumeEpoch++;});
function endDrag(){volumeDragging=false;}
function cancelDrag(){
 if(dragDevice!==null||volumeDragging){dragCancelled=true;dragDevice=null;volumeEpoch++;}
 endDrag();
}
$("volume").addEventListener("pointercancel",cancelDrag);
$("volume").addEventListener("keydown",event=>{
 if(["ArrowLeft","ArrowRight","ArrowUp","ArrowDown","Home","End","PageUp","PageDown"].includes(event.key)){
  dragCancelled=false;dragDevice=null;volumeDragging=false;volumeEpoch++;
 }
});
$("volume").addEventListener("pointerup",endDrag);
$("volume").addEventListener("lostpointercapture",endDrag);
$("volume").addEventListener("blur",cancelDrag);
window.addEventListener("pointerup",endDrag);
window.addEventListener("blur",cancelDrag);
$("volume").addEventListener("input",()=>{$("volume-value").textContent=$("volume").value+"%";});
$("volume").addEventListener("change",()=>{volumeDragging=false;if(dragCancelled){refreshSpeaker();return;}const expected=dragDevice||speakerDevice;dragDevice=null;return changeSpeaker(Number($("volume").value),null,expected);});
$("speaker-mute").addEventListener("click",()=>{if(speakerMuted!==null)return changeSpeaker(null,!speakerMuted);});
refreshSpeaker();setInterval(refreshSpeaker,2000);

let pinBusy=false,pinReady=false,pinEpoch=0,pinToken=null;
async function pinRun(fn){
 if(pinBusy)return;pinBusy=true;
 $("reload-pins").disabled=$("pick-app").disabled=$("pin-app").disabled=true;
 try{await fn();}catch(e){$("status").textContent=String(e);}
 finally{pinBusy=false;$("reload-pins").disabled=$("pick-app").disabled=false;$("pin-app").disabled=!pinReady;}
}
function pinButton(name,fn){const b=document.createElement("button");b.textContent=name;const epoch=pinEpoch;b.addEventListener("click",()=>pinRun(async()=>{if(!pinReady||epoch!==pinEpoch||document.hidden)throw Error("Pinned list changed; choose a current entry");await fn();}));return b;}
async function editPins(fn){
 try{await fn();}catch(e){try{await loadPins();}catch(_){}throw e;}
 await loadPins();
}
async function loadPins(){
 pinReady=false;pinToken=null;pinEpoch++;$("pinned").replaceChildren();
 const view=await invoke("quick_apps");
 if(typeof view?.token!=="string"||!view.token||!Array.isArray(view.items)||view.items.some(item=>typeof item?.review_token!=="string"||!item.review_token))throw Error("Invalid pinned app list");
 const {items,token}=view;pinToken=token;
 for(const [i,item] of items.entries()){
  const li=document.createElement("li"),label=document.createElement("span");label.textContent=item.name+"\n"+item.executable;li.append(label);
  const up=pinButton("Up",()=>editPins(()=>invoke("move_quick_app",{id:item.id,direction:-1,expectedList:token})));up.disabled=i===0;
  const down=pinButton("Down",()=>editPins(()=>invoke("move_quick_app",{id:item.id,direction:1,expectedList:token})));down.disabled=i===items.length-1;
  li.append(pinButton("Launch",()=>invoke("quick_launch",{id:item.id,expectedPin:item.review_token})),up,down,pinButton("Remove",()=>editPins(()=>invoke("remove_quick_app",{id:item.id,expectedList:token}))));$("pinned").append(li);
 }
 pinReady=true;
}
$("pick-app").addEventListener("click",()=>pinRun(async()=>{const p=await invoke("choose_quick_app");if(!p)return;$("app-path").value=p;if(!$("app-label").value)$("app-label").value=p.split(/[\\/]/).pop().replace(/\.exe$/i,"");}));
$("pin-app").addEventListener("click",()=>pinRun(async()=>{if(!pinReady)throw Error("Reload pinned apps first");await editPins(()=>invoke("add_quick_app",{name:$("app-label").value,executable:$("app-path").value,expectedList:pinToken}));$("app-label").value="";$("app-path").value="";$("status").textContent="Pinned app saved";}));
$("reload-pins").addEventListener("click",()=>pinRun(async()=>{await loadPins();$("status").textContent="Pinned apps refreshed";}));
pinRun(loadPins);
