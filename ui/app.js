"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let snapshot = {text:"",kind:"empty"};
let busy = false;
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
$("refresh").addEventListener("click", () => run(async () => {
  snapshot = {text:"",kind:"empty"}; render();
  snapshot = await invoke("read_context"); render(); $("status").textContent = "Clipboard inspected locally";
}));
$("quit").addEventListener("click", () => run(() => invoke("quit")));
function clock(){ $("clock").textContent = new Date().toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"}); }
render(); clock(); setInterval(clock,1000);
