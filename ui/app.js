"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let profile={show_media:true,show_clipboard:true,show_context:true,edge:"bottom",theme:"dark",pinned_widgets:[],show_context_info:false,show_brand:false};
let configKey="",statusKey="",mediaKey="";
let targetToken=null;
let activeApp="";
let customActions=[],builtinActions=[],quickApps=[];let callControl=null;
let microphoneDevice=null,microphoneMuted=null;
let mediaTitle="";let mediaPlaying=null;let mediaSession=null,mediaUnknown=false;let metrics=null,countdown=null;let speaker=null;let speakerDragging=false;
let snapshot = {preview:null,kind:"empty"};
let busy = false;
let interactionEpoch=0,visibilityEpoch=0;
let polling = false,ready=false,suspended=false;
let noticeUntil=0;
function contextStatus(text){$("context-status").textContent=text;updateContextTitle();}
function updateContextTitle(){const chip=$("kind");chip.title=chip.hidden?"":[chip.textContent,$("context-status").textContent].filter(Boolean).join(" — ");}
function refreshIdentityLayout(){
 const visible=["brand","kind","preview","status"].some(id=>!$(id).hidden);
 document.body.dataset.identityVisible=String(visible);
}
function actionStatus(text){
 const node=$("status");node.textContent=text;node.title=text;node.hidden=!text;
 noticeUntil=text?Date.now()+(/error|fail|unavailable|retry|changed/i.test(text)?10000:4500):0;
 document.body.dataset.notice=String(Boolean(text));
 refreshIdentityLayout();
}
function labelControl(node,label,icon){node.textContent=label;node.title=label;node.setAttribute("aria-label",label);if(icon)node.dataset.icon=icon;}
function captureLabel(id,enabled){const node=$(id),icon=id==="capture"?"clipboard":"selection";labelControl(node,(enabled?"Pause ":"Resume ")+icon,icon+(enabled?"":"-off"));node.setAttribute("aria-pressed",String(!enabled));}
function sourceLabel(){labelControl($("source"),preferSelection?"Prefer selection":"Clipboard only");$("source").setAttribute("aria-pressed",String(preferSelection));}
const widgetIcons={"Desktop":"desktop","Custom actions":"custom","Images / PDF":"images","Clipboard history":"history","Windows history (Win+V)":"clipboard","Previous":"previous","Play":"play","Pause":"pause","Play / pause":"play-pause","Next":"next","Volume −":"volume-down","System volume −":"volume-down","Volume +":"volume-up","System volume +":"volume-up","Speaker mute":"speaker","Unmute speaker":"speaker-off","Toggle system mute":"speaker"};
const iconOnlyWidgets=new Set(["Previous","Play","Pause","Play / pause","Next","Volume −","Volume +","System volume −","System volume +","Speaker mute","Unmute speaker","Toggle system mute"]);
const builtinIcons=new Set(["copy","translate","ai","open_link","qr","shorten","git_hub","explorer","clipboard_files","copy_paths","images","clipboard_image","save_image","open_folder","reveal","open_document","terminal_here","transform","terminal"]);
function validMetrics(m){return m&&Number.isFinite(m.cpu)&&m.cpu>=0&&m.cpu<=100&&Number.isSafeInteger(m.memory_used)&&m.memory_used>=0&&Number.isSafeInteger(m.memory_total)&&m.memory_total>0&&m.memory_used<=m.memory_total?m:null;}
function validCountdown(c){return c&&(c.remaining===null||Number.isSafeInteger(c.remaining)&&c.remaining>=0)&&typeof c.expired==="boolean"&&(c.paused===undefined||typeof c.paused==="boolean")&&!(c.expired&&c.remaining!==null)&&!(c.paused&&!(c.remaining>0))?c:null;}
function validContext(ctx,stamp){
 const snapshot=ctx?.snapshot;
 const optionalString=v=>v===null||typeof v==="string"&&v.length>0;
 return typeof stamp==="string"&&stamp&&snapshot&&["empty","text","url","path","json"].includes(snapshot.kind)&&
  typeof snapshot.status==="string"&&typeof snapshot.has_files==="boolean"&&typeof snapshot.image_available==="boolean"&&["clipboard","selection"].includes(snapshot.source)&&
  (snapshot.sequence===null||Number.isInteger(snapshot.sequence)&&snapshot.sequence>0&&snapshot.sequence<=0xffffffff)&&
  (snapshot.source!=="selection"||snapshot.sequence===null)&&
  (snapshot.preview===null||typeof snapshot.preview==="string"&&Array.from(snapshot.preview).length<=101)&&
  typeof ctx.executable==="string"&&optionalString(ctx.target_token)&&optionalString(ctx.call_control)&&
  (ctx.call_control===null||ctx.target_token!==null&&ctx.executable.length>0)&&
  Array.isArray(ctx.actions)&&ctx.actions.length<=250&&ctx.actions.every(a=>typeof a?.name==="string"&&typeof a.key==="string"&&a.key)&&
  Array.isArray(ctx.builtins)&&ctx.builtins.every(a=>typeof a?.id==="string"&&typeof a.label==="string"&&typeof a.value==="string")&&
  Array.isArray(ctx.quick_apps)&&ctx.quick_apps.length<=30&&ctx.quick_apps.every(a=>typeof a?.name==="string"&&typeof a.id==="string"&&typeof a.review_token==="string"&&a.review_token);
}
const stateControls=["capture","selection","source","microphone","timer"];
for(const id of stateControls)$(id).disabled=true;
function unavailable(collapsed=false){
 const changed=suspended!==collapsed||ready;
 suspended=collapsed;
 for(const id of ["refresh","settings","quit"])$(id).disabled=collapsed;
 ready=false;for(const id of stateControls)$(id).disabled=true;
 labelControl($("capture"),"Clipboard unavailable");labelControl($("selection"),"Selection unavailable");
 labelControl($("source"),"Source unavailable");labelControl($("microphone"),"Mic unavailable","mic");labelControl($("timer"),"Timer unavailable","timer");
 for(const id of ["capture","selection","source","microphone","timer"])$(id).setAttribute("aria-pressed","false");
 $("capture").dataset.icon="clipboard";$("selection").dataset.icon="selection";$("timer").dataset.iconOnly="true";
 callTimer=null;microphoneDevice=null;microphoneMuted=null;mediaTitle="";mediaPlaying=null;mediaSession=null;mediaUnknown=false;speaker=null;mediaKey="";metrics=null;countdown=null;quickApps=[];
 clearContext();if(changed||!collapsed)render();
}
let capture = true;
let selection = true;
let preferSelection = true;
let signature = "";
let pointerUntil = 0;
let pointerPressed=false,pointerPressedAt=0,gestureEpoch=0;
function cancelGesture(){gestureEpoch++;pointerPressed=false;speakerDragging=false;pointerUntil=0;}
function pointerHeld(){if(pointerPressed&&Date.now()-pointerPressedAt>5000)cancelGesture();return pointerPressed||speakerDragging;}
let micBusy = false;
let timerBusy=false,callTimer=null;
function liveInteraction(epoch){return epoch===interactionEpoch&&!document.hidden&&!suspended;}
// Native dialogs and opening another app cause blur, not necessarily
// hiding. Keep a generic receipt for an already dispatched operation,
// without restoring the reviewed context or exposing paths after blur.
async function actionReceipt(work){
 const interaction=interactionEpoch,visibility=visibilityEpoch;
 const visible=()=>visibility===visibilityEpoch&&!document.hidden&&!suspended;
 try{
  const result=await work();
  if(typeof result!=="string"||!result)throw Error("Action result unavailable");
  if(visible())actionStatus(interaction===interactionEpoch?result:result==="Cancelled"?"Cancelled":result.startsWith("Saved: ")?"File saved":"Action completed");
 }catch(e){if(visible()&&interaction!==interactionEpoch)actionStatus("Action failed; refresh and retry");throw e;}
}
async function run(work) {
  if (busy||micBusy||timerBusy||document.hidden) return;
  busy = true;const epoch=++interactionEpoch;actionStatus("");
  try { await work(); } catch (e) { if(liveInteraction(epoch))actionStatus(String(e)); } finally { busy = false; }
}
let group="widgets",renderGeneration=0,expandedActions=false,toolsOpen=false,toolGroup="desktop";
const toolGroups={desktop:["desktop","custom","files","clipboard"],media:["media","call"],system:["metrics","countdown"]};
const PRIMARY_LIMIT=5;
const pinNames=new Set(["microphone","call_timer","playback","volume","countdown","metrics","desktop","clipboard","quick_apps"]);
function pinned(name){return Array.isArray(profile.pinned_widgets)&&profile.pinned_widgets.includes(name);}
function visibleControl(node){return Boolean(node&&!node.disabled&&!node.closest("[hidden]"));}
function arrangeRail(hasPins){
 const rail=$("action-strip");
 const ids=hasPins?["tool-tabs","controls","widgets","actions","empty"]:["tool-tabs","actions","widgets","controls","empty"];
 const ordered=ids.map($);
 if(ordered.every((node,i)=>rail.children[i]===node))return;
 const prior=document.activeElement;
 const restore=visibleControl(prior)&&rail.contains(prior);
 rail.append(...ordered);
 if(restore)prior.focus({preventScroll:true});
}
function widgetPin(node){const key=node.dataset.actionKey||"",role=node.dataset.role;return node.dataset.pin|| (role==="countdown"?"countdown":role==="metrics"?"metrics":key==="widgets:Desktop"?"desktop":key==="widgets:Clipboard history"||key==="widgets:Windows history (Win+V)"?"clipboard":key.startsWith("widgets:pin:")?"quick_apps":"");}
// Rank only actions already authorized by the native context.
function rankedActions(items,context){
 const kind=context.kind,hasFiles=context.has_files===true;
 const order=hasFiles||kind==="path"?["explorer","clipboard_files","open_document","open_folder","reveal","copy_paths","images","terminal_here"]:context.image_available?["clipboard_image","save_image","images","copy"]:kind==="url"?["open_link","copy","shorten","qr","git_hub"]:kind==="json"?["transform:json","transform:json_validate","copy","ai","translate"]:kind==="text"?["copy","translate","transform:trim","transform:single_line","ai"]:["explorer","clipboard_files","clipboard_image","save_image"];
 const rank=a=>{const specific=order.indexOf(a.id+":"+a.value),general=order.indexOf(a.id);return specific>=0?specific:general>=0?general:order.length+1;};
 const sorted=items.slice().sort((a,b)=>rank(a)-rank(b));
 const first=[],rest=[],seen=new Set();
 for(const a of sorted){const family=a.id==="transform"?a.id+":"+a.value:a.id;if(seen.has(family))rest.push(a);else{seen.add(family);first.push(a);}}
 return first.concat(rest);
}
function disclose(){
 const actions=[...$("actions").children],count=actions.length;
 $("actions").hidden=toolsOpen||suspended;
 const widgets=[...$("widgets").children];
 const live=widgets.filter(node=>{
  const role=node.dataset.role,key=node.dataset.actionKey||"";
  return role==="call"&&callControl&&key==="widgets:"+callControl||role==="media"&&mediaSession&&!mediaUnknown&&["widgets:Play","widgets:Pause","widgets:Next"].includes(key);
 });
 const idle=count===0?widgets.filter(node=>["widgets:Desktop","widgets:Clipboard history"].includes(node.dataset.actionKey)||node.dataset.actionKey?.startsWith("widgets:pin:")||node.dataset.role==="countdown"):[];
 const pinnedNodes=ready&&!suspended?widgets.filter(node=>pinned(widgetPin(node))):[];
 const suggestions=ready&&!suspended?(live.length?live:idle).filter(node=>!pinnedNodes.includes(node)).slice(0,2):[];
 const limit=PRIMARY_LIMIT-suggestions.length;
 for(let i=0;i<count;i++){actions[i].hidden=!expandedActions&&i>=limit;actions[i].dataset.primary=String(i===0);}
 for(const node of widgets){
   node.hidden=suspended||(!pinnedNodes.includes(node)&&(toolsOpen?!toolGroups[toolGroup].includes(node.dataset.role):!suggestions.includes(node)));
   node.dataset.pinned=String(pinnedNodes.includes(node));
 }
 $("widgets").hidden=!widgets.some(n=>!n.hidden);
 for(const id of ["refresh","capture","selection","source","microphone","timer","quit"]){
   const call=id==="microphone"||id==="timer";
   const enabled=!call||profile.show_call!==false;
   const pin=call&&ready&&pinned(id==="microphone"?"microphone":"call_timer");
   $(id).hidden=suspended||!enabled||(!pin&&(toolsOpen?toolGroup!=="system"&&!(call&&toolGroup==="media"):true));
 }
 $("controls").hidden=suspended||!["refresh","capture","selection","source","microphone","timer","quit"].some(id=>!$(id).hidden);
 const hasPins=pinnedNodes.length>0||(!$("microphone").hidden&&pinned("microphone"))||(!$("timer").hidden&&pinned("call_timer"));
 document.body.dataset.hasPins=String(hasPins);
 arrangeRail(hasPins);
 $("tool-tabs").hidden=!toolsOpen||suspended;
 for(const key of Object.keys(toolGroups))$("tool-"+key).setAttribute("aria-pressed",String(key===toolGroup));
 const blank=$("controls").hidden&&$("widgets").hidden&&(toolsOpen||count===0);
 $("empty").textContent=toolsOpen?"No enabled tools in this group":"Ready for your next action";
 $("empty").hidden=!blank||suspended;
 $("more").hidden=toolsOpen||count<=limit||suspended;
 labelControl($("more"),expandedActions?"Less":"More"+(count>limit?" · "+(count-limit):""),"more");
 $("more").setAttribute("aria-expanded",String(expandedActions));
 labelControl($("tools"),toolsOpen?"Actions":"Tools",toolsOpen?"source":"grid");
 $("tools").setAttribute("aria-expanded",String(toolsOpen));
 $("tools").disabled=suspended;
}
function resetDisclosure(){expandedActions=false;toolsOpen=profile.context_first===false;toolGroup="desktop";}
for(const key of Object.keys(toolGroups))$("tool-"+key).addEventListener("click",()=>{if(!toolsOpen||suspended||document.hidden||busy||micBusy||timerBusy)return;toolGroup=key;disclose();const strip=document.querySelector(".action-strip");if(strip)strip.scrollLeft=0;});
$("more").addEventListener("click",()=>{if(suspended||document.hidden||busy)return;expandedActions=!expandedActions;disclose();if(!expandedActions){const strip=document.querySelector(".action-strip");if(strip)strip.scrollLeft=0;}});
$("tools").addEventListener("click",()=>{if(suspended||document.hidden||busy||micBusy||timerBusy)return;toolsOpen=!toolsOpen;if(toolsOpen&&mediaSession&&profile.show_media)toolGroup="media";disclose();const strip=document.querySelector(".action-strip");if(strip)strip.scrollLeft=0;});
document.addEventListener("keydown",event=>{if(event.key==="Escape"&&(expandedActions||toolsOpen)){expandedActions=false;toolsOpen=false;disclose();$("tools").focus();}});
function clearContext(){resetDisclosure();snapshot={preview:null,kind:"empty",status:"refreshing"};customActions=[];builtinActions=[];targetToken=null;callControl=null;activeApp="";signature="";statusKey="";$("context-status").textContent="";}
function button(name, fn, identity=name, pin="") {
  const b = document.createElement("button");
  b.type="button";b.dataset.actionKey=group+":"+identity;if(pin)b.dataset.pin=pin;
  const family=identity.split(":")[0];
  labelControl(b,name,group==="actions"?(builtinIcons.has(family)?family:"custom"):(widgetIcons[name]||(name===callControl?"phone":"app")));
  if(group==="widgets"&&iconOnlyWidgets.has(name))b.dataset.iconOnly="true";
  if(pin==="playback"&&["Play","Pause","Play / pause"].includes(name))b.dataset.focusKey="widgets:playback-toggle";
 if(name==="Speaker mute"||name==="Unmute speaker")b.setAttribute("aria-pressed",String(name==="Unmute speaker"));
  const expected=group==="actions"?signature:null,generation=renderGeneration;
  b.addEventListener("click", () => {
    if(!visibleControl(b)||generation!==renderGeneration||suspended||document.hidden)return;
    return run(async()=>{
    if(generation!==renderGeneration||suspended||document.hidden)throw Error("Panel is not interactive; reveal it and retry");
    let baseline=null;
    if(expected!==null){
      try{
        if(expected!==signature||document.hidden)throw Error("Context changed; refresh and retry");
        baseline=await invoke("validate_panel_context",{expected});
        // The native reply may have been queued before a blur invalidated
        // the UI. Never dispatch a captured closure after that invalidation.
        if(generation!==renderGeneration||expected!==signature||document.hidden)throw Error("Context changed; refresh and retry");
      }catch(e){if(generation===renderGeneration&&!document.hidden){clearContext();render();}throw e;}
    }
    await fn(baseline);
    });
  }); $(group).append(b);
}
function validMedia(m){
 return m&&["title","artist","app"].every(k=>typeof m[k]==="string"&&m[k].length<=1024)&&["playing","can_play","can_pause","can_toggle","can_next","can_previous"].every(k=>typeof m[k]==="boolean")?m:null;
}
function validSpeaker(s){return s&&typeof s.device_token==="string"&&s.device_token.length>0&&Number.isInteger(s.volume)&&s.volume>=0&&s.volume<=100&&typeof s.muted==="boolean"?s:null;}
function renderVolume(){
    const reviewedSpeaker=speaker,generation=renderGeneration;
    async function changeVolume(volume,muted,delta=null){
      const epoch=interactionEpoch;
      try{const value=await invoke("speaker_volume",{volume,muted,delta,expectedDevice:reviewedSpeaker.device_token});if(liveInteraction(epoch)){speaker=validSpeaker(value);if(!speaker||speaker.device_token!==reviewedSpeaker.device_token){speaker=null;throw Error("Speaker endpoint changed or response unavailable; refresh before retrying");}}}
      catch(e){if(liveInteraction(epoch))speaker=null;throw e;}
      finally{mediaKey="";if(liveInteraction(epoch))render();}
    }
    if(reviewedSpeaker?.device_token){
      button("Volume −",()=>changeVolume(null,null,-5),"Volume −","volume");
      button("Volume +",()=>changeVolume(null,null,5),"Volume +","volume");
    }else{
      button("System volume −",()=>invoke("media_key",{action:"volume_down"}),"System volume −","volume");
      button("System volume +",()=>invoke("media_key",{action:"volume_up"}),"System volume +","volume");
    }
    if(reviewedSpeaker?.device_token){
      const label=document.createElement("label"),value=document.createElement("span"),range=document.createElement("input");
      label.className="volume-control";label.dataset.pin="volume";value.textContent=speaker.volume+"%";
      range.type="range";range.min="0";range.max="100";range.value=String(speaker.volume);range.dataset.actionKey="widgets:volume";range.setAttribute("aria-label","Speaker volume");
      let cancelled=false,gesture=gestureEpoch;
      range.addEventListener("pointerdown",()=>{if(generation!==renderGeneration||suspended||document.hidden)return;speakerDragging=true;cancelled=false;gesture=gestureEpoch;pointerPressed=true;pointerPressedAt=Date.now();});
      range.addEventListener("keydown",event=>{if(["ArrowLeft","ArrowRight","ArrowUp","ArrowDown","Home","End","PageUp","PageDown"].includes(event.key)){cancelled=false;gesture=gestureEpoch;}});
      range.addEventListener("input",()=>{value.textContent=range.value+"%";});
      range.addEventListener("change",()=>{speakerDragging=false;if(!visibleControl(range)||generation!==renderGeneration)return;return run(async()=>{
        if(cancelled||gesture!==gestureEpoch||generation!==renderGeneration||suspended||document.hidden)throw Error("Speaker control changed; refresh before retrying");
        const requested=Number(range.value);if(!range.value||!Number.isInteger(requested)||requested<0||requested>100){render();throw Error("Volume must be a whole percentage from 0 to 100");}
        await changeVolume(requested,null);
      });});
      range.addEventListener("pointerup",()=>{speakerDragging=false;});range.addEventListener("pointercancel",()=>{speakerDragging=false;cancelled=true;value.textContent=reviewedSpeaker.volume+"%";range.value=String(reviewedSpeaker.volume);});
      label.append(value,range);$("widgets").append(label);
    }
    button(reviewedSpeaker?.device_token?reviewedSpeaker.muted?"Unmute speaker":"Speaker mute":"Toggle system mute",async()=>{if(reviewedSpeaker?.device_token){await changeVolume(null,!reviewedSpeaker.muted);}else await invoke("media_key",{action:"mute"});},undefined,"volume");
}
function render() {
  renderGeneration++;
  $("brand").hidden=profile.show_brand!==true;
  $("kind").hidden=profile.show_context_info!==true||!profile.show_context||!ready||!signature||suspended;
  const type=snapshot.has_files?"Files":snapshot.image_available?"Image":({empty:"Ready",text:"Text",url:"Link",path:"Path",json:"JSON"}[snapshot.kind]||"Ready");
  $("kind").textContent=$("kind").hidden?"":(snapshot.source==="selection"?"Selection":"Clipboard")+" · "+type+(activeApp?" · "+activeApp.replace(/\.exe$/i,""):"");
  $("kind").dataset.source=snapshot.source==="selection"?"selection":"clipboard";
  updateContextTitle();
  const preview=$("preview");const detail=typeof snapshot.preview==="string"?snapshot.preview:"";
  preview.hidden=!profile.show_context||!profile.show_preview||!detail;preview.textContent=preview.hidden?"":detail;preview.title=preview.textContent;
  refreshIdentityLayout();
  const prior=document.activeElement;const focusKey=prior?.dataset?.focusKey||prior?.dataset?.actionKey;const strip=document.querySelector(".action-strip");const offset=strip?.scrollLeft||0;const top=document.querySelector(".top"),main=document.querySelector("main");const topOffset=top?.scrollLeft||0,vertical=main?.scrollTop||0;
  $("actions").replaceChildren();$("widgets").replaceChildren();group="widgets";
  if(suspended){disclose();return;}
  const widgets={
    desktop:()=>{if(profile.show_desktop!==false)button("Desktop",()=>invoke("show_desktop"));if(profile.show_quick_apps)for(const item of quickApps)button(item.name,()=>invoke("quick_launch",{id:item.id,expectedPin:item.review_token}),"pin:"+item.id);},
    custom:()=>button("Custom actions",()=>invoke("show_actions")),
    files:()=>{if(profile.show_files!==false)button("Images / PDF",()=>invoke("show_files"));},
    call:()=>{if(profile.show_call!==false&&callControl){const executable=activeApp,targetTokenAtRender=targetToken;button(callControl,()=>actionReceipt(async()=>{const sent=await invoke("end_call",{executable,targetToken:targetTokenAtRender});if(typeof sent!=="boolean")throw Error("Call control outcome unavailable");return sent?"Shortcut sent to "+executable:"Cancelled";}));}if(ready&&profile.show_call===true&&!profile.show_media)renderVolume();},
    clipboard:()=>{if(profile.show_clipboard)button("Clipboard history",()=>invoke("show_history"));if(profile.show_windows_history)button("Windows history (Win+V)",()=>invoke("system_history"));},
    media:()=>{if(ready&&profile.show_media){
      if(mediaTitle){const span=document.createElement("span");span.className="media-title";span.dataset.pin="playback";span.textContent=mediaTitle;span.title=mediaTitle;$("widgets").append(span);}
      const expectedApp=mediaSession?.app||null;
      if(mediaUnknown||mediaSession&&!expectedApp){const note=document.createElement("span");note.textContent="Media controls unavailable";note.dataset.pin="playback";$("widgets").append(note);}
      const playbackAction=mediaSession?(mediaPlaying?"pause":"play"):"play_pause";
      const playbackAllowed=mediaSession?((mediaPlaying?mediaSession.can_pause:mediaSession.can_play)===true||mediaSession.can_toggle===true):true;
      for(const [label,action,allowed] of [["Previous","previous",mediaSession?.can_previous],[mediaSession?(mediaPlaying?"Pause":"Play"):"Play / pause",playbackAction,playbackAllowed],["Next","next",mediaSession?.can_next]]){
        if(!mediaUnknown&&(!mediaSession||(expectedApp&&allowed===true)))button(label,()=>invoke("media_key",{action,expectedApp}),label,"playback");
      }
      renderVolume();
    }},
    metrics:()=>{if(profile.show_metrics&&metrics){const node=document.createElement("span");node.className="system-widget";node.dataset.widget="metrics";node.textContent=metricLabel(metrics);$("widgets").append(node);}},
    countdown:()=>{if(profile.show_countdown&&countdown){const node=document.createElement("button");node.type="button";node.className="system-widget";node.dataset.widget="countdown";node.dataset.icon="timer";node.dataset.actionKey="widgets:countdown";node.textContent=countdownLabel(countdown);const generation=renderGeneration;node.addEventListener("click",()=>{if(!visibleControl(node)||generation!==renderGeneration||suspended||document.hidden)return;return run(()=>invoke("show_desktop"));});$("widgets").append(node);}}
  };
  for(const key of profile.widget_order||["desktop","custom","files","call","clipboard","media","metrics","countdown"]){
    const container=$("widgets"),before=container.children.length;
    widgets[key]?.();
    for(const node of [...container.children].slice(before))node.dataset.role=key;
  }
  if(profile.pinned_widgets?.length){
    const container=$("widgets"),children=[...container.children];
    container.replaceChildren(...children.filter(node=>pinned(widgetPin(node))),...children.filter(node=>!pinned(widgetPin(node))));
  }
  group="actions";
  if (!profile.show_context) {disclose();restoreFocus(focusKey,strip,offset,top,topOffset,main,vertical);return;}
  const expectedSequence=snapshot.sequence??null,sourceAtRender=snapshot.source,expectedContext=signature;
  const outputVersion=baseline=>baseline&&Number.isInteger(baseline.sequence)&&baseline.sequence>0&&typeof baseline.owner==="string"&&(sourceAtRender!=="clipboard"||baseline.sequence===expectedSequence)?baseline:null;
  const customButton=a=>button(a.name,baseline=>actionReceipt(()=>invoke("run_action",{key:a.key,expectedContext,expectedVersion:outputVersion(baseline)})),a.key);
  for(const a of customActions.slice(0,1))customButton(a);
  for(const a of rankedActions(builtinActions,snapshot)){
    button(a.label,baseline=>actionReceipt(()=>invoke("run_builtin",{id:a.id,value:a.value,expectedContext,expectedVersion:outputVersion(baseline)})),a.id+":"+a.value);
  }
  for(const a of customActions.slice(1))customButton(a);
  disclose();
  restoreFocus(focusKey,strip,offset,top,topOffset,main,vertical);
}
function metricLabel(m){const gib=n=>(n/1073741824).toFixed(1);return "CPU "+m.cpu.toFixed(0)+"% · RAM "+gib(m.memory_used)+"/"+gib(m.memory_total)+" GiB";}
function countdownLabel(c){return c.remaining===null?(c.expired?"Time is up!":"Countdown"):Math.floor(c.remaining/60)+":"+String(c.remaining%60).padStart(2,"0")+(c.paused?" · Paused":"");}
function updateWidgets(){
 for(const n of $("widgets").children){
  if(n.dataset.widget==="metrics"&&metrics)n.textContent=metricLabel(metrics);
  if(n.dataset.widget==="countdown"&&countdown)n.textContent=countdownLabel(countdown);
 }
}
function restoreFocus(key,strip,offset,top,topOffset,main,vertical){
 if(strip)strip.scrollLeft=offset;
 if(top)top.scrollLeft=topOffset;
 if(main)main.scrollTop=vertical;
 if(!key||suspended||document.hidden)return;
 const control=[...document.querySelectorAll("[data-action-key]")].find(node=>(node.dataset.focusKey||node.dataset.actionKey)===key&&visibleControl(node));
 if(control)control.focus({preventScroll:true});
 else if(visibleControl($("tools")))$("tools").focus({preventScroll:true});
}
function applyProfile(p){
  const key=JSON.stringify(p);if(key===configKey)return false;
  const previous=profile.context_first;configKey=key;profile=p;if(previous!==p.context_first)resetDisclosure();document.body.dataset.theme=p.theme;
  document.body.dataset.accent=p.accent||"blue";document.body.dataset.density=p.density||"comfortable";
  document.body.dataset.surface=p.surface||"glass";document.body.dataset.edge=p.edge;
  document.body.dataset.contextFirst=String(p.context_first!==false);
  $("clock").hidden=p.show_clock===false;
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
      unavailable(true);contextStatus("Panel collapsed or unavailable");actionStatus("");for(const id of ["refresh","settings","quit"])$(id).disabled=true;return;
    }
    if(data.interactive!==true||!data.profile||!Array.isArray(data.profile.pinned_widgets)||new Set(data.profile.pinned_widgets).size!==data.profile.pinned_widgets.length||data.profile.pinned_widgets.some(k=>!pinNames.has(k))||typeof data.profile.show_context_info!=="boolean"||typeof data.profile.show_brand!=="boolean"||!["bottom","top","left","right"].includes(data.profile.edge)||!["dark","light"].includes(data.profile.theme)||typeof data.clipboard_enabled!=="boolean"||typeof data.selection_enabled!=="boolean"||(data.context===null?!signature||data.context_stamp!==signature:!validContext(data.context,data.context_stamp)))throw Error("Invalid panel snapshot");
    let redraw=!ready||suspended;suspended=false;ready=true;redraw=applyProfile(data.profile)||redraw;
    for(const id of ["capture","selection","source","refresh","settings","quit"])$(id).disabled=false;
     if(data.context){
      const ctx=data.context;if(signature!==data.context_stamp)expandedActions=false;signature=data.context_stamp;snapshot=ctx.snapshot;activeApp=ctx.executable;
      targetToken=ctx.target_token;customActions=ctx.actions;builtinActions=ctx.builtins;callControl=ctx.call_control;quickApps=ctx.quick_apps||[];
      redraw=true;
    }
    preferSelection=data.prefer_selection!==false;sourceLabel();
    capture=data.clipboard_enabled;captureLabel("capture",capture);
    selection=data.selection_enabled;captureLabel("selection",selection);
    const rawMedia=data.media?.media,media=data.media?.media_available===true?validMedia(rawMedia):null, nextSpeaker=validSpeaker(data.media?.speaker);
    const unknown=data.media?.media_available!==true||rawMedia!==null&&media===null;
    const nextMediaKey=JSON.stringify([media,nextSpeaker,unknown]);
    if(mediaKey!==nextMediaKey){
      mediaKey=nextMediaKey;mediaTitle=media?[media.title,media.artist].filter(Boolean).join(" — "):"";
      mediaPlaying=media?media.playing:null;mediaSession=media;mediaUnknown=unknown;speaker=nextSpeaker;redraw=true;
    }
    if(!micBusy)showMic(data.media?.microphone??null);
    if(!timerBusy)showTimer(data.call_timer??null);
    const nextMetrics=validMetrics(data.metrics),nextCountdown=validCountdown(data.countdown);
    if(Boolean(metrics)!==Boolean(nextMetrics)||Boolean(countdown)!==Boolean(nextCountdown))redraw=true;
    metrics=nextMetrics;countdown=nextCountdown;
    if(redraw)render();else updateWidgets();
    const nextStatus=JSON.stringify([signature,data.history_enabled,data.selection_status]);
    if(nextStatus!==statusKey){
      statusKey=nextStatus;
      let status=snapshot.status==="ready"?(snapshot.source==="selection"?"Selected text · local only":"Current clipboard · local only · "+(data.history_enabled?"history enabled":"history disabled")):(snapshot.status||"waiting");
      if(preferSelection&&snapshot.source!=="selection"&&/timed out|unavailable/.test(data.selection_status||""))status+=" · "+data.selection_status;
      contextStatus(status);
    }
  }catch(e){if(epoch===interactionEpoch&&!document.hidden){unavailable();contextStatus("Panel unavailable");actionStatus(String(e));}}
  finally{polling=false;}
}
$("refresh").addEventListener("click", () => run(async()=>{if(suspended||!visibleControl($("refresh")))return;clearContext();render();await invoke("refresh_context");}));
$("capture").addEventListener("click", () => run(async () => {
  if(!ready||!visibleControl($("capture")))return;const next=!capture,epoch=interactionEpoch;await invoke("set_clipboard_enabled",{enabled:next});if(!liveInteraction(epoch))return;capture=next;captureLabel("capture",capture);
  clearContext();render();
}));
$("selection").addEventListener("click", () => run(async () => {
  if(!ready||!visibleControl($("selection")))return;const next=!selection,epoch=interactionEpoch;await invoke("set_selection_enabled",{enabled:next});if(!liveInteraction(epoch))return;selection=next;captureLabel("selection",selection);
  clearContext();render();
}));
$("source").addEventListener("click",()=>run(async()=>{
  if(!ready||!visibleControl($("source")))return;const epoch=interactionEpoch;await invoke("set_panel_source",{preferSelection:!preferSelection});if(!liveInteraction(epoch))return;signature="";
  preferSelection=!preferSelection;sourceLabel();
  clearContext();render();
}));
$("settings").addEventListener("click",()=>run(()=>{if(!suspended)return invoke("show_settings");}));
$("quit").addEventListener("click", () => run(() => {if(!suspended&&visibleControl($("quit")))return invoke("quit");}));
function expireNotice(now=Date.now()){if(noticeUntil&&now>=noticeUntil)actionStatus("");}
function clock(){ $("clock").textContent = new Date().toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"});expireNotice(); }
// Do not replace a button between pointer-down and click if selection changes.
for(const id of ["actions","widgets","controls","tool-tabs"])$(id).addEventListener("pointerdown",()=>{pointerPressed=true;pointerPressedAt=Date.now();pointerUntil=pointerPressedAt+900;});
window.addEventListener("focus",()=>{pointerUntil=0;poll();});
window.addEventListener("blur",()=>{
  cancelGesture();interactionEpoch++;
  // Revoke the visible selection and action strip synchronously. A pending
  // IPC read or native confirmation can defer the next poll.
  clearContext();render();
  contextStatus("Refreshing context…");if(!busy&&!micBusy&&!timerBusy)actionStatus("");
  poll();
});
document.addEventListener("visibilitychange",()=>{
  cancelGesture();interactionEpoch++;visibilityEpoch++;
  if(document.hidden){unavailable(true);contextStatus("Panel hidden");actionStatus("Panel hidden");return;}
  actionStatus("");poll();
});
function showMic(value){
  microphoneDevice=typeof value?.device_token==="string"&&value.device_token.length>0?value.device_token:null;
  const muted=microphoneDevice&&typeof value.muted==="boolean"?value.muted:null;microphoneMuted=muted;
  labelControl($("microphone"),muted===null?"Mic unavailable":muted?"Mic muted":"Mic on",muted===true?"mic-off":"mic");
  $("microphone").disabled=muted===null;$("microphone").setAttribute("aria-pressed",String(muted===true));
}
$("microphone").addEventListener("click",async()=>{
 if(!ready||suspended||busy||micBusy||timerBusy||document.hidden||!visibleControl($("microphone"))||!microphoneDevice||microphoneMuted===null)return;
 const expectedDevice=microphoneDevice,muted=!microphoneMuted;micBusy=true;const epoch=++interactionEpoch;$("microphone").disabled=true;
 try{const value=await invoke("microphone",{muted,expectedDevice});if(liveInteraction(epoch)){if(value?.device_token!==expectedDevice||typeof value.muted!=="boolean")throw Error("Microphone endpoint changed or response unavailable; refresh before retrying");showMic(value);}}
 catch(e){if(liveInteraction(epoch)){showMic(null);actionStatus(String(e));}}
 finally{const live=liveInteraction(epoch);interactionEpoch++;micBusy=false;$("microphone").disabled=!live||!ready||$("microphone").textContent==="Mic unavailable";}
});
function showTimer(s){
 callTimer=s&&typeof s.token==="string"&&s.token&&(s.elapsed===null||Number.isSafeInteger(s.elapsed)&&s.elapsed>=0)?s:null;
 $("timer").disabled=!callTimer;
 labelControl($("timer"),!callTimer?"Timer unavailable":callTimer.elapsed===null?"Start call timer":Math.floor(callTimer.elapsed/60)+":"+String(callTimer.elapsed%60).padStart(2,"0")+" · Stop","timer");
 $("timer").dataset.iconOnly=String(!callTimer||callTimer.elapsed===null);$("timer").setAttribute("aria-pressed",String(Boolean(callTimer&&callTimer.elapsed!==null)));
}
$("timer").addEventListener("click",async()=>{
 if(!ready||suspended||busy||micBusy||timerBusy||document.hidden||!visibleControl($("timer"))||!callTimer)return;
 const expectedToken=callTimer.token,running=callTimer.elapsed===null;
 timerBusy=true;const epoch=++interactionEpoch;$("timer").disabled=true;
 try{const value=await invoke("timer_set",{running,expectedToken});if(liveInteraction(epoch))showTimer(value);}
 catch(e){if(liveInteraction(epoch)){showTimer(null);actionStatus(String(e));}}
 finally{const live=liveInteraction(epoch);interactionEpoch++;timerBusy=false;$("timer").disabled=!live||!ready||!callTimer;}
});
window.addEventListener("pointerup",()=>{pointerPressed=false;pointerUntil=Date.now()+100;speakerDragging=false;});
window.addEventListener("pointercancel",cancelGesture);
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
actionStatus("");render();clock();setInterval(clock,1000);poll();setInterval(poll,500);
