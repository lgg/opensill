/* No dependencies. Run node tests/ui-contract.cjs from repo root. */
"use strict";
function ensure(condition,message){if(!condition)throw Error(message);}
function contract(main,pages,builtins){
 const match=main.match(/generate_handler!\[(.*?)\]/s);
 ensure(match,"Rust invoke handler missing");
 const handlers=new Set(match[1].split(",").map(x=>x.trim().split("::").pop()));
 let commands=0,ids=0;
 for(const [name,{js,html}] of Object.entries(pages)){
   new Function(js);
   const htmlIds=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);
   ensure(new Set(htmlIds).size===htmlIds.length,name+": duplicate DOM IDs");
   for(const m of js.matchAll(/\$\("([^"]+)"\)/g)){ensure(htmlIds.includes(m[1]),name+": missing #"+m[1]);ids++;}
   for(const m of js.matchAll(/invoke\("([a-z_]+)"/g)){ensure(handlers.has(m[1]),name+": missing Rust command "+m[1]);commands++;}
 }
 if(builtins&&pages.app){
   const enumBody=builtins.match(/pub enum Id\{([^}]+)\}/)[1];
   const expected=enumBody.split(",").map(s=>s.trim().replace(/([a-z0-9])([A-Z])/g,"$1_$2").toLowerCase());
   for(const id of expected)ensure(new RegExp("\\b"+id+"\\s*:").test(pages.app.js),"missing built-in dispatch: "+id);
 }
 return {pages:Object.keys(pages).length,commands,ids,handlers:handlers.size};
}
function mockDom(html){
 const nodes=new Map();
 let document;
 class Element{
   constructor(tag){this.tagName=tag;this.children=[];this.dataset={};this.events={};this.value="";this.checked=false;this.hidden=false;this.disabled=false;this.textContent="";this.scrollLeft=0;}
   append(...children){this.children.push(...children);}
   replaceChildren(...children){this.children=children;}
   addEventListener(name,fn){this.events[name]=fn;}
   setAttribute(){}
   reset(){}
   focus(){document.activeElement=this;}
   async click(){if(!this.disabled&&this.events.click)await this.events.click();}
 }
 for(const match of html.matchAll(/\bid="([^"]+)"/g))nodes.set(match[1],new Element("id"));
 const strip=new Element("div");
 document={body:new Element("body"),hidden:false,activeElement:null,getElementById:id=>nodes.get(id),createElement:t=>new Element(t),querySelector:()=>strip,querySelectorAll:()=>[...nodes.values()].flatMap(n=>n.children).filter(n=>n.dataset.actionKey)};
 return {document,nodes};
}
async function settle(){for(let i=0;i<20;i++)await Promise.resolve();}
async function panelSmoke(page){
 const {document,nodes}=mockDom(page.html),calls=[];
 const snapshot={text:"https://github.com/lgg/opensill",kind:"url",source:"clipboard",status:"ready",files:[],image_available:false};
 const builtins=[{id:"copy",label:"Copy",value:""},{id:"git_hub",label:"Issues",value:"https://github.com/lgg/opensill/issues"},{id:"translate",label:"Translate",value:"de"},{id:"transform",label:"SHA-256",value:"sha256"}];
 const context={context_stamp:"first",context:{snapshot,executable:"chrome.exe",target_token:"1:2",actions:[],builtins,call_control:null},profile:{show_context:true,show_media:false,show_clipboard:true,edge:"bottom",theme:"dark"},clipboard_enabled:true,selection_enabled:true,history_enabled:false,prefer_selection:true,media:{microphone:false,speaker:null,media:null},call_elapsed:null};
 const responses={panel_context:context,transform_text:"digest"};
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});return responses[cmd];}}},addEventListener(){}};
 const api=new Function("window","document","setInterval",page.js+"\nreturn {poll};")(window,document,()=>0);
 await settle();
 const click=async name=>{const el=nodes.get("actions").children.find(b=>b.textContent===name);ensure(el,"missing action "+name);await el.click();await settle();};
 await click("Copy");ensure(calls.some(c=>c.cmd==="copy_text"&&c.args.text===snapshot.text),"copy did not pass exact text");
 await click("Issues");ensure(calls.some(c=>c.cmd==="open_link"&&c.args.text===builtins[1].value),"GitHub link not dispatched");
 await click("Translate");ensure(calls.some(c=>c.cmd==="translate"&&c.args.target==="de"),"configured translation language ignored");
 await click("SHA-256");ensure(calls.some(c=>c.cmd==="transform_text"&&c.args.action==="sha256"),"transform missing");
 ensure(calls.some(c=>c.cmd==="copy_text"&&c.args.text==="digest"),"transform result not copied");
 await nodes.get("capture").click();await settle();ensure(nodes.get("actions").children.length===0,"paused panel kept stale context actions");
 responses.panel_context={...context,context_stamp:"paused",context:{...context.context,snapshot:{text:"",kind:"empty",status:"paused"},builtins:[]},clipboard_enabled:false};
 await api.poll();ensure(nodes.get("capture").textContent==="Resume clipboard","pause status not synchronized");
 const before=nodes.get("actions").children;
 responses.panel_context={...responses.panel_context,context:null};
 await api.poll();ensure(nodes.get("actions").children===before,"unchanged context rebuilt the toolbar");
 ensure(calls.filter(c=>c.cmd==="panel_context").at(-1).args.knownContext==="paused","context fingerprint not returned");
 ensure(!calls.some(c=>["panel_config","media_info","timer_elapsed"].includes(c.cmd)),"extra polling requests remain");
 responses.panel_context={...context,context_stamp:"developer",context:{...context.context,snapshot:{...snapshot,text:'{"a":1}',kind:"json"},builtins:[{id:"transform",label:"Validate JSON",value:"json_validate"},{id:"terminal",label:"Terminal",value:""}],actions:[{key:"custom:rule",name:"Custom rule"}],quick_apps:[{id:"app-demo",name:"Pinned editor"}]},profile:{...context.profile,show_quick_apps:true}};
 await api.poll();
 responses.transform_text="Valid JSON";
 const copied=calls.filter(c=>c.cmd==="copy_text").length;
 await click("Validate JSON");
 ensure(calls.filter(c=>c.cmd==="copy_text").length===copied,"JSON validation overwrote clipboard");
 ensure(calls.some(c=>c.cmd==="transform_text"&&c.args.action==="json_validate"),"validation not dispatched");
 await click("Terminal");ensure(calls.some(c=>c.cmd==="confirm_terminal"&&c.args.targetToken==="1:2"),"terminal lost target identity");
 await click("Custom rule");ensure(calls.some(c=>c.cmd==="run_action"&&c.args.targetToken==="1:2"),"custom rule lost target identity");
 const pin=[...nodes.values()].flatMap(n=>n.children).find(b=>b.textContent==="Pinned editor");ensure(pin,"pinned app missing");await pin.click();await settle();
 ensure(calls.some(c=>c.cmd==="quick_launch"&&c.args.id==="app-demo"),"pinned app did not dispatch by id");
 return 14;
}
async function actionSmoke(page){
 const {document,nodes}=mockDom(page.html),calls=[];
 const rule={id:"rule",name:"Search",enabled:true,trigger:{type:"always"},action:{type:"copy",template:"{selection}"}};
 const manifest={schema:1,id:"test",name:"Test",version:"1",actions:[rule]};
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});if(cmd==="get_settings")return {actions:[rule],plugins:[]};if(cmd==="import_manifest")return manifest;}}},confirm:()=>true};
 new Function("window","document",page.js)(window,document);await settle();
 await nodes.get("import").click();await settle();
 ensure(nodes.get("preview").textContent.includes('"id": "test"'),"manifest preview missing");
 ensure(!nodes.get("accept-import").hidden,"import approval not available");
 await nodes.get("accept-import").click();await settle();
 await nodes.get("save").click();await settle();
 const save=calls.filter(c=>c.cmd==="save_extensions").at(-1);
 ensure(save&&save.args.plugins[0].enabled===false,"new plugin imported enabled");
 const enable=nodes.get("plugins").children[0].children.find(b=>b.textContent==="Enable");await enable.click();await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").at(-1).args.plugins[0].enabled===true,"plugin activation not saved");
 ensure(!calls.some(c=>c.cmd==="run_action"),"plugin executed during installation");
 return 5;
}
module.exports={contract,panelSmoke,actionSmoke};
if(typeof require==="function"&&require.main===module){
 const fs=require("node:fs"),path=require("node:path");
 const root=path.resolve(__dirname,".."),read=p=>fs.readFileSync(path.join(root,p),"utf8");
 const pages={};
 for(const file of fs.readdirSync(path.join(root,"ui")).filter(p=>p.endsWith(".js"))){
   const name=file.slice(0,-3);pages[name]={js:read("ui/"+file),html:read("ui/"+(name==="app"?"index":name)+".html")};
 }
 (async()=>{console.log(contract(read("src-tauri/src/main.rs"),pages,read("crates/opensill-core/src/builtins.rs")));console.log("Panel assertions:",await panelSmoke(pages.app));console.log("Action lifecycle assertions:",await actionSmoke(pages.actions));})().catch(e=>{console.error(e);process.exitCode=1;});
}
