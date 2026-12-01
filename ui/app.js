"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let profile={show_media:true,show_clipboard:true,show_context:true,edge:"bottom",theme:"dark"};
let configKey="",statusKey="",mediaKey="";
let targetToken=null;
let activeApp="";
let customActions=[],builtinActions=[],quickApps=[];let callControl=null;
let microphoneDevice=null,microphoneMuted=null;
let mediaTitle="";let mediaPlaying=null;let mediaSession=null;let metrics=null,countdown=null;let speaker=null;let speakerDragging=false;
let snapshot = {text:"",kind:"empty"};
let busy = false;
let interactionEpoch=0;
let polling = false,ready=false,suspended=false;
const stateControls=["capture","selection","source","microphone","timer"];
for(const id of stateControls)$(id).disabled=true;
function unavailable(collapsed=false){
 const changed=suspended!==collapsed||ready;
 suspended=collapsed;
 for(const id of ["refresh","settings","quit"])$(id).disabled=collapsed;
 ready=false;for(const id of stateControls)$(id).disabled=true;
 $("capture").textContent="Clipboard unavailable";$("selection").textContent="Selection unavailable";
 $("source").textContent="Source unavailable";$("microphone").textContent="Mic unavailable";$("timer").textContent="Timer unavailable";
 callTimer=null;microphoneDevice=null;microphoneMuted=null;mediaTitle="";mediaPlaying=null;mediaSession=null;speaker=null;mediaKey="";metrics=null;countdown=null;quickApps=[];
 clearContext();if(changed||!collapsed)render();
}
let capture = true;
let selection = true;
let preferSelection = true;
let signature = "";
let pointerUntil = 0;
let pointerPressed=false,pointerPressedAt=0;
function pointerHeld(){if(pointerPressed&&Date.now()-pointerPressedAt>5000){pointerPressed=false;speakerDragging=false;}return pointerPressed||speakerDragging;}
let micBusy = false;
let timerBusy=false,callTimer=null;
async function run(work) {
  if (busy) return;
  busy = true;interactionEpoch++;
  try { await work(); } catch (e) { $("status").textContent = String(e); } finally { busy = false; }
}
let group="widgets",renderGeneration=0;
function clearContext(){snapshot={text:"",kind:"empty",status:"refreshing"};customActions=[];builtinActions=[];targetToken=null;callControl=null;activeApp="";signature="";statusKey="";}
function button(name, fn, identity=name) {
  const b = document.createElement("button");
  b.textContent = name;b.dataset.actionKey=group+":"+identity;
  const expected=group==="actions"?signature:null,generation=renderGeneration;
  b.addEventListener("click", () => run(async()=>{
    if(generation!==renderGeneration||suspended||document.hidden)throw Error("Panel is not interactive; reveal it and retry");
    let baseline=null;
    if(expected!==null){
      try{
        if(expected!==signature||document.hidden)throw Error("Context changed; refresh and retry");
        baseline=await invoke("validate_panel_context",{expected});
        // The native reply may have been queued before a blur invalidated
        // the UI. Never dispatch a captured closure after that invalidation.
        if(generation!==renderGeneration||expected!==signature||document.hidden)throw Error("Context changed; refresh and retry");
      }catch(e){clearContext();render();throw e;}
    }
    await fn(baseline);
  })); $(group).append(b);
}
function render() {
  renderGeneration++;
  $("kind").textContent = (snapshot.source === "selection" ? "Selection: " : "Clipboard: ") + snapshot.kind;$("kind").title=activeApp;if(activeApp)$("kind").textContent+=" · "+activeApp;
  const preview=$("preview");const detail=snapshot.text?.replace(/\s+/g," ").trim()||((snapshot.files||[]).length?`${snapshot.files.length} file(s)`:"");
  preview.hidden=!profile.show_context||!profile.show_preview||!detail;preview.textContent=preview.hidden?"":Array.from(detail).slice(0,100).join("")+(Array.from(detail).length>100?"…":"");
  const prior=document.activeElement;const focusKey=prior?.dataset?.actionKey;const strip=document.querySelector(".action-strip");const offset=strip?.scrollLeft||0;const top=document.querySelector(".top"),main=document.querySelector("main");const topOffset=top?.scrollLeft||0,vertical=main?.scrollTop||0;
  $("actions").replaceChildren();$("widgets").replaceChildren();group="widgets";
  if(suspended)return;
  const widgets={
    desktop:()=>{if(profile.show_desktop!==false)button("Desktop",()=>invoke("show_desktop"));if(profile.show_quick_apps)for(const item of quickApps)button(item.name,()=>invoke("quick_launch",{id:item.id,expectedPin:item.review_token}),"pin:"+item.id);},
    custom:()=>button("Custom actions",()=>invoke("show_actions")),
    files:()=>{if(profile.show_files!==false)button("Images / PDF",()=>invoke("show_files"));},
    call:()=>{if(profile.show_call!==false&&callControl){const executable=activeApp,targetTokenAtRender=targetToken;button(callControl,async()=>{$("status").textContent=await invoke("end_call",{executable,targetToken:targetTokenAtRender})?"Shortcut sent to "+executable:"Cancelled";});}},
    clipboard:()=>{if(profile.show_clipboard)button("Clipboard history",()=>invoke("show_history"));if(profile.show_windows_history)button("Windows history (Win+V)",()=>invoke("system_history"));},
    media:()=>{if(ready&&profile.show_media){
      if(mediaTitle){const span=document.createElement("span");span.className="media-title";span.textContent=mediaTitle;span.title=mediaTitle;$("widgets").append(span);}
      const expectedApp=mediaSession?.app||null;
      if(mediaSession&&!expectedApp){const note=document.createElement("span");note.textContent="Media controls unavailable";$("widgets").append(note);}
      const playbackAction=mediaSession?(mediaPlaying?"pause":"play"):"play_pause";
      const playbackAllowed=mediaSession?((mediaPlaying?mediaSession.can_pause:mediaSession.can_play)===true||mediaSession.can_toggle===true):true;
      for(const [label,action,allowed] of [["Previous","previous",mediaSession?.can_previous],[mediaSession?(mediaPlaying?"Pause":"Play"):"Play / pause",playbackAction,playbackAllowed],["Next","next",mediaSession?.can_next]]){
        if(!mediaSession||(expectedApp&&allowed===true))button(label,()=>invoke("media_key",{action,expectedApp}));
      }
      const reviewedSpeaker=speaker,generation=renderGeneration;
      async function changeVolume(volume,muted,delta=null){
        try{speaker=await invoke("speaker_volume",{volume,muted,delta,expectedDevice:reviewedSpeaker.device_token});}
        catch(e){speaker=null;throw e;}finally{mediaKey="";render();}
      }
      if(reviewedSpeaker?.device_token){
        button("Volume −",()=>changeVolume(null,null,-5));
        button("Volume +",()=>changeVolume(null,null,5));
      }else{
        button("System volume −",()=>invoke("media_key",{action:"volume_down"}));
        button("System volume +",()=>invoke("media_key",{action:"volume_up"}));
      }
      if(reviewedSpeaker?.device_token){
        const label=document.createElement("label"),value=document.createElement("span"),range=document.createElement("input");
        label.className="volume-control";value.textContent="Vol "+speaker.volume+"%";
        range.type="range";range.min="0";range.max="100";range.value=String(speaker.volume);range.dataset.actionKey="widgets:volume";range.setAttribute("aria-label","Speaker volume");
        let cancelled=false;
        range.addEventListener("pointerdown",()=>{speakerDragging=true;cancelled=false;});
        range.addEventListener("keydown",event=>{if(["ArrowLeft","ArrowRight","ArrowUp","ArrowDown","Home","End","PageUp","PageDown"].includes(event.key))cancelled=false;});
        range.addEventListener("input",()=>{value.textContent="Vol "+range.value+"%";});
        range.addEventListener("change",()=>{speakerDragging=false;return run(async()=>{
          if(cancelled||generation!==renderGeneration||suspended||document.hidden)throw Error("Speaker control changed; refresh before retrying");
          await changeVolume(Number(range.value),null);
        });});
        range.addEventListener("pointerup",()=>{speakerDragging=false;});range.addEventListener("pointercancel",()=>{speakerDragging=false;cancelled=true;value.textContent="Vol "+reviewedSpeaker.volume+"%";range.value=String(reviewedSpeaker.volume);});
        label.append(value,range);$("widgets").append(label);
      }
      button(reviewedSpeaker?.device_token?reviewedSpeaker.muted?"Unmute speaker":"Speaker mute":"Toggle system mute",async()=>{if(reviewedSpeaker?.device_token){await changeVolume(null,!reviewedSpeaker.muted);}else await invoke("media_key",{action:"mute"});});
    }},
    metrics:()=>{if(profile.show_metrics&&metrics){const node=document.createElement("span");node.className="system-widget";node.dataset.widget="metrics";node.textContent=metricLabel(metrics);$("widgets").append(node);}},
    countdown:()=>{if(profile.show_countdown&&countdown){const node=document.createElement("button");node.type="button";node.className="system-widget";node.dataset.widget="countdown";node.dataset.actionKey="widgets:countdown";node.textContent=countdownLabel(countdown);const generation=renderGeneration;node.addEventListener("click",()=>run(()=>{if(generation===renderGeneration&&!suspended&&!document.hidden)return invoke("show_desktop");}));$("widgets").append(node);}}
  };
  for(const key of profile.widget_order||["desktop","custom","files","call","clipboard","media","metrics","countdown"])widgets[key]?.();
  group="actions";
  if (!profile.show_context) {restoreFocus(focusKey,strip,offset,top,topOffset,main,vertical);return;}
  for(const a of customActions){const expectedContext=signature;button(a.name,()=>invoke("run_action",{key:a.key,expectedContext}),a.key);}
  for(const a of builtinActions){
    const text=snapshot.text,paths=snapshot.files||[],targetTokenAtRender=targetToken,expectedSequence=snapshot.sequence??null,path=text.trim().replace(/^"(.*)"$/,"$1");
    const sourceAtRender=snapshot.source;
    const outputVersion=baseline=>baseline&&Number.isInteger(baseline.sequence)&&baseline.sequence>0&&typeof baseline.owner==="string"&&(sourceAtRender!=="clipboard"||baseline.sequence===expectedSequence)?baseline:null;
    const work={
      copy:async()=>{await invoke("copy_text",{text});$("status").textContent="Copied";},
      translate:async()=>{await invoke("translate",{text,target:a.value});$("status").textContent="Opened Google Translate";},
      ai:()=>invoke("show_ai",{text,instruction:a.value||null}),
      open_link:()=>invoke("open_link",{text}),qr:()=>invoke("show_qr",{text}),
      shorten:async baseline=>{const result=await invoke("shorten_url",{text,provider:a.value});$("status").textContent=await invoke("publish_computed_text",{text:result,expectedVersion:outputVersion(baseline)});},
      git_hub:()=>invoke("open_link",{text:a.value}),
      explorer:()=>invoke("explorer_paths",{targetToken:targetTokenAtRender}),
      clipboard_files:()=>invoke("clipboard_paths",{expectedSequence}),
      copy_paths:()=>invoke("copy_text",{text:paths.join("\n")}),
      images:()=>invoke("context_images",{paths:a.value==="clipboard"?paths:[path]}),
      clipboard_image:()=>invoke("clipboard_image_tools",{expectedSequence}),
      save_image:async()=>{const file=await invoke("save_clipboard_image",{expectedSequence});$("status").textContent=file?"Saved: "+file:"Cancelled";},
      open_folder:()=>invoke("open_folder",{text:path}),
      reveal:()=>invoke("reveal_path",{text:path}),
      open_document:()=>invoke("open_document",{text:path}),
      terminal_here:()=>invoke("terminal_here",{text:path}),
      transform:baseline=>change(a.value,text,outputVersion(baseline)),
      terminal:async()=>{$("status").textContent=await invoke("confirm_terminal",{text,targetToken:targetTokenAtRender})?"PowerShell launched":"Cancelled";}
    }[a.id];
    if(work)button(a.label,work,a.id+":"+a.value);
  }
  restoreFocus(focusKey,strip,offset,top,topOffset,main,vertical);
}
function metricLabel(m){const gib=n=>(n/1073741824).toFixed(1);return "CPU "+m.cpu.toFixed(0)+"% · RAM "+gib(m.memory_used)+"/"+gib(m.memory_total)+" GiB";}
function countdownLabel(c){return c.remaining===null?(c.expired?"Time is up!":"Countdown"):Math.floor(c.remaining/60)+":"+String(c.remaining%60).padStart(2,"0");}
function updateWidgets(){
 for(const n of $("widgets").children){
  if(n.dataset.widget==="metrics"&&metrics)n.textContent=metricLabel(metrics);
  if(n.dataset.widget==="countdown"&&countdown)n.textContent=countdownLabel(countdown);
 }
}
function restoreFocus(key,strip,offset,top,topOffset,main,vertical){if(strip)strip.scrollLeft=offset;if(top)top.scrollLeft=topOffset;if(main)main.scrollTop=vertical;if(key){const button=[...document.querySelectorAll("[data-action-key]")].find(b=>b.dataset.actionKey===key);if(button)button.focus({preventScroll:true});}}
async function change(action,text,expectedVersion) {
  const result = await invoke("transform_text",{action,text});
  if(action==="json_validate"){$("status").textContent=result;return;}
  $("status").textContent=await invoke("publish_computed_text",{text:result,expectedVersion});
}
function applyProfile(p){
  const key=JSON.stringify(p);if(key===configKey)return false;
  configKey=key;profile=p;document.body.dataset.theme=p.theme;
  document.body.dataset.accent=p.accent||"blue";document.body.dataset.density=p.density||"comfortable";
  document.body.dataset.surface=p.surface||"glass";document.body.dataset.edge=p.edge;
  document.body.dataset.contextFirst=String(p.context_first!==false);
  $("microphone").hidden=$("timer").hidden=p.show_call===false;$("clock").hidden=p.show_clock===false;
  return true;
}
async function poll(){
  if(polling||busy||micBusy||timerBusy||pointerHeld()||Date.now()<pointerUntil||document.hidden)return;
  polling=true;const epoch=interactionEpoch;
  try{
    const data=await invoke("panel_context",{knownContext:signature||null});
    if(epoch!==interactionEpoch||busy||micBusy||timerBusy||pointerHeld()||Date.now()<pointerUntil||document.hidden)return;
    if(data.interactive===false){
      // A native auto-hide strip or failed topology is not an actionable
      // webview. Revoke stale previews and widget handlers even if a CSS
      // breakpoint has not yet been applied by WebView2.
      unavailable(true);$("status").textContent="Panel collapsed or unavailable";for(const id of ["refresh","settings","quit"])$(id).disabled=true;return;
    }
    let redraw=!ready||suspended;suspended=false;ready=true;redraw=applyProfile(data.profile)||redraw;
    for(const id of ["capture","selection","source","refresh","settings","quit"])$(id).disabled=false;
     if(data.context){
      const ctx=data.context;signature=data.context_stamp;snapshot=ctx.snapshot;activeApp=ctx.executable;
      targetToken=ctx.target_token;customActions=ctx.actions;builtinActions=ctx.builtins;callControl=ctx.call_control;quickApps=ctx.quick_apps||[];
      redraw=true;
    }
    preferSelection=data.prefer_selection!==false;$("source").textContent=preferSelection?"Prefer selection":"Clipboard only";
    capture=data.clipboard_enabled;$("capture").textContent=capture?"Pause clipboard":"Resume clipboard";
    selection=data.selection_enabled;$("selection").textContent=selection?"Pause selection":"Resume selection";
    const media=data.media?.media||null, nextSpeaker=data.media?.speaker||null;
    const nextMediaKey=JSON.stringify([media,nextSpeaker]);
    if(mediaKey!==nextMediaKey){
      mediaKey=nextMediaKey;mediaTitle=media?[media.title,media.artist].filter(Boolean).join(" — "):"";
      mediaPlaying=media?media.playing:null;mediaSession=media;speaker=nextSpeaker;redraw=true;
    }
    if(!micBusy)showMic(data.media?.microphone??null);
    if(!timerBusy)showTimer(data.call_timer??null);
    if(Boolean(metrics)!==Boolean(data.metrics)||Boolean(countdown)!==Boolean(data.countdown))redraw=true;
    metrics=data.metrics||null;countdown=data.countdown||null;
    if(redraw)render();else updateWidgets();
    const nextStatus=JSON.stringify([signature,data.history_enabled,data.selection_status]);
    if(nextStatus!==statusKey){
      statusKey=nextStatus;
      let status=snapshot.status==="ready"?(snapshot.source==="selection"?"Selected text · local only":"Current clipboard · local only · "+(data.history_enabled?"history enabled":"history disabled")):(snapshot.status||"waiting");
      if(preferSelection&&snapshot.source!=="selection"&&/timed out|unavailable/.test(data.selection_status||""))status+=" · "+data.selection_status;
      $("status").textContent=status;
    }
  }catch(e){if(epoch===interactionEpoch){unavailable();$("status").textContent=String(e);}}
  finally{polling=false;}
}
$("refresh").addEventListener("click", () => run(async()=>{if(suspended)return;clearContext();render();await invoke("refresh_context");}));
$("capture").addEventListener("click", () => run(async () => {
  if(!ready)return;const next=!capture;await invoke("set_clipboard_enabled",{enabled:next});capture=next;$("capture").textContent=capture?"Pause clipboard":"Resume clipboard";
  clearContext();render();
}));
$("selection").addEventListener("click", () => run(async () => {
  if(!ready)return;const next=!selection;await invoke("set_selection_enabled",{enabled:next});selection=next;$("selection").textContent=selection?"Pause selection":"Resume selection";
  clearContext();render();
}));
$("source").addEventListener("click",()=>run(async()=>{
  if(!ready)return;await invoke("set_panel_source",{preferSelection:!preferSelection});signature="";
  preferSelection=!preferSelection;$("source").textContent=preferSelection?"Prefer selection":"Clipboard only";
  clearContext();render();
}));
$("settings").addEventListener("click",()=>run(()=>{if(!suspended)return invoke("show_settings");}));
$("quit").addEventListener("click", () => run(() => {if(!suspended)return invoke("quit");}));
function clock(){ $("clock").textContent = new Date().toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"}); }
// Do not replace a button between pointer-down and click if selection changes.
for(const id of ["actions","widgets"])$(id).addEventListener("pointerdown",()=>{pointerPressed=true;pointerPressedAt=Date.now();pointerUntil=pointerPressedAt+900;});
window.addEventListener("focus",()=>{pointerUntil=0;poll();});
window.addEventListener("blur",()=>{
  pointerPressed=false;speakerDragging=false;pointerUntil=0;interactionEpoch++;
  // Revoke the visible selection and action strip synchronously. A pending
  // IPC read or native confirmation can defer the next poll.
  clearContext();render();
  if(!busy&&!micBusy&&!timerBusy)$("status").textContent="Refreshing context…";
  poll();
});
function showMic(value){
  microphoneDevice=value?.device_token||null;
  const muted=microphoneDevice&&typeof value.muted==="boolean"?value.muted:null;microphoneMuted=muted;
  $("microphone").textContent=muted===null?"Mic unavailable":muted?"Mic muted":"Mic on";
  $("microphone").disabled=muted===null;$("microphone").setAttribute("aria-pressed",String(muted===true));
}
$("microphone").addEventListener("click",async()=>{if(!ready||micBusy||!microphoneDevice||microphoneMuted===null)return;const expectedDevice=microphoneDevice,muted=!microphoneMuted;micBusy=true;interactionEpoch++;$("microphone").disabled=true;try{showMic(await invoke("microphone",{muted,expectedDevice}));}catch(e){showMic(null);$("status").textContent=String(e);}finally{interactionEpoch++;micBusy=false;$("microphone").disabled=!ready||$("microphone").textContent==="Mic unavailable";}});
function showTimer(s){
 callTimer=s&&typeof s.token==="string"&&(s.elapsed===null||Number.isSafeInteger(s.elapsed)&&s.elapsed>=0)?s:null;
 $("timer").disabled=!callTimer;
 $("timer").textContent=!callTimer?"Timer unavailable":callTimer.elapsed===null?"Start call timer":Math.floor(callTimer.elapsed/60)+":"+String(callTimer.elapsed%60).padStart(2,"0")+" · Stop";
}
$("timer").addEventListener("click",async()=>{
 if(!ready||timerBusy||!callTimer)return;
 const expectedToken=callTimer.token,running=callTimer.elapsed===null;
 timerBusy=true;interactionEpoch++;$("timer").disabled=true;
 try{showTimer(await invoke("timer_set",{running,expectedToken}));}
 catch(e){showTimer(null);$("status").textContent=String(e);}
 finally{interactionEpoch++;timerBusy=false;$("timer").disabled=!ready||!callTimer;}
});
window.addEventListener("pointerup",()=>{pointerPressed=false;pointerUntil=Date.now()+100;speakerDragging=false;});
window.addEventListener("pointercancel",()=>{pointerPressed=false;pointerUntil=0;speakerDragging=false;});
// Mouse wheels scroll horizontal tool strips without needing to drag the scrollbar.
// On vertical panels normal vertical scrolling remains intact.
for(const strip of [document.querySelector(".top"),document.querySelector(".action-strip")]){
  if(!strip)continue;
  strip.addEventListener("wheel",e=>{
    if(["left","right"].includes(profile.edge)||e.ctrlKey||Math.abs(e.deltaX)>=Math.abs(e.deltaY))return;
    if(strip.scrollWidth<=strip.clientWidth)return;
    const before=strip.scrollLeft;
    const multiplier=e.deltaMode===1?20:e.deltaMode===2?strip.clientWidth:1;
    strip.scrollLeft+=e.deltaY*multiplier;
    if(strip.scrollLeft!==before)e.preventDefault();
  },{passive:false});
}
render();clock();setInterval(clock,1000);poll();setInterval(poll,500);
