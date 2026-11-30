"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let snapshot = {text:"",kind:"empty"};
let busy = false;
let polling = false;
let capture = true;
let selection = true;
let preferSelection = true;
let signature = "";
async function run(work) {
  if (busy) return;
  busy = true;
  try { await work(); } catch (e) { $("status").textContent = String(e); } finally { busy = false; }
}
function button(name, fn) {
  const b = document.createElement("button");
  b.textContent = name; b.addEventListener("click", () => run(fn)); $("actions").append(b);
}
function render() {
  $("kind").textContent = (snapshot.source === "selection" ? "Selection: " : "Clipboard: ") + snapshot.kind;
  $("actions").replaceChildren();
  button("Clipboard history", () => invoke("show_history"));
  button("Windows history (Win+V)", () => invoke("system_history"));
  button("Previous", () => invoke("media_key",{action:"previous"}));
  button("Play / pause", () => invoke("media_key",{action:"play_pause"}));
  button("Next", () => invoke("media_key",{action:"next"}));
  button("Volume −", () => invoke("media_key",{action:"volume_down"}));
  button("Volume +", () => invoke("media_key",{action:"volume_up"}));
  button("Speaker mute", () => invoke("media_key",{action:"mute"}));
  if (snapshot.kind === "empty") return;
  const text = snapshot.text;
  button("Copy", async () => { await invoke("copy_text", {text}); $("status").textContent = "Copied"; });
  button("Translate → RU (Google)", async () => { await invoke("translate", {text,target:"ru"}); $("status").textContent = "Opened Google Translate"; });
  button("Translate → EN (Google)", async () => { await invoke("translate", {text,target:"en"}); $("status").textContent = "Opened Google Translate"; });
  if (snapshot.kind === "url") {
    button("Open URL", () => invoke("open_link", {text}));
    button("QR code", () => invoke("show_qr",{text}));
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
  if (snapshot.kind === "path") button("Open folder", () => invoke("open_folder", {text}));
  if (snapshot.kind === "json") button("Format JSON", () => change("json",text));
  button("Base64 encode", () => change("base64_encode",text));
  button("Base64 decode", () => change("base64_decode",text));
  if (snapshot.kind === "text" && text.length <= 500) button("Run in PowerShell…", async () => { const ran=await invoke("confirm_terminal",{text}); $("status").textContent=ran?"PowerShell launched":"Cancelled"; });
}
async function change(action,text) {
  const result = await invoke("transform_text",{action,text});
  await invoke("copy_text",{text:result});
  $("status").textContent = "Result copied to clipboard";
}
async function poll() {
  if (polling || busy) return;
  polling = true;
  try {
    const [next, enabled, selectionEnabled] = await Promise.all([invoke("read_context",{preferSelection}),invoke("clipboard_enabled"),invoke("selection_enabled")]);
    if (busy) return;
    capture = enabled;
    $("capture").textContent = capture ? "Pause clipboard" : "Resume clipboard";
    selection = selectionEnabled;
    $("selection").textContent = selection ? "Pause selection" : "Resume selection";
    const key = JSON.stringify(next);
    if (key !== signature) {
      signature = key;
      snapshot = next; render();
      $("status").textContent = next.status === "ready" ? (next.source === "selection" ? "Selected text · local only" : "Current clipboard · local only · no history") : next.status;
    }
  } catch (e) { $("status").textContent = String(e); }
  finally { polling = false; }
}
$("refresh").addEventListener("click", () => run(() => invoke("refresh_context")));
$("capture").addEventListener("click", () => run(async () => {
  await invoke("set_clipboard_enabled",{enabled:!capture});
  snapshot = {text:"",kind:"empty"}; signature = ""; render();
}));
$("selection").addEventListener("click", () => run(async () => {
  await invoke("set_selection_enabled",{enabled:!selection});
  snapshot = {text:"",kind:"empty"}; signature = ""; render();
}));
$("source").addEventListener("click", () => {
  preferSelection = !preferSelection; signature = "";
  $("source").textContent = preferSelection ? "Prefer selection" : "Clipboard only";
  poll();
});
$("quit").addEventListener("click", () => run(() => invoke("quit")));
function clock(){ $("clock").textContent = new Date().toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"}); }
render(); clock(); setInterval(clock,1000); poll(); setInterval(poll,500);
