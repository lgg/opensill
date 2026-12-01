"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let timerPolling=false,timerBusy=false,timerEpoch=0,timerToken=null,timerRemaining=null,timerPaused=false;
function validMetrics(m){return typeof m?.cpu==="number"&&Number.isFinite(m.cpu)&&m.cpu>=0&&m.cpu<=100&&Number.isSafeInteger(m.memory_used)&&m.memory_used>=0&&Number.isSafeInteger(m.memory_total)&&m.memory_total>0&&m.memory_used<=m.memory_total;}
function showCountdown(s){
 if(typeof s?.token!=="string"||!s.token||typeof s.expired!=="boolean"||!(s.paused===undefined||typeof s.paused==="boolean")||!(s.remaining===null||Number.isSafeInteger(s.remaining)&&s.remaining>=0)||s.expired&&s.remaining!==null||s.paused===true&&!(s.remaining>0))throw Error("Countdown unavailable");
 timerToken=s.token;const left=s.remaining;timerRemaining=left;timerPaused=s.paused===true;
 $("timer").textContent=left===null?(s.expired?"Time is up!":"Stopped"):Math.floor(left/60)+":"+String(left%60).padStart(2,"0")+(timerPaused?" · Paused":"");
 timerControls();
}
function timerControls(){const disabled=timerBusy||timerToken===null||document.hidden;$("start").disabled=$("stop").disabled=disabled;$("pause-countdown").disabled=disabled||timerRemaining===null||timerRemaining===0;$("pause-countdown").textContent=timerPaused?"Resume":"Pause";}
function unavailableCountdown(){timerToken=null;timerRemaining=null;timerPaused=false;$("timer").textContent="Unavailable";timerControls();}

function dateKey(d){return [String(d.getFullYear()).padStart(4,"0"),String(d.getMonth()+1).padStart(2,"0"),String(d.getDate()).padStart(2,"0")].join("-");}
function parseDate(value){
 if(!/^\d{4}-\d{2}-\d{2}$/.test(value))return null;
 const [year,month,day]=value.split("-").map(Number);
 if(year<1900||year>9999)return null;
 const date=new Date(year,month-1,day,12);
 return dateKey(date)===value?date:null;
}
let selectedDate=new Date(),visibleMonth=new Date(selectedDate.getFullYear(),selectedDate.getMonth(),1,12),renderedToday=null,calendarEpoch=0;
const weekdayFormatter=new Intl.DateTimeFormat(undefined,{weekday:"short"});
const dayFormatter=new Intl.DateTimeFormat(undefined,{dateStyle:"full"});
const monthFormatter=new Intl.DateTimeFormat(undefined,{year:"numeric",month:"long"});
function renderCalendar(focusDay=false){
 const epoch=++calendarEpoch,today=dateKey(new Date()),selected=dateKey(selectedDate);renderedToday=today;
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
 // Exactly one calendar day is in the Tab order, even while browsing a
 // different month without changing the selected date.
 const focusDate=selectedDate.getFullYear()===y&&selectedDate.getMonth()===m?selectedDate.getDate():1;
 for(let d=1;d<=days;d++){
  const date=new Date(y,m,d,12),key=dateKey(date),button=document.createElement("button");
  button.type="button";button.textContent=String(d);button.dataset.date=key;button.tabIndex=d===focusDate?0:-1;
  button.setAttribute("aria-label",dayFormatter.format(date));button.setAttribute("aria-pressed",String(key===selected));
  if(key===selected)button.className="calendar-active";
  if(key===today)button.setAttribute("aria-current","date");
  button.addEventListener("click",()=>{if(epoch===calendarEpoch&&!document.hidden)selectDate(date,true);});
  button.addEventListener("keydown",event=>{
    if(epoch!==calendarEpoch||document.hidden)return;
    const weekday=(date.getDay()+6)%7;
    const delta={ArrowLeft:-1,ArrowRight:1,ArrowUp:-7,ArrowDown:7,Home:-weekday,End:6-weekday}[event.key];
    let next;
    if(delta!==undefined)next=new Date(y,m,d+delta,12);
    else if(event.key==="PageUp"||event.key==="PageDown"){
      const month=m+(event.key==="PageUp"?-1:1)*(event.shiftKey?12:1);
      const target=new Date(y,month,1,12);
      const last=new Date(target.getFullYear(),target.getMonth()+1,0,12).getDate();
      next=new Date(target.getFullYear(),target.getMonth(),Math.min(d,last),12);
    }else return;
    event.preventDefault();
    if(next.getFullYear()>=1900&&next.getFullYear()<=9999)selectDate(next,true);
  });
  root.append(button);if(focusDay&&key===selected)button.focus({preventScroll:true});
 }
}
function selectDate(date,focusDay=false){selectedDate=date;visibleMonth=new Date(date.getFullYear(),date.getMonth(),1,12);renderCalendar(focusDay);}
function moveMonth(delta){
 if(document.hidden)return;
 const next=new Date(visibleMonth.getFullYear(),visibleMonth.getMonth()+delta,1,12);
 if(next.getFullYear()<1900||next.getFullYear()>9999)return;
 visibleMonth=next;renderCalendar();
}
$("calendar-prev").addEventListener("click",()=>moveMonth(-1));
$("calendar-next").addEventListener("click",()=>moveMonth(1));
$("calendar-today").addEventListener("click",()=>{if(!document.hidden)selectDate(new Date());});
$("calendar").addEventListener("change",()=>{if(document.hidden)return;const date=parseDate($("calendar").value);if(date)selectDate(date);else renderCalendar();});
renderCalendar();
let launchBusy=false;
function launchControls(){for(const b of $("launch").children)b.disabled=launchBusy||document.hidden;}
async function launchApp(id,expectedPin=null){
 if(launchBusy||document.hidden)return;
 launchBusy=true;launchControls();const epoch=visibilityEpoch;
 try{await invoke("quick_launch",{id,expectedPin});if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent="Launch requested";}
 catch(e){if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{launchBusy=false;launchControls();}
}
for(const [id,name] of [["explorer","Explorer"],["notepad","Notepad"],["calculator","Calculator"],["terminal","PowerShell"],["task_manager","Task Manager"]]){
 const b=document.createElement("button");b.type="button";b.textContent=name;b.addEventListener("click",()=>launchApp(id));$("launch").append(b);
}
launchControls();
let commandBusy=false,utilityOpening=false;
$("run-command").addEventListener("click",async()=>{
 if(commandBusy||document.hidden)return;
 const text=$("command-text").value;
 if(!text.trim()||Array.from(text).length>500){$("status").textContent="Enter 1–500 command characters";return;}
 commandBusy=true;commandControls();const epoch=visibilityEpoch;
 try{const accepted=await invoke("confirm_terminal",{text,targetToken:null});if(epoch===visibilityEpoch&&!document.hidden){if(typeof accepted!=="boolean")throw Error("Command outcome unavailable");$("status").textContent=accepted?"PowerShell launched":"Cancelled";}}
 catch(e){if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{commandBusy=false;commandControls();}
});
function commandControls(){$("command-text").disabled=$("run-command").disabled=commandBusy||document.hidden;}
const utilityButtons=["desktop-ai","desktop-history","desktop-files","desktop-actions"];
function utilityControls(){for(const id of utilityButtons)$(id).disabled=utilityOpening||document.hidden;}
async function openUtility(work){
 if(utilityOpening||document.hidden)return;utilityOpening=true;utilityControls();const epoch=visibilityEpoch;
 try{await work();}catch(e){if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{utilityOpening=false;utilityControls();}
}
$("desktop-ai").addEventListener("click",()=>openUtility(()=>invoke("show_ai_settings")));
$("desktop-history").addEventListener("click",()=>openUtility(()=>invoke("show_history")));
$("desktop-files").addEventListener("click",()=>openUtility(()=>invoke("show_files")));
$("desktop-actions").addEventListener("click",()=>openUtility(()=>invoke("show_actions")));
async function tick(){
 const now=new Date();$("date").textContent=now.toLocaleString();
 if(!document.hidden&&renderedToday!==dateKey(now)){
  // Do not move an explicitly selected date/month at midnight.
  renderCalendar();
 }
 if(timerPolling||timerBusy||document.hidden)return;timerPolling=true;const epoch=timerEpoch;
 try{const s=await invoke("countdown_status");if(epoch!==timerEpoch||document.hidden)return;showCountdown(s);}catch(_){if(epoch===timerEpoch)unavailableCountdown();}finally{timerPolling=false;if(epoch!==timerEpoch)tick();}
}
async function changeTimer(command,args){
 if(timerBusy||timerToken===null||document.hidden)return;const expectedToken=timerToken;
 timerBusy=true;timerEpoch++;timerControls();
 const epoch=timerEpoch;
 try{const result=await invoke(command,{...args,expectedToken});if(epoch===timerEpoch&&!document.hidden){showCountdown(result);$("status").textContent=command==="countdown_start"?"Countdown running in OpenSill":command==="countdown_set_paused"?(result.paused?"Countdown paused":"Countdown resumed"):"Countdown stopped";}}
 catch(e){if(epoch===timerEpoch&&!document.hidden){unavailableCountdown();$("status").textContent=String(e);}}
 finally{timerBusy=false;timerControls();tick();}
}
$("start").addEventListener("click",()=>{
 if(document.hidden||timerBusy||timerToken===null)return;
 const minutes=Number($("minutes").value);
 if(!Number.isInteger(minutes)||minutes<1||minutes>1440){$("status").textContent="Choose 1–1440 whole minutes";return;}
 return changeTimer("countdown_start",{minutes});
});
$("stop").addEventListener("click",()=>changeTimer("countdown_stop"));
$("pause-countdown").addEventListener("click",()=>{if(!$("pause-countdown").disabled&&timerRemaining>0)return changeTimer("countdown_set_paused",{paused:!timerPaused});});
let polling=false,metricsEpoch=0;async function metrics(){if(polling||document.hidden)return;polling=true;const epoch=metricsEpoch;try{const m=await invoke("system_metrics");if(epoch!==metricsEpoch||document.hidden)return;if(!validMetrics(m))throw Error("Invalid metrics sample");$("metrics").textContent="CPU "+m.cpu.toFixed(0)+"% · RAM "+(m.memory_used/1073741824).toFixed(1)+" / "+(m.memory_total/1073741824).toFixed(1)+" GiB";}catch(_){if(epoch===metricsEpoch&&!document.hidden)$("metrics").textContent="System metrics unavailable";}finally{polling=false;if(epoch!==metricsEpoch&&!document.hidden)void metrics();}}
tick();metrics();setInterval(tick,1000);setInterval(metrics,2000);

let volumeBusy=false,volumeDragging=false,volumeEpoch=0,volumePolling=false,speakerDevice=null,dragDevice=null,dragCancelled=false,speakerMuted=null,dragStarted=0;
function showSpeaker(s){if(typeof s?.device_token!=="string"||!s.device_token||typeof s.muted!=="boolean"||!Number.isInteger(s.volume)||s.volume<0||s.volume>100)throw Error("Speaker state unavailable");speakerDevice=s.device_token;speakerMuted=s.muted;$("volume").disabled=false;$("speaker-mute").disabled=false;$("volume").value=String(s.volume);$("volume-value").textContent=s.volume+"%";$("speaker-mute").textContent=s.muted?"Unmute":"Mute";}
async function refreshSpeaker(){
 if(volumeDragging&&Date.now()-dragStarted>5000)cancelDrag();
 if(volumeBusy||volumeDragging||volumePolling||document.hidden)return;
 volumePolling=true;const epoch=volumeEpoch;
 try{const s=await invoke("speaker_volume",{volume:null,muted:null,delta:null,expectedDevice:null});if(epoch===volumeEpoch&&!volumeDragging&&!document.hidden)showSpeaker(s);}
 catch(_){if(epoch===volumeEpoch&&!volumeDragging&&!document.hidden){speakerDevice=null;speakerMuted=null;$("volume").disabled=true;$("speaker-mute").disabled=true;$("volume-value").textContent="Unavailable";}}
 finally{volumePolling=false;if(epoch!==volumeEpoch)refreshSpeaker();}
}
async function changeSpeaker(volume,muted,expectedDevice=speakerDevice){
 if(volumeBusy||!expectedDevice||document.hidden||volume!==null&&(!Number.isInteger(volume)||volume<0||volume>100))return;volumeBusy=true;volumeEpoch++;$("volume").disabled=$("speaker-mute").disabled=true;
 const epoch=volumeEpoch;
 try{const s=await invoke("speaker_volume",{volume,muted,delta:null,expectedDevice});if(epoch===volumeEpoch&&!document.hidden){if(s?.device_token!==expectedDevice)throw Error("Speaker endpoint changed; refreshing");showSpeaker(s);}}
 catch(e){if(epoch===volumeEpoch&&!document.hidden){speakerDevice=null;speakerMuted=null;$("status").textContent=String(e);$("volume-value").textContent="Refreshing…";}}
 finally{volumeBusy=false;refreshSpeaker();}
}
$("volume").addEventListener("pointerdown",()=>{if(document.hidden||volumeBusy||!speakerDevice)return;volumeDragging=true;dragStarted=Date.now();dragDevice=speakerDevice;dragCancelled=false;volumeEpoch++;});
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
window.addEventListener("pointercancel",cancelDrag);
window.addEventListener("blur",cancelDrag);
$("volume").addEventListener("input",()=>{$("volume-value").textContent=$("volume").value+"%";});
$("volume").addEventListener("change",()=>{volumeDragging=false;if(dragCancelled||document.hidden){refreshSpeaker();return;}const expected=dragDevice||speakerDevice;dragDevice=null;return changeSpeaker(Number($("volume").value),null,expected);});
$("speaker-mute").addEventListener("click",()=>{if(speakerMuted!==null)return changeSpeaker(null,!speakerMuted);});
refreshSpeaker();setInterval(refreshSpeaker,2000);

let pinBusy=false,pinReady=false,pinEpoch=0,pinToken=null,pinResume=false,pinEdit=null,pinEditToken=null,visibilityEpoch=0,pinCount=0;
function resetPinDraft(){pinEdit=null;pinEditToken=null;$("app-label").value="";$("app-path").value="";$("pin-app").textContent="Save pinned app";$("cancel-pin-edit").hidden=true;}
function startPinEdit(item){if(($("app-label").value||$("app-path").value)&&!window.confirm("Discard current pinned-app draft?"))return;pinEdit=item.id;pinEditToken=item.review_token;$("app-label").value=item.name;$("app-path").value=item.executable;$("pin-app").textContent="Apply pinned app edit";$("cancel-pin-edit").hidden=false;}
async function pinRun(fn){
 if(pinBusy||document.hidden)return;pinBusy=true;const visibility=visibilityEpoch;
 $("reload-pins").disabled=$("pick-app").disabled=$("pin-app").disabled=$("app-label").disabled=$("cancel-pin-edit").disabled=true;
 $("pinned").setAttribute("aria-busy","true");
 try{await fn();}catch(e){if(visibility===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}
 finally{pinBusy=false;$("pinned").setAttribute("aria-busy","false");$("cancel-pin-edit").disabled=document.hidden;$("reload-pins").disabled=$("pick-app").disabled=$("app-label").disabled=document.hidden;$("pin-app").disabled=!pinReady||document.hidden;if(pinResume&&!document.hidden){pinResume=false;void pinRun(loadPins);}}
}
function pinButton(name,fn){const b=document.createElement("button");b.textContent=name;const epoch=pinEpoch;b.addEventListener("click",()=>pinRun(async()=>{if(!pinReady||epoch!==pinEpoch||document.hidden)throw Error("Pinned list changed; choose a current entry");await fn();}));return b;}
async function editPins(fn){
 const visibility=visibilityEpoch;
 try{await fn();}catch(e){if(visibility===visibilityEpoch&&!document.hidden){try{await loadPins();}catch(_){}}throw e;}
 if(visibility===visibilityEpoch&&!document.hidden)await loadPins();
}
async function loadPins(){
 pinReady=false;pinToken=null;pinCount=0;const epoch=++pinEpoch;$("pinned").replaceChildren();
 if(document.hidden)return;
 const view=await invoke("quick_apps");if(epoch!==pinEpoch||document.hidden)return;
 if(typeof view?.token!=="string"||!view.token||!Array.isArray(view.items)||view.items.length>30||view.items.some(item=>typeof item?.review_token!=="string"||!item.review_token||typeof item.id!=="string"||!item.id||typeof item.name!=="string"||!item.name.trim()||typeof item.executable!=="string"||!item.executable)||new Set(view.items.map(item=>item.id)).size!==view.items.length)throw Error("Invalid pinned app list");
 const {items,token}=view;pinToken=token;pinCount=items.length;
 for(const [i,item] of items.entries()){
  const li=document.createElement("li"),label=document.createElement("span");label.textContent=item.name+"\n"+item.executable;li.append(label);
  const up=pinButton("Up",()=>editPins(()=>invoke("move_quick_app",{id:item.id,direction:-1,expectedList:token})));up.disabled=i===0;
  const down=pinButton("Down",()=>editPins(()=>invoke("move_quick_app",{id:item.id,direction:1,expectedList:token})));down.disabled=i===items.length-1;
  li.append(pinButton("Launch",()=>launchApp(item.id,item.review_token)),pinButton("Edit",()=>startPinEdit(item)),up,down,pinButton("Remove",async()=>{await editPins(()=>invoke("remove_quick_app",{id:item.id,expectedList:token}));if(pinEdit===item.id)resetPinDraft();}));$("pinned").append(li);
 }
 if(pinEdit!==null&&!items.some(item=>item.id===pinEdit&&item.review_token===pinEditToken)){resetPinDraft();$("status").textContent="Edited pin changed; select it again";}
 pinReady=true;
}
$("pick-app").addEventListener("click",()=>pinRun(async()=>{const epoch=visibilityEpoch,p=await invoke("choose_quick_app");if(p===null||document.hidden||epoch!==visibilityEpoch)return;if(typeof p!=="string"||!p||p.length>1024)throw Error("Invalid executable picker response");$("app-path").value=p;if(!$("app-label").value)$("app-label").value=p.split(/[\\/]/).pop().replace(/\.exe$/i,"");}));
$("cancel-pin-edit").addEventListener("click",()=>{if(!pinBusy&&!document.hidden)resetPinDraft();});
$("pin-app").addEventListener("click",()=>pinRun(async()=>{
 if(!pinReady)throw Error("Reload pinned apps first");
 const id=pinEdit,name=$("app-label").value.trim(),executable=$("app-path").value,expectedList=pinToken,visibility=visibilityEpoch;
 if(!name||name.length>80||!executable)throw Error("Enter an app label and choose an executable");
 if(id===null&&pinCount>=30)throw Error("Pinned app limit reached; remove an entry first");
 await editPins(async()=>{await (id===null?invoke("add_quick_app",{name,executable,expectedList}):invoke("edit_quick_app",{id,name,executable,expectedList}));if(visibility===visibilityEpoch&&!document.hidden)resetPinDraft();});if(visibility===visibilityEpoch&&!document.hidden)$("status").textContent="Pinned app saved";
}));
$("reload-pins").addEventListener("click",()=>pinRun(async()=>{const visibility=visibilityEpoch;await loadPins();if(visibility===visibilityEpoch&&!document.hidden)$("status").textContent="Pinned apps refreshed";}));
document.addEventListener("visibilitychange",()=>{
 utilityControls();commandControls();launchControls();
 if(document.hidden){
  visibilityEpoch++;$("command-text").value="";resetPinDraft();$("status").textContent="";calendarEpoch++;timerEpoch++;unavailableCountdown();metricsEpoch++;$("metrics").textContent="";
  cancelDrag();volumeEpoch++;speakerDevice=null;speakerMuted=null;$("volume").disabled=$("speaker-mute").disabled=true;$("volume-value").textContent="";
  $("app-label").disabled=true;pinEpoch++;pinReady=false;pinToken=null;$("pinned").replaceChildren();$("pin-app").disabled=$("reload-pins").disabled=$("pick-app").disabled=$("cancel-pin-edit").disabled=true;
  return;
 }
 $("cancel-pin-edit").disabled=pinBusy;renderCalendar();void tick();void metrics();void refreshSpeaker();if(pinBusy)pinResume=true;else void pinRun(loadPins);
});
if(!document.hidden)pinRun(loadPins);
