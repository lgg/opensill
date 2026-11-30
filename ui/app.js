"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let snapshot = {text:"",kind:"empty"};
let busy = false;
let polling = false;
let capture = true;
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
  $("kind").textContent = "Clipboard: " + snapshot.kind;
  $("actions").replaceChildren();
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
  if (snapshot.kind === "url") button("Open URL", () => invoke("open_link", {text}));
  if (snapshot.kind === "path") button("Open folder", () => invoke("open_folder", {text}));
  if (snapshot.kind === "json") button("Format JSON", () => change("json",text));
  button("Base64 encode", () => change("base64_encode",text));
  button("Base64 decode", () => change("base64_decode",text));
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
    const [next, enabled] = await Promise.all([invoke("read_context"),invoke("clipboard_enabled")]);
    if (busy) return;
    capture = enabled;
    $("capture").textContent = capture ? "Pause capture" : "Resume capture";
    const key = JSON.stringify(next);
    if (key !== signature) {
      signature = key;
      snapshot = next; render();
      $("status").textContent = next.status === "ready" ? "Current clipboard · local only · no history" : next.status;
    }
  } catch (e) { $("status").textContent = String(e); }
  finally { polling = false; }
}
$("refresh").addEventListener("click", () => run(() => invoke("refresh_context")));
$("capture").addEventListener("click", () => run(async () => {
  await invoke("set_clipboard_enabled",{enabled:!capture});
  snapshot = {text:"",kind:"empty"}; signature = ""; render();
}));
$("quit").addEventListener("click", () => run(() => invoke("quit")));
function clock(){ $("clock").textContent = new Date().toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"}); }
render(); clock(); setInterval(clock,1000); poll(); setInterval(poll,500);
