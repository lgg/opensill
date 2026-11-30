"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let profile={show_media:true,show_clipboard:true,show_context:true,edge:"bottom",theme:"dark"};
let targetLanguage="ru";
let configKey="";
let activeApp="";
let customActions=[],builtinActions=[];let callControl=null;
let mediaTitle="";let mediaPolling=false;let speaker=null;let speakerDragging=false;
let snapshot = {text:"",kind:"empty"};
let busy = false;
let polling = false;
let capture = true;
let selection = true;
let preferSelection = true;
let signature = "";
let pointerUntil = 0;
let micPolling = false;
let micBusy = false;
let timerPolling = false;
let timerBusy = false;
async function run(work) {
  if (busy) return;
  busy = true;
  try { await work(); } catch (e) { $("status").textContent = String(e); } finally { busy = false; }
}
let group="widgets";
function button(name, fn) {
  const b = document.createElement("button");
  b.textContent = name;b.dataset.actionKey=group+":"+name; b.addEventListener("click", () => run(fn)); $(group).append(b);
}
function render() {
  $("kind").textContent = (snapshot.source === "selection" ? "Selection: " : "Clipboard: ") + snapshot.kind;$("kind").title=activeApp;if(activeApp)$("kind").textContent+=" · "+activeApp;
  const prior=document.activeElement;const focusKey=prior?.dataset?.actionKey;const strip=document.querySelector(".action-strip");const offset=strip?.scrollLeft||0;
  $("actions").replaceChildren();$("widgets").replaceChildren();group="widgets";
  const widgets={
    desktop:()=>{if(profile.show_desktop!==false)button("Desktop",()=>invoke("show_desktop"));},
    custom:()=>button("Custom actions",()=>invoke("show_actions")),
    files:()=>{if(profile.show_files!==false)button("Images / PDF",()=>invoke("show_files"));},
    call:()=>{if(profile.show_call!==false&&callControl){const executable=activeApp;button(callControl,async()=>{$("status").textContent=await invoke("end_call",{executable})?"Shortcut sent to "+executable:"Cancelled";});}},
    clipboard:()=>{if(profile.show_clipboard){button("Clipboard history",()=>invoke("show_history"));button("Windows history (Win+V)",()=>invoke("system_history"));}},
    media:()=>{if(profile.show_media){
      if(mediaTitle){const span=document.createElement("span");span.className="media-title";span.textContent=mediaTitle;span.title=mediaTitle;$("widgets").append(span);}
      button("Previous",()=>invoke("media_key",{action:"previous"}));button("Play / pause",()=>invoke("media_key",{action:"play_pause"}));button("Next",()=>invoke("media_key",{action:"next"}));
      button("Volume −",()=>invoke("media_key",{action:"volume_down"}));button("Volume +",()=>invoke("media_key",{action:"volume_up"}));
      if(speaker){
        const label=document.createElement("label"),value=document.createElement("span"),range=document.createElement("input");
        label.className="volume-control";value.textContent="Vol "+speaker.volume+"%";
        range.type="range";range.min="0";range.max="100";range.value=String(speaker.volume);range.dataset.actionKey="widgets:volume";range.setAttribute("aria-label","Speaker volume");
        range.addEventListener("pointerdown",()=>{speakerDragging=true;});
        range.addEventListener("input",()=>{value.textContent="Vol "+range.value+"%";});
        range.addEventListener("change",()=>{speakerDragging=false;run(async()=>{speaker=await invoke("speaker_volume",{volume:Number(range.value),toggle:false});render();});});
        range.addEventListener("pointerup",()=>{speakerDragging=false;});range.addEventListener("pointercancel",()=>{speakerDragging=false;});
        label.append(value,range);$("widgets").append(label);
      }
      button(speaker?.muted?"Unmute speaker":"Speaker mute",async()=>{if(speaker){speaker=await invoke("speaker_volume",{volume:null,toggle:true});render();}else await invoke("media_key",{action:"mute"});});
    }}
  };
  for(const key of profile.widget_order||["desktop","custom","files","call","clipboard","media"])widgets[key]?.();
  group="actions";
  if (!profile.show_context) {restoreFocus(focusKey,strip,offset);return;}
  for(const a of customActions){const text=snapshot.text,executable=activeApp;button(a.name,()=>invoke("run_action",{key:a.key,text,executable}));}
  for(const a of builtinActions){
    const text=snapshot.text,paths=snapshot.files||[],path=text.trim().replace(/^"(.*)"$/,"$1");
    const work={
      copy:async()=>{await invoke("copy_text",{text});$("status").textContent="Copied";},
      translate:async()=>{await invoke("translate",{text,target:a.value});$("status").textContent="Opened Google Translate";},
      ai:()=>invoke("show_ai",{text}),
      open_link:()=>invoke("open_link",{text}),qr:()=>invoke("show_qr",{text}),
      shorten:async()=>{const result=await invoke("shorten_url",{text});await invoke("copy_text",{text:result});$("status").textContent="Short URL copied";},
      git_hub:()=>invoke("open_link",{text:a.value}),
      explorer:()=>invoke("explorer_paths"),
      clipboard_files:()=>invoke("clipboard_paths"),
      copy_paths:()=>invoke("copy_text",{text:paths.join("\n")}),
      images:()=>invoke("context_images",{paths:a.value==="clipboard"?paths:[path]}),
      clipboard_image:()=>invoke("clipboard_image_tools"),
      save_image:async()=>{const file=await invoke("save_clipboard_image");$("status").textContent=file?"Saved: "+file:"Cancelled";},
      open_folder:()=>invoke("open_folder",{text:path}),
      reveal:()=>invoke("reveal_path",{text:path}),
      open_document:()=>invoke("open_document",{text:path}),
      terminal_here:()=>invoke("terminal_here",{text:path}),
      transform:()=>change(a.value,text),
      terminal:async()=>{$("status").textContent=await invoke("confirm_terminal",{text})?"PowerShell launched":"Cancelled";}
    }[a.id];
    if(work)button(a.label,work);
  }
  restoreFocus(focusKey,strip,offset);
}
function restoreFocus(key,strip,offset){if(strip)strip.scrollLeft=offset;if(key){const button=[...document.querySelectorAll("[data-action-key]")].find(b=>b.dataset.actionKey===key);if(button)button.focus({preventScroll:true});}}
async function change(action,text) {
  const result = await invoke("transform_text",{action,text});
  await invoke("copy_text",{text:result});
  $("status").textContent = "Result copied to clipboard";
}
async function poll() {
  if (polling || busy || speakerDragging || Date.now() < pointerUntil || document.hidden) return;
  polling = true;
  try {
    const data=await invoke("panel_context");
    const {snapshot:next,clipboard_enabled:enabled,selection_enabled:selectionEnabled,executable,actions,builtins,call_control:control,history_enabled:historyEnabled}=data;
    if (busy || speakerDragging || Date.now() < pointerUntil) return;
    preferSelection=data.prefer_selection!==false;$("source").textContent=preferSelection?"Prefer selection":"Clipboard only";
    capture = enabled;
    $("capture").textContent = capture ? "Pause clipboard" : "Resume clipboard";
    selection = selectionEnabled;
    $("selection").textContent = selection ? "Pause selection" : "Resume selection";
    const key = JSON.stringify([next,executable,actions,builtins,control,historyEnabled]);
    if (key !== signature) {
      signature = key;
      snapshot = next; activeApp=executable;customActions=actions;builtinActions=builtins;callControl=control; render();
      $("status").textContent = next.status === "ready" ? (next.source === "selection" ? "Selected text · local only" : "Current clipboard · local only · "+(historyEnabled?"history enabled":"history disabled")) : next.status;
    }
  } catch (e) { $("status").textContent = String(e); }
  finally { polling = false; }
}
$("refresh").addEventListener("click", () => run(() => invoke("refresh_context")));
$("capture").addEventListener("click", () => run(async () => {
  await invoke("set_clipboard_enabled",{enabled:!capture});
  snapshot = {text:"",kind:"empty"}; customActions=[]; builtinActions=[]; signature = ""; render();
}));
$("selection").addEventListener("click", () => run(async () => {
  await invoke("set_selection_enabled",{enabled:!selection});
  snapshot = {text:"",kind:"empty"}; customActions=[]; builtinActions=[]; signature = ""; render();
}));
$("source").addEventListener("click",()=>run(async()=>{
  await invoke("set_panel_source",{preferSelection:!preferSelection});signature="";
  preferSelection=!preferSelection;$("source").textContent=preferSelection?"Prefer selection":"Clipboard only";
  snapshot={text:"",kind:"empty"};builtinActions=[];customActions=[];render();
}));
$("settings").addEventListener("click",()=>run(()=>invoke("show_settings")));
async function loadConfig(){try{const [p,t]=await invoke("panel_config");const key=JSON.stringify([p,t]);if(key===configKey||busy||speakerDragging||Date.now()<pointerUntil)return;configKey=key;profile=p;targetLanguage=t;document.body.dataset.theme=p.theme;document.body.dataset.accent=p.accent||"blue";document.body.dataset.density=p.density||"comfortable";document.body.dataset.surface=p.surface||"glass";document.body.dataset.edge=p.edge;document.body.dataset.contextFirst=String(p.context_first!==false);$("microphone").hidden=$("timer").hidden=p.show_call===false;$("clock").hidden=p.show_clock===false;render();}catch(e){$("status").textContent=String(e);}}
$("quit").addEventListener("click", () => run(() => invoke("quit")));
function clock(){ $("clock").textContent = new Date().toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"}); }
// Do not replace a button between pointer-down and click if selection changes.
for(const id of ["actions","widgets"])$(id).addEventListener("pointerdown",()=>{pointerUntil=Date.now()+900;});
window.addEventListener("focus",()=>{pointerUntil=0;poll();});
window.addEventListener("blur",()=>{pointerUntil=0;signature="";poll();});
function showMic(muted){$("microphone").textContent=muted?"Mic muted":"Mic on";$("microphone").setAttribute("aria-pressed",String(muted));}
async function pollMic(){if(micPolling||micBusy)return;micPolling=true;try{const v=await invoke("microphone",{toggle:false});if(!micBusy)showMic(v);}catch(_){if(!micBusy)$("microphone").textContent="Mic unavailable";}finally{micPolling=false;}}
$("microphone").addEventListener("click",async()=>{if(micBusy||micPolling)return;micBusy=true;try{showMic(await invoke("microphone",{toggle:true}));}catch(e){$("status").textContent=String(e);}finally{micBusy=false;}});
function showTimer(s){$("timer").textContent=s===null?"Start call timer":Math.floor(s/60)+":"+String(s%60).padStart(2,"0")+" · Stop";}
async function pollTimer(){if(timerPolling||timerBusy)return;timerPolling=true;try{const v=await invoke("timer_elapsed");if(!timerBusy)showTimer(v);}catch(_){}finally{timerPolling=false;}}
$("timer").addEventListener("click",async()=>{if(timerBusy||timerPolling)return;timerBusy=true;try{showTimer(await invoke("timer_toggle"));}catch(e){$("status").textContent=String(e);}finally{timerBusy=false;}});
render(); clock(); setInterval(clock,1000); poll(); setInterval(poll,500);
loadConfig();setInterval(loadConfig,2000);
async function pollMedia(){if(mediaPolling||busy||speakerDragging||!profile.show_media||document.hidden)return;mediaPolling=true;try{const [v,s]=await Promise.all([invoke("media_info").catch(()=>null),invoke("speaker_volume",{volume:null,toggle:false}).catch(()=>null)]);const title=v?[v.title,v.artist].filter(Boolean).join(" — "):"";if((title!==mediaTitle||JSON.stringify(s)!==JSON.stringify(speaker))&&Date.now()>=pointerUntil&&!speakerDragging&&!busy){mediaTitle=title;speaker=s;render();}}catch(_){if(mediaTitle&&Date.now()>=pointerUntil){mediaTitle="";render();}}finally{mediaPolling=false;}}
pollMedia();setInterval(pollMedia,4000);
pollMic();setInterval(pollMic,2500);pollTimer();setInterval(pollTimer,1000);
