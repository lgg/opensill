"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let profile={show_media:true,show_clipboard:true,show_context:true,edge:"bottom",theme:"dark"};
let targetLanguage="ru";
let configKey="";
let activeApp="";
let customActions=[];let callControl=null;
let mediaTitle="";let mediaPolling=false;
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
  if(profile.show_desktop!==false)button("Desktop",()=>invoke("show_desktop"));
  button("Custom actions",()=>invoke("show_actions"));
  if(profile.show_files!==false)button("Images / PDF",()=>invoke("show_files"));
  if(profile.show_context&&activeApp.toLowerCase()==="explorer.exe")button("Explorer selection…",()=>invoke("explorer_paths"));
  if(profile.show_call!==false&&callControl){const executable=activeApp;button(callControl,async()=>{$("status").textContent=await invoke("end_call",{executable})?"Shortcut sent to "+executable:"Cancelled";});}
  if(profile.show_clipboard){
  button("Clipboard history", () => invoke("show_history"));
  button("Windows history (Win+V)", () => invoke("system_history"));
  }
  if(profile.show_media){
  if(mediaTitle){const span=document.createElement("span");span.textContent=mediaTitle;span.title=mediaTitle;$("widgets").append(span);}
  button("Previous", () => invoke("media_key",{action:"previous"}));
  button("Play / pause", () => invoke("media_key",{action:"play_pause"}));
  button("Next", () => invoke("media_key",{action:"next"}));
  button("Volume −", () => invoke("media_key",{action:"volume_down"}));
  button("Volume +", () => invoke("media_key",{action:"volume_up"}));
  button("Speaker mute", () => invoke("media_key",{action:"mute"}));
  }
  group="actions";
  if (!profile.show_context) {restoreFocus(focusKey,strip,offset);return;}
  for(const a of customActions){const text=snapshot.text,executable=activeApp;button(a.name,()=>invoke("run_action",{key:a.key,text,executable}));}
  if(snapshot.files?.length){
    const paths=snapshot.files;
    button("Copied files…",()=>invoke("clipboard_paths"));
    button("Copy file paths",()=>invoke("copy_text",{text:paths.join("\n")}));
    if(paths.every(p=>/\.(png|jpe?g|webp|bmp|gif|tiff?)$/i.test(p)))button("Process copied images",()=>invoke("context_images",{paths}));
  }
  if(snapshot.image_available){button("Process clipboard image",()=>invoke("clipboard_image_tools"));button("Save clipboard image",async()=>{const file=await invoke("save_clipboard_image");$("status").textContent=file?"Saved: "+file:"Cancelled";});}
  if (snapshot.kind === "empty") {restoreFocus(focusKey,strip,offset);return;}
  const text = snapshot.text;
  button("AI actions…",()=>invoke("show_ai",{text}));
  button("Copy", async () => { await invoke("copy_text", {text}); $("status").textContent = "Copied"; });
  button("Translate → "+targetLanguage.toUpperCase()+" (Google)", async () => { await invoke("translate", {text,target:targetLanguage}); $("status").textContent = "Opened Google Translate"; });
  button("Translate → EN (Google)", async () => { await invoke("translate", {text,target:"en"}); $("status").textContent = "Opened Google Translate"; });
  if (snapshot.kind === "url") {
    button("Open URL", () => invoke("open_link", {text}));
    button("QR code", () => invoke("show_qr",{text}));
    button("Shorten (is.gd)…",async()=>{const result=await invoke("shorten_url",{text});await invoke("copy_text",{text:result});$("status").textContent="Short URL copied";});
    try {
      const u = new URL(text.trim());
      const segments = u.pathname.split("/").filter(Boolean);
      if (u.hostname === "github.com" && segments.length >= 2 && segments.slice(0,2).every(s=>/^[\w.-]+$/.test(s))) {
        const base = "https://github.com/"+segments.slice(0,2).join("/");
        for(const [name,path] of [["Issues","issues"],["Pull requests","pulls"],["Releases","releases"]])
          button(name,()=>invoke("open_link",{text:base+"/"+path}));
      }
    } catch (_) {}
  }
  if (snapshot.kind === "path"){
    const path=text.trim().replace(/^"(.*)"$/,"$1");
    button("Open folder",()=>invoke("open_folder",{text:path}));
    button("Reveal path",()=>invoke("reveal_path",{text:path}));
    if(/\.(txt|md|log|json|csv|pdf|png|jpe?g|webp|bmp|gif|tiff?|mp3|wav|flac|mp4|mkv|docx|xlsx|pptx)$/i.test(path))button("Open document…",()=>invoke("open_document",{text:path}));
    button("Terminal here",()=>invoke("terminal_here",{text:path}));
    if(/\.(png|jpe?g|webp|bmp|gif|tiff?)$/i.test(path))button("Process image",()=>invoke("context_images",{paths:[path]}));
  }
  if (snapshot.kind === "json") button("Format JSON", () => change("json",text));
  button("Base64 encode", () => change("base64_encode",text));
  button("Base64 decode", () => change("base64_decode",text));
  button("URL encode",()=>change("url_encode",text));
  button("URL decode",()=>change("url_decode",text));
  button("SHA-256",()=>change("sha256",text));
  if (snapshot.kind === "text" && text.length <= 500) button("Run in PowerShell…", async () => { const ran=await invoke("confirm_terminal",{text}); $("status").textContent=ran?"PowerShell launched":"Cancelled"; });
  restoreFocus(focusKey,strip,offset);
}
function restoreFocus(key,strip,offset){if(strip)strip.scrollLeft=offset;if(key){const button=[...document.querySelectorAll("button[data-action-key]")].find(b=>b.dataset.actionKey===key);if(button)button.focus({preventScroll:true});}}
async function change(action,text) {
  const result = await invoke("transform_text",{action,text});
  await invoke("copy_text",{text:result});
  $("status").textContent = "Result copied to clipboard";
}
async function poll() {
  if (polling || busy || Date.now() < pointerUntil || document.hidden) return;
  polling = true;
  try {
    const data=await invoke("panel_context",{preferSelection});
    const {snapshot:next,clipboard_enabled:enabled,selection_enabled:selectionEnabled,executable,actions,call_control:control,history_enabled:historyEnabled}=data;
    if (busy || Date.now() < pointerUntil) return;
    capture = enabled;
    $("capture").textContent = capture ? "Pause clipboard" : "Resume clipboard";
    selection = selectionEnabled;
    $("selection").textContent = selection ? "Pause selection" : "Resume selection";
    const key = JSON.stringify([next,executable,actions,control,historyEnabled]);
    if (key !== signature) {
      signature = key;
      snapshot = next; activeApp=executable;customActions=actions;callControl=control; render();
      $("status").textContent = next.status === "ready" ? (next.source === "selection" ? "Selected text · local only" : "Current clipboard · local only · "+(historyEnabled?"history enabled":"history disabled")) : next.status;
    }
  } catch (e) { $("status").textContent = String(e); }
  finally { polling = false; }
}
$("refresh").addEventListener("click", () => run(() => invoke("refresh_context")));
$("capture").addEventListener("click", () => run(async () => {
  await invoke("set_clipboard_enabled",{enabled:!capture});
  snapshot = {text:"",kind:"empty"}; customActions=[]; signature = ""; render();
}));
$("selection").addEventListener("click", () => run(async () => {
  await invoke("set_selection_enabled",{enabled:!selection});
  snapshot = {text:"",kind:"empty"}; customActions=[]; signature = ""; render();
}));
$("source").addEventListener("click", () => {
  preferSelection = !preferSelection; signature = "";
  $("source").textContent = preferSelection ? "Prefer selection" : "Clipboard only";
  poll();
});
$("settings").addEventListener("click",()=>run(()=>invoke("show_settings")));
async function loadConfig(){try{const [p,t]=await invoke("panel_config");const key=JSON.stringify([p,t]);if(key===configKey||busy||Date.now()<pointerUntil)return;configKey=key;profile=p;targetLanguage=t;document.body.dataset.theme=p.theme;document.body.dataset.edge=p.edge;document.body.dataset.contextFirst=String(p.context_first!==false);$("microphone").hidden=$("timer").hidden=p.show_call===false;$("clock").hidden=p.show_clock===false;render();}catch(e){$("status").textContent=String(e);}}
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
async function pollMedia(){if(mediaPolling||busy||!profile.show_media)return;mediaPolling=true;try{const v=await invoke("media_info");const title=[v.title,v.artist].filter(Boolean).join(" — ");if(title!==mediaTitle&&Date.now()>=pointerUntil){mediaTitle=title;render();}}catch(_){if(mediaTitle&&Date.now()>=pointerUntil){mediaTitle="";render();}}finally{mediaPolling=false;}}
pollMedia();setInterval(pollMedia,4000);
pollMic();setInterval(pollMic,2500);pollTimer();setInterval(pollTimer,1000);
