/* No dependencies. Run node tests/ui-contract.cjs from repo root. */
"use strict";
function ensure(condition,message){if(!condition)throw Error(message);}
// Count assertions actually reached instead of maintaining manual totals.
function assertionCounter(){
 let count=0;
 return {check(condition,message){ensure(condition,message);count++;},count:()=>count};
}
function panelIconContract(html,css){
 const icons=new Set();
 for(const rule of css.matchAll(/([^{}]+)\{([^{}]*--action-icon:[^{}]+)\}/g)){
   for(const selector of rule[1].matchAll(/button\[data-icon="([^"]+)"\]/g))icons.add(selector[1]);
 }
 const required=new Set([...html.matchAll(/data-icon="([^"]+)"/g)].map(m=>m[1]));
 for(const name of ["copy","copy_paths","translate","transform","ai","open_link","qr","shorten","git_hub","clipboard_image","images","save_image","open_folder","clipboard_files","explorer","reveal","open_document","terminal_here","terminal","custom","app","history","phone","previous","next","play","pause","play-pause","speaker","speaker-off","volume-up","volume-down","mic-off","clipboard-off","selection-off"])required.add(name);
 for(const name of required)ensure(icons.has(name),"missing local panel icon: "+name);
 ensure(!/class="status-row"/.test(html),"permanent debug status row returned");
 return {icons:icons.size,required:required.size};
}
function contract(main,pages,builtins){
 const match=main.match(/generate_handler!\[(.*?)\]/s);
 ensure(match,"Rust invoke handler missing");
 const handlers=new Set(match[1].split(",").map(x=>x.trim()).filter(Boolean).map(x=>x.split("::").pop()));
 let commands=0,ids=0;
 for(const [name,{js,html}] of Object.entries(pages)){
   new Function(js);
   const htmlIds=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);
   ensure(new Set(htmlIds).size===htmlIds.length,name+": duplicate DOM IDs");
   for(const m of js.matchAll(/\$\("([^"]+)"\)/g)){ensure(htmlIds.includes(m[1]),name+": missing #"+m[1]);ids++;}
   for(const m of js.matchAll(/invoke\("([a-z_]+)"/g)){ensure(handlers.has(m[1]),name+": missing Rust command "+m[1]);commands++;}
 }
 if(builtins&&pages.app){
   const enumMatch=builtins.match(/pub\s+enum\s+Id\s*\{([^}]+)\}/);
   ensure(enumMatch,"Rust built-in ID enum missing");
   const expected=enumMatch[1].split(",").map(s=>s.trim()).filter(Boolean);
   ensure(expected.length>0&&expected.every(id=>/^\w+$/.test(id)),"Unsupported built-in ID enum");
   ensure(pages.app.js.includes('invoke("run_builtin"'),"missing native built-in IPC");
   const start=main.indexOf("async fn run_builtin("),end=main.indexOf("\nfn open_browser(",start);
   ensure(start>=0&&end>start,"Rust built-in dispatch missing");
   const dispatch=main.slice(start,end);
   for(const id of expected)ensure(new RegExp("\\bId::"+id+"\\b").test(dispatch),"missing native built-in dispatch: "+id);
   // The panel now requires an explicit nonempty acknowledgement. Catch
   // the former native utility-open branches returning an empty string.
   ensure(!/Ok\s*\(\s*(?:String::new\s*\(\s*\)|""\s*\.into\s*\(\s*\))\s*\)/.test(dispatch),"built-in dispatch returns an empty success acknowledgement");
 }
 return {pages:Object.keys(pages).length,commands,ids,handlers:handlers.size};
}
// The privileged local WebViews must not acquire remote or inline executable assets.
// This checks the repository's static HTML conventions, not arbitrary HTML parsing.
function assetContract(pages,assets){
 let references=0;
 for(const [name,{html}] of Object.entries(pages)){
  const scripts=[...html.matchAll(/<script\b([^>]*)>([^]*?)<\/script\s*>/gi)];
  ensure(scripts.length===1,name+": expected exactly one local script");
  ensure(!/<style\b|\s+on[a-z]+\s*=|\s+style\s*=/i.test(html),name+": inline styles or event handler");
  for(const [,attrs,body] of scripts){
   const src=attrs.match(/\bsrc\s*=\s*"([^"]+)"/i)?.[1];
   ensure(src===name+".js"&&assets.has(src)&&!body.trim(),name+": unexpected or inline script");references++;
  }
  const styles=[...html.matchAll(/<link\b([^>]*)>/gi)];
  ensure(styles.length===1,name+": expected exactly one stylesheet");
  for(const [,attrs] of styles){
   const href=attrs.match(/\bhref\s*=\s*"([^"]+)"/i)?.[1];
   ensure(/\brel\s*=\s*"stylesheet"/i.test(attrs)&&/^[a-z0-9-]+\.css$/.test(href||"")&&assets.has(href),name+": invalid stylesheet");references++;
  }
 }
 return {pages:Object.keys(pages).length,references};
}
function assetContractSelfTest(){
 const good='<link rel="stylesheet" href="style.css"><script src="app.js" defer></script>';
 const assets=new Set(["style.css","app.js"]);
 ensure(assetContract({app:{html:good}},assets).references===2,"valid local assets rejected");
 for(const html of [good.replace("app.js","https://example.org/a.js"),good.replace("style.css","//remote/style.css"),good.replace("</script>","alert(1)</script>"),good.replace("style.css","missing.css"),good+'<button onclick="doSomething()">X</button>',good+'<style>body{color:red}</style>',good+'<script src="app.js"></script>']){
  let failed=false;try{assetContract({app:{html}},assets);}catch(_){failed=true;}ensure(failed,"invalid static assets accepted");
 }
 return 8;
}
// Supplementary source contract; limited to ordinary annotated Rust signatures
// and literal IPC objects. This is not a Rust type checker.
function rustParams(signature){
 let depth=0,start=0;const fields=[];
 for(let i=0;i<signature.length;i++){
  const c=signature[i];if(c==="<")depth++;else if(c===">")depth--;else if(c===","&&depth===0){fields.push(signature.slice(start,i));start=i+1;}
 }
 if(signature.slice(start).trim())fields.push(signature.slice(start));
 return fields.map(field=>{
  const m=field.trim().match(/^(\w+)\s*:\s*(.+)$/s);ensure(m,"Unsupported Rust parameter: "+field);
  return {name:m[1].replace(/_([a-z])/g,(_,letter)=>letter.toUpperCase()),injected:/^(?:tauri::)?(?:AppHandle|WebviewWindow|State)(?:<|$)/.test(m[2]),optional:m[2].startsWith("Option<")};
 }).filter(p=>!p.injected);
}
function literalObjectKeys(js,offset){
 const fields=[];let quote="",escape=false,depth=0,start=offset+1;
 for(let i=offset+1;i<js.length;i++){
  const c=js[i];
  if(quote){if(escape)escape=false;else if(c==="\\")escape=true;else if(c===quote)quote="";continue;}
  if(c==='"'||c==="'"||c.charCodeAt(0)===96){quote=c;continue;}
  if(c==="("||c==="["||c==="{"){depth++;continue;}
  if((c==="}"&&depth===0)||(c===","&&depth===0)){
   const field=js.slice(start,i).trim();
   if(field){const m=field.match(/^(\w+)(?:\s*:|\s*$)/);ensure(m,"Unsupported IPC argument: "+field);fields.push(m[1]);}
   if(c==="}")return fields;start=i+1;continue;
  }
  if(c===")"||c==="]"||c==="}")depth--;
 }
 throw Error("Unterminated IPC argument object");
}
function backendContract(sources,pages){
 const handler=sources.main.match(/generate_handler!\[(.*?)\]/s);ensure(handler,"Rust invoke handler missing");
 const definitions=new Map();
 for(const [module,source] of Object.entries(sources)){
  for(const m of source.matchAll(/#\[tauri::command\]\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)\(([^)]*)\)/g)){
   const key=module==="main"?m[1]:module+"::"+m[1];ensure(!definitions.has(key),"Duplicate Rust command "+key);definitions.set(key,rustParams(m[2]));
  }
 }
 const registered=new Map();
 for(const raw of handler[1].split(",")){
  const key=raw.trim();if(!key)continue;
  ensure(definitions.has(key),"Registered command has no annotated definition: "+key);
  const name=key.split("::").pop();ensure(!registered.has(name),"Duplicate registered name "+name);registered.set(name,definitions.get(key));
 }
 for(const key of definitions.keys())ensure(registered.has(key.split("::").pop()),"Annotated command is not registered: "+key);
 let checked=0,dynamic=0;
 for(const [page,{js}] of Object.entries(pages)){
  for(const call of js.matchAll(/\binvoke\("([a-z_]+)"\s*/g)){
   const name=call[1],params=registered.get(name),offset=call.index+call[0].length;
   ensure(params,page+": missing command "+name);
   let keys;
   if(js[offset]===")")keys=[];
   else if(js[offset]===","){
    let arg=offset+1;while(/\s/.test(js[arg]||""))arg++;
    if(js[arg]==="{")keys=literalObjectKeys(js,arg);else{dynamic++;continue;}
   }else{dynamic++;continue;}
   for(const key of keys)ensure(params.some(p=>p.name===key),page+": unknown "+name+" argument "+key);
   for(const param of params.filter(p=>!p.optional))ensure(keys.includes(param.name),page+": missing "+name+" argument "+param.name);
   ensure(new Set(keys).size===keys.length,page+": duplicate argument for "+name);checked++;
  }
 }
 return {definitions:definitions.size,registered:registered.size,literalCalls:checked,nonLiteralArguments:dynamic};
}
function backendContractSelfTest(){
 const sources={main:["#[tauri::command]","fn demo(value:String,expected_token:Option<String>,state:tauri::State<'_, X>){}","generate_handler![demo]"].join("\n")};
 const page=js=>({demo:{js,html:""}});
 ensure(backendContract(sources,page('invoke("demo",{value:"a,b",expectedToken:null})')).literalCalls===1,"valid IPC rejected");
 for(const js of ['invoke("demo",{})','invoke("demo",{value:"a",expected_token:null})','invoke("demo",{value:"a",value:"b"})']){
  let failed=false;try{backendContract(sources,page(js));}catch(_){failed=true;}ensure(failed,"invalid IPC accepted: "+js);
 }
 let failed=false;try{backendContract({main:"generate_handler![missing]"},{});}catch(_){failed=true;}ensure(failed,"missing annotated definition accepted");
 const formatted={main:"#[tauri::command]\nasync fn run_builtin(\n    id: String,\n) {}\nfn open_browser() {}\ngenerate_handler![\n    run_builtin,\n]"};
 ensure(backendContract(formatted,page('invoke("run_builtin",{id:"copy"})')).registered===1,"formatted handler rejected");
 const main=formatted.main.replace(") {}",") { let _ = Id::Copy; }");
 ensure(contract(main,{app:{js:'invoke("run_builtin",{id:"copy"})',html:""}},"pub enum Id {\n    Copy,\n}").handlers===1,"formatted built-in enum or handler rejected");
 return 7;
}
// Preserve registration order for multiple listeners. The old mock silently
// replaced the first listener when a second was registered on the same event.
function registerListener(target,name,fn){
 const prior=target.events[name];
 if(!prior){target.events[name]=fn;return;}
 target.events[name]=(...args)=>{
  const first=prior.apply(target,args),second=fn.apply(target,args);
  if(first?.then||second?.then)return Promise.all([first,second]);
  return second;
 };
}
async function mockDomSelfTest(){
 const {document,nodes}=mockDom('<button id="sample"></button>'),b=nodes.get("sample"),seen=[];
 b.addEventListener("click",()=>seen.push("first"));
 b.addEventListener("click",async()=>{await Promise.resolve();seen.push("async");});
 b.addEventListener("click",()=>seen.push("last"));
 await b.click();ensure(seen.join(",")==="first,last,async","mock listener registration order/async completion broken");
 b.disabled=true;await b.click();ensure(seen.length===3,"mock dispatched disabled control");
 document.addEventListener("visibilitychange",()=>seen.push("hide1"));
 document.addEventListener("visibilitychange",()=>seen.push("hide2"));
 document.events.visibilitychange();ensure(seen.slice(-2).join(",")==="hide1,hide2","mock replaced document listener");
 const fixture=mockDom('<form id="form"><input id="field" value="default"><textarea id="notes">original</textarea><select id="choice"><option value="a">A</option><option value="b" selected>B</option></select><input id="flag" type="checkbox" checked></form><input id="outside" value="outside">').nodes;
 fixture.get("field").value="changed";fixture.get("notes").value="changed";fixture.get("choice").value="a";fixture.get("flag").checked=false;fixture.get("outside").value="untouched";
 fixture.get("form").reset();
 ensure(fixture.get("field").value==="default"&&fixture.get("notes").value==="original","mock reset lost form text defaults");
 ensure(fixture.get("choice").value==="b"&&fixture.get("flag").checked,"mock reset lost selection or checkbox default");
 ensure(fixture.get("outside").value==="untouched","mock reset changed a control outside the form");
 const parent=document.createElement("div"),child=document.createElement("button"),other=document.createElement("div");parent.append(child);parent.hidden=true;ensure(child.closest("[hidden]")===parent&&parent.contains(child),"mock hidden ancestor not modeled");other.append(child);ensure(child.closest("[hidden]")===null&&!parent.contains(child)&&other.children[0]===child,"mock move did not detach child");other.replaceChildren();ensure(child.parentElement===null,"mock replacement retained parent");
 return 9;
}
function mockDom(html){
 const nodes=new Map();
 let document;
 class Element{
   constructor(tag){this.tagName=tag;this.children=[];this.parentElement=null;this.dataset={};this.attributes={};this.events={};this.value="";this.checked=false;this.hidden=false;this.disabled=false;this.textContent="";this.scrollLeft=0;}
   append(...children){for(const node of children){if(node.parentElement){const siblings=node.parentElement.children;const i=siblings.indexOf(node);if(i>=0)siblings.splice(i,1);}node.parentElement=this;this.children.push(node);}}
   replaceChildren(...children){for(const node of this.children)node.parentElement=null;this.children=[];this.append(...children);}
   contains(node){for(let current=node;current;current=current.parentElement)if(current===this)return true;return false;}
   closest(selector){ensure(selector==="[hidden]","unsupported mock selector");for(let current=this;current;current=current.parentElement)if(current.hidden)return current;return null;}
   replaceWith(node){for(const [id,old] of nodes){if(old===this){nodes.set(id,node);return;}}}
   addEventListener(name,fn){registerListener(this,name,fn);}
   setAttribute(name,value){this.attributes[name]=String(value);}
   getAttribute(name){return this.attributes[name]??null;}
   removeAttribute(name){delete this.attributes[name];delete this[name];}
   reset(){ensure(this.tagName==="form","reset called on non-form element");for(const control of this.controls){control.value=control.defaultValue;control.checked=control.defaultChecked;}}
   focus(){document.activeElement=this;}
   async click(){if(!this.disabled&&this.events.click)await this.events.click();}
 }
 const attr=(source,name)=>source.match(new RegExp("(?:^|\\s)"+name+'="([^"]*)"'))?.[1];
 for(const match of html.matchAll(/<([a-z][\w-]*)\b([^>]*\bid="[^"]+"[^>]*)>/gi))nodes.set(attr(match[2],"id"),new Element(match[1].toLowerCase()));
 // Model static form defaults from the fixture, not from the application under test.
 for(const match of html.matchAll(/<form\b([^>]*)>([\s\S]*?)<\/form>/gi)){
  const form=nodes.get(attr(match[1],"id"));if(!form)continue;
  form.controls=[];
  for(const field of match[2].matchAll(/<input\b([^>]*)>|<(textarea|select)\b([^>]*)>([\s\S]*?)<\/\2>/gi)){
   const tag=field[2]||"input",attrs=field[1]??field[3],control=nodes.get(attr(attrs,"id"));
   if(!control)continue;
   let value=attr(attrs,"value")??"";
   if(tag==="textarea")value=field[4];
   if(tag==="select"){
    const options=[...field[4].matchAll(/<option\b([^>]*)>([\s\S]*?)<\/option>/gi)];
    const selected=options.find(option=>/(?:^|\s)selected(?:\s|=|$)/.test(option[1]))??options[0];
    value=selected?(attr(selected[1],"value")??selected[2]):"";
   }
   control.defaultValue=control.value=value;
   control.defaultChecked=control.checked=/(?:^|\s)checked(?:\s|=|$)/.test(attrs);
   form.controls.push(control);
  }
 }
 const strip=new Element("div");
 document={body:new Element("body"),hidden:false,activeElement:null,events:{},addEventListener(name,fn){registerListener(this,name,fn);},getElementById:id=>nodes.get(id),createElement:t=>new Element(t),querySelector:()=>strip,querySelectorAll:()=>{const seen=new Set(),result=[];function visit(n){if(seen.has(n))return;seen.add(n);if(n.dataset.actionKey)result.push(n);for(const child of n.children)visit(child);}for(const n of nodes.values())visit(n);return result;}};
 return {document,nodes};
}
async function settle(){for(let i=0;i<20;i++)await Promise.resolve();}
async function panelSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[];
 const snapshot={kind:"url",source:"clipboard",status:"ready",has_files:false,image_available:false,sequence:123,preview:null};
 const builtins=[{id:"copy",label:"Copy",value:""},{id:"git_hub",label:"Issues",value:"issues"},{id:"translate",label:"Translate",value:"de"},{id:"transform",label:"SHA-256",value:"sha256"},{id:"shorten",label:"Shorten (v.gd)…",value:"v.gd"},{id:"qr",label:"QR code",value:""}];
 const context={interactive:true,context_stamp:"first",context:{snapshot,executable:"chrome.exe",target_token:"1:2",actions:[],builtins,call_control:null,quick_apps:[]},profile:{pinned_widgets:[],show_brand:false,show_context_info:false,show_context:true,show_media:false,show_clipboard:true,edge:"bottom",theme:"dark"},clipboard_enabled:true,selection_enabled:true,history_enabled:false,prefer_selection:true,media:{media_available:true,microphone:{muted:false,device_token:"mic-a"},speaker:null,media:null},call_timer:{elapsed:null,token:"0"}};
 const responses={panel_context:context,run_action:"Result copied to clipboard",run_builtin:"Result copied to clipboard",validate_panel_context:{sequence:123,owner:"ab"}};let rejectContext=false;
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});if(cmd==="validate_panel_context"&&rejectContext)throw Error("Context changed");return responses[cmd];}}},addEventListener(){}};
 const api=new Function("window","document","setInterval",page.js+"\nreturn {poll,expireNotice};")(window,document,()=>0);
 await settle();
 ensure(nodes.get("actions").children.filter(b=>!b.hidden).length===5,"default rail exceeds primary action budget");
 ensure(nodes.get("actions").children.every(b=>b.dataset.icon&&b.title===b.textContent&&b.getAttribute("aria-label")===b.textContent),"action icon or accessible label missing");
 ensure(document.body.dataset.notice!=="true"&&nodes.get("status").hidden,"idle status exposed a debug receipt");
 ensure(nodes.get("brand").hidden&&nodes.get("kind").hidden&&nodes.get("kind").textContent===""&&nodes.get("kind").title===""&&document.body.dataset.identityVisible==="false","default panel exposed branding or reserved identity space");
 const hiddenCalls=calls.length;await nodes.get("actions").children.find(b=>b.hidden).click();ensure(calls.length===hiddenCalls,"hidden overflow action dispatched");
 ensure(nodes.get("actions").children.slice(0,3).map(b=>b.textContent).join("|")==="Copy|Shorten (v.gd)…|QR code","URL ranking failed");
 ensure(nodes.get("widgets").hidden&&nodes.get("controls").hidden&&!nodes.get("more").hidden,"default rail exposes unrelated widgets or hides overflow");
 await nodes.get("more").click();ensure(nodes.get("actions").children.every(b=>!b.hidden),"More did not reveal secondary actions");
 await nodes.get("more").click();ensure(nodes.get("actions").children.filter(b=>!b.hidden).length===5,"Less did not collapse secondary actions");
 await nodes.get("tools").click();ensure(nodes.get("actions").hidden&&!nodes.get("widgets").hidden&&nodes.get("controls").hidden&&!nodes.get("tool-tabs").hidden,"Tools did not disclose desktop category");
 const hiddenActions=calls.length;await nodes.get("actions").children[0].click();ensure(calls.length===hiddenActions,"hidden action group dispatched");
 await nodes.get("tool-system").click();ensure(!nodes.get("controls").hidden,"System category did not expose controls");
 ensure(nodes.get("tool-system").getAttribute("aria-pressed")==="true"&&nodes.get("tool-desktop").getAttribute("aria-pressed")==="false","tool category pressed state was stale");
 await nodes.get("tool-media").click();ensure(!nodes.get("controls").hidden&&nodes.get("widgets").hidden,"call controls were not available in media group");
 await nodes.get("tool-desktop").click();ensure(nodes.get("controls").hidden&&!nodes.get("widgets").hidden,"Desktop category leaked system controls");
 await nodes.get("tools").click();ensure(!nodes.get("actions").hidden&&nodes.get("widgets").hidden,"Actions did not restore contextual rail");
 const click=async name=>{const el=nodes.get("actions").children.find(b=>b.textContent===name);ensure(el,"missing action "+name);if(nodes.get("actions").hidden)await nodes.get("tools").click();if(el.hidden)await nodes.get("more").click();ensure(!el.hidden,"action inaccessible "+name);await el.click();await settle();};
 await click("Copy");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="copy"&&c.args.expectedContext==="first"&&!("text" in c.args)),"copy did not pass exact text");
 await click("Issues");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="git_hub"&&c.args.value==="issues"&&!("text" in c.args)),"GitHub link not dispatched");
 await click("Translate");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="translate"&&c.args.value==="de"),"configured translation language ignored");
 await click("SHA-256");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="transform"&&c.args.value==="sha256"),"transform missing");
 const priorPublications=calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="transform").length;
 await click("Shorten (v.gd)…");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="shorten"&&c.args.value==="v.gd"&&c.args.expectedContext==="first"&&!("text" in c.args)),"shortening did not use the exact native context");
 ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="shorten"&&c.args.expectedVersion?.sequence===123&&c.args.expectedVersion.owner==="ab"),"shortening result lost its clipboard baseline");
 ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="transform").length===priorPublications,"shortening result was published outside its native review");
 ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="transform"&&c.args.value==="sha256"&&c.args.expectedVersion?.sequence===123&&c.args.expectedVersion.owner==="ab"),"transform lost its clipboard baseline");
 responses.validate_panel_context={sequence:124,owner:"cd"};responses.run_builtin="Clipboard changed; result opened for manual copy";
 await click("SHA-256");ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="transform").at(-1).args.expectedVersion===null,"changed clipboard sequence authorized automatic copy");
 ensure(nodes.get("status").textContent.includes("manual copy"),"guarded result fallback status missing");
 ensure(document.body.dataset.notice==="true","action feedback was not shown in the identity zone");
 ensure(document.body.dataset.identityVisible==="true","receipt did not reveal identity area");
 api.expireNotice(Number.MAX_SAFE_INTEGER);ensure(nodes.get("status").hidden&&nodes.get("status").textContent===""&&document.body.dataset.notice==="false"&&document.body.dataset.identityVisible==="false","expired notice retained identity area");
 responses.validate_panel_context={sequence:123,owner:"ab"};responses.run_builtin="Result copied to clipboard";
 responses.panel_context={...context,context_stamp:"selected",context:{...context.context,snapshot:{...snapshot,source:"selection",sequence:null}}};
 await api.poll();await click("SHA-256");
 ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="transform").at(-1).args.expectedVersion?.owner==="ab","selection transform lost native clipboard owner baseline");
 responses.validate_panel_context=null;await click("SHA-256");
 ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="transform").at(-1).args.expectedVersion===null,"unknown clipboard version allowed automatic write");
 responses.validate_panel_context={sequence:123,owner:"ab"};
 const captureCalls=calls.length;await nodes.get("capture").click();ensure(calls.length===captureCalls,"hidden capture control dispatched");
 await nodes.get("tools").click();await nodes.get("tool-system").click();ensure(!nodes.get("capture").hidden&&!nodes.get("controls").hidden,"capture control inaccessible");
 await nodes.get("capture").click();await settle();ensure(nodes.get("actions").children.length===0,"paused panel kept stale context actions");
 responses.panel_context={...context,context_stamp:"paused",context:{...context.context,snapshot:{kind:"empty",status:"paused",source:"clipboard",sequence:null,preview:null,has_files:false,image_available:false},builtins:[]},clipboard_enabled:false};
 await api.poll();ensure(nodes.get("capture").textContent==="Resume clipboard","pause status not synchronized");
 const before=nodes.get("actions").children;
 responses.panel_context={...responses.panel_context,context:null};
 await api.poll();ensure(nodes.get("actions").children===before,"unchanged context rebuilt the toolbar");
 ensure(calls.filter(c=>c.cmd==="panel_context").at(-1).args.knownContext==="paused","context fingerprint not returned");
 ensure(!calls.some(c=>["panel_config","media_info","timer_elapsed"].includes(c.cmd)),"extra polling requests remain");
 responses.panel_context={...context,context_stamp:"developer",context:{...context.context,snapshot:{...snapshot,text:'{"a":1}',kind:"json"},builtins:[{id:"transform",label:"Validate JSON",value:"json_validate"},{id:"terminal",label:"Terminal",value:""},{id:"ai",label:"Review code…",value:"Review the selected code"}],actions:[{key:"custom:rule",name:"Custom rule"}],quick_apps:[{id:"app-demo",name:"Pinned editor",review_token:"panel-pin-review"}]},profile:{...context.profile,show_quick_apps:true,pinned_widgets:["quick_apps"]}};
 await api.poll();
 responses.run_builtin="Valid JSON";
 const copied=calls.filter(c=>c.cmd==="copy_text"||c.cmd==="publish_computed_text").length;
 await click("Validate JSON");
 ensure(calls.filter(c=>c.cmd==="copy_text"||c.cmd==="publish_computed_text").length===copied,"JSON validation overwrote clipboard");
 ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="transform"&&c.args.value==="json_validate"),"validation not dispatched");
 await click("Terminal");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="terminal"&&c.args.expectedContext==="developer"&&!("targetToken" in c.args)),"terminal lost target identity");
 responses.run_builtin="AI editor opened";await click("Review code…");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="ai"&&c.args.value==="Review the selected code"&&c.args.expectedContext==="developer"&&!("text" in c.args)),"code review did not open the optional AI utility with exact input");
 ensure(nodes.get("status").textContent==="AI editor opened","AI opening outcome not displayed");
 responses.run_builtin="Cancelled";await click("Review code…");ensure(nodes.get("status").textContent==="Cancelled","declining AI editor replacement appeared successful");
 responses.run_builtin="";await click("Review code…");ensure(nodes.get("status").textContent.includes("result unavailable"),"empty native acknowledgement appeared successful");
 responses.run_builtin="Result copied to clipboard";
 ensure(!calls.some(c=>c.cmd==="ai_run"),"code review made an AI request without separate approval");
 await click("Custom rule");ensure(calls.some(c=>c.cmd==="run_action"&&c.args.expectedContext==="developer"&&c.args.key==="custom:rule"),"custom rule lost reviewed context");
 ensure(calls.filter(c=>c.cmd==="run_action").every(c=>Object.keys(c.args).sort().join(",")==="expectedContext,expectedVersion,key"),"custom action trusted webview-supplied selection or target");
 ensure(nodes.get("status").textContent==="Result copied to clipboard","custom action result discarded");
 const afterCustom=responses.panel_context;responses.panel_context={...afterCustom,context_stamp:"after-copy",context:{...afterCustom.context,snapshot:{...afterCustom.context.snapshot,source:"clipboard",status:"ready"}}};await api.poll();
 ensure(nodes.get("status").textContent==="Result copied to clipboard"&&nodes.get("context-status").textContent.includes("Current clipboard"),"clipboard poll overwrote completed action acknowledgement");
 responses.panel_context=afterCustom;await api.poll();
 const customVersion=calls.filter(c=>c.cmd==="run_action").at(-1).args.expectedVersion;
 ensure(customVersion?.sequence===123&&customVersion.owner==="ab","custom action lost observed clipboard version");
 responses.validate_panel_context={sequence:999,owner:"cd"};responses.run_action="Clipboard changed or unavailable; result opened for manual copy";await click("Custom rule");
 ensure(nodes.get("status").textContent.includes("manual copy"),"custom copy fallback status missing");
 responses.run_action="Cancelled";await click("Custom rule");ensure(nodes.get("status").textContent==="Cancelled","custom cancellation falsely appeared successful");
 responses.run_action=null;await click("Custom rule");ensure(nodes.get("status").textContent.includes("result unavailable"),"unknown custom action response appeared successful");
 responses.run_action="Result copied to clipboard";
 ensure(calls.filter(c=>c.cmd==="run_action").at(-1).args.expectedVersion===null,"custom action accepted changed clipboard version");
 responses.validate_panel_context={sequence:123,owner:"ab"};
 const pin=[...nodes.values()].flatMap(n=>n.children).find(b=>b.textContent==="Pinned editor");ensure(pin,"pinned app missing");await pin.click();await settle();
 ensure(calls.some(c=>c.cmd==="quick_launch"&&c.args.id==="app-demo"&&c.args.expectedPin==="panel-pin-review"),"pinned app did not dispatch with reviewed identity");
 ensure(nodes.get("preview").hidden,"private preview visible by default");
 responses.panel_context={...context,context_stamp:"file",context:{...context.context,snapshot:{...snapshot,kind:"empty",has_files:true,image_available:true,sequence:456,preview:"1 file(s)"},builtins:[{id:"clipboard_files",label:"Copied files",value:""},{id:"clipboard_image",label:"Image tools",value:""},{id:"save_image",label:"Save image",value:""}],actions:[],quick_apps:[]},profile:{...context.profile,show_preview:true}};
 await api.poll();ensure(!nodes.get("preview").hidden&&nodes.get("preview").textContent==="1 file(s)","opt-in file preview missing");
 responses.run_builtin="Clipboard paths opened";await click("Copied files");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="clipboard_files"&&c.args.expectedContext==="file"),"file action lost clipboard sequence");
 ensure(nodes.get("status").textContent==="Clipboard paths opened","file utility opening acknowledgement missing");
 responses.run_builtin="Cancelled";await click("Image tools");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="clipboard_image"&&c.args.expectedContext==="file"),"image action lost clipboard sequence");
 ensure(nodes.get("status").textContent==="Cancelled","declining image batch replacement appeared successful");
 await click("Save image");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="save_image"&&c.args.expectedContext==="file"),"save action lost native clipboard identity");
 ensure(calls.filter(c=>c.cmd==="run_builtin").every(c=>Object.keys(c.args).sort().join(",")==="expectedContext,expectedVersion,id,value"),"a built-in trusted raw webview input");
 ensure(!calls.some(c=>["clipboard_paths","clipboard_image_tools","save_clipboard_image","context_images","shorten_url","explorer_paths"].includes(c.cmd)),"legacy built-in IPC still used");
 responses.panel_context={...context,context_stamp:"music",context:{...context.context,builtins:[],actions:[],quick_apps:[]},profile:{...context.profile,show_media:true},media:{media_available:true,microphone:{muted:false,device_token:"mic-a"},speaker:null,media:{app:"Player.App",title:"Song",artist:"Artist",playing:true,can_previous:false,can_play:true,can_pause:true,can_toggle:true,can_next:true}}};
 await api.poll();const widgets=nodes.get("widgets").children;
 ensure(!nodes.get("widgets").hidden&&widgets.filter(b=>!b.hidden).map(b=>b.textContent).join("|")==="Pause|Next","active media recommendations were not bounded");
 ensure(!widgets.some(b=>b.textContent==="Previous"),"unsupported media control shown");
 const next=widgets.find(b=>b.textContent==="Next");ensure(next,"supported media action missing");await next.click();await settle();
 ensure(calls.some(c=>c.cmd==="media_key"&&c.args.action==="next"&&c.args.expectedApp==="Player.App"),"media session identity not forwarded");
 await widgets.find(b=>b.textContent==="Pause").click();await settle();
 ensure(calls.some(c=>c.cmd==="media_key"&&c.args.action==="pause"&&c.args.expectedApp==="Player.App"),"Pause used toggle instead of explicit native action");
 responses.panel_context.media.media={...responses.panel_context.media.media,can_pause:false};
 await api.poll();ensure(nodes.get("widgets").children.some(b=>b.textContent==="Pause"),"toggle-only native session lost playback control");
 responses.panel_context.media.media={...responses.panel_context.media.media,can_toggle:false};
 await api.poll();ensure(!nodes.get("widgets").children.some(b=>b.textContent==="Pause"),"unsupported explicit pause shown");
 const mediaCalls=calls.filter(c=>c.cmd==="media_key").length;
 await next.click();await settle();ensure(calls.filter(c=>c.cmd==="media_key").length===mediaCalls,"obsolete detached media button dispatched action");
 responses.panel_context={...responses.panel_context,context_stamp:"music-with-context",context:{...context.context,builtins,actions:[],quick_apps:[]},media:{...responses.panel_context.media,media:{...responses.panel_context.media.media,can_pause:true}}};
 await api.poll();ensure(nodes.get("actions").children.filter(b=>!b.hidden).length===3&&nodes.get("widgets").children.filter(b=>!b.hidden).length===2,"combined recommendation rail exceeded five visible items");
 ensure(nodes.get("more").textContent==="More · 3","overflow count did not reflect live suggestions");
 responses.panel_context.profile={...responses.panel_context.profile,pinned_widgets:["playback","microphone","call_timer"],show_call:true,show_context_info:true};await api.poll();
 ensure(!nodes.get("kind").hidden&&nodes.get("kind").textContent==="Clipboard · Link · chrome"&&document.body.dataset.identityVisible==="true","context indicator did not respect opt-in");
 ensure(nodes.get("action-strip").children.indexOf(nodes.get("controls"))<nodes.get("action-strip").children.indexOf(nodes.get("actions"))&&nodes.get("action-strip").children.indexOf(nodes.get("widgets"))<nodes.get("action-strip").children.indexOf(nodes.get("actions")),"pinned rail visual/tab order mismatch");
 const toggle=nodes.get("widgets").children.find(b=>b.textContent==="Pause");toggle.focus();responses.panel_context={...responses.panel_context,media:{...responses.panel_context.media,media:{...responses.panel_context.media.media,playing:false}}};await api.poll();ensure(document.activeElement.textContent==="Play"&&!document.activeElement.hidden,"playback focus did not survive state change");
 ensure(!nodes.get("microphone").hidden&&!nodes.get("timer").hidden&&!nodes.get("controls").hidden,"pinned call controls not visible on first level");
 ensure(nodes.get("widgets").children.filter(n=>!n.hidden&&n.dataset.pin==="playback").length>=2&&nodes.get("actions").children.filter(n=>!n.hidden).length===5,"pinned playback consumed suggestion budget or disappeared");
 await nodes.get("tools").click();await nodes.get("tool-desktop").click();ensure(!nodes.get("microphone").hidden&&nodes.get("widgets").children.some(n=>!n.hidden&&n.dataset.pin==="playback"),"pinned controls disappeared when tools opened");await nodes.get("tools").click();
 responses.panel_context.profile={...responses.panel_context.profile,show_call:false,show_media:false};await api.poll();ensure(nodes.get("microphone").hidden&&nodes.get("timer").hidden&&!nodes.get("widgets").children.some(n=>n.dataset.pin==="playback"),"disabled widgets were exposed by pins");
 const disabledMic=calls.length;await nodes.get("microphone").click();ensure(calls.length===disabledMic,"hidden microphone dispatched");
 responses.panel_context={...context,context_stamp:"writing",context:{...context.context,snapshot:{...snapshot,text:" test ",kind:"text"},builtins:[{id:"ai",label:"Rewrite",value:"Rewrite clearly and concisely."},{id:"transform",label:"Trim whitespace",value:"trim"}],actions:[],quick_apps:[]}};
 await api.poll();await click("Rewrite");
 ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="ai"&&c.args.value==="Rewrite clearly and concisely."&&!("text" in c.args)),"AI preset not forwarded");
 responses.run_builtin="test";await click("Trim whitespace");ensure(calls.some(c=>c.cmd==="run_builtin"&&c.args.id==="transform"&&c.args.value==="trim"),"local text transform did not publish result");
 responses.panel_context={...context,context_stamp:"desktop",context:{...context.context,builtins:[],actions:[],quick_apps:[]},profile:{...context.profile,show_metrics:true,show_countdown:true,widget_order:["countdown","desktop","custom","files","call","clipboard","media","metrics"]},metrics:{cpu:25,memory_used:1073741824,memory_total:2147483648},countdown:{remaining:65,expired:false}};
 await api.poll();const widget=nodes.get("widgets").children;
 ensure(!widget.some(b=>b.textContent==="Windows history (Win+V)"),"optional Windows history shown by default");
 ensure(widget.some(b=>b.textContent==="CPU 25% · RAM 1.0/2.0 GiB"),"metrics widget missing");
 ensure(widget.some(b=>b.textContent==="1:05"),"countdown widget missing");
 ensure(widget[0].textContent==="1:05"&&widget.at(-1).dataset.widget==="metrics","custom widget placement ignored");
 responses.panel_context={...responses.panel_context,context:null,countdown:{remaining:64,expired:false}};
 await api.poll();ensure(nodes.get("widgets").children===widget,"countdown update replaced widget list");ensure(widget.some(b=>b.textContent==="1:04"),"countdown not updated");
 responses.panel_context={...responses.panel_context,countdown:{remaining:64,expired:false,paused:true}};
 await api.poll();ensure(nodes.get("widgets").children===widget&&widget.some(b=>b.textContent==="1:04 · Paused"),"paused countdown not reflected on panel");
 responses.panel_context={...responses.panel_context,countdown:{remaining:63,expired:false,paused:false}};
 await api.poll();ensure(widget.some(b=>b.textContent==="1:03"),"resumed countdown still marked paused");
 responses.panel_context={...context,context_stamp:"old",context:{...context.context,builtins:[{id:"copy",label:"Copy",value:""}]}};
 await api.poll();rejectContext=true;
 const copyCount=calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="copy").length;
 await click("Copy");
 ensure(calls.some(c=>c.cmd==="validate_panel_context"&&c.args.expected==="old"),"context guard not dispatched");
 ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="copy").length===copyCount,"stale context action executed");
 ensure(nodes.get("actions").children.length===0,"stale action buttons remain visible");
 return tally.count();
}
async function actionSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[];
 const rule={id:"rule",name:"Search",enabled:true,trigger:{type:"always"},action:{type:"copy",template:"{selection}"}};
 const manifest={schema:1,id:"test",name:"Test",version:"1",actions:[rule]};
 let failReload=false,pickerResult=null,holdExecutable=false,resolveExecutable,holdPreview=false,resolvePreview,holdImport=false,resolveImport,malformedImport=false,blockedStore=false,fullCatalog=false,malformedRule=false;
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});if(cmd==="get_extensions_editor"){if(failReload)throw Error("Extensions unavailable");return {actions:fullCatalog?Array.from({length:100},(_,i)=>({...rule,id:"rule-"+i})): [rule],plugins:[],token:"initial",persistence_available:!blockedStore};}if(cmd==="save_extensions")return "updated";if(cmd==="export_manifest")return true;if(cmd==="import_manifest")return holdImport?new Promise(r=>resolveImport=r):malformedImport?{...manifest,actions:[rule,rule]}:malformedRule?{...manifest,actions:[{...rule,action:{type:"program",executable:"C:/tool.exe",args:null}}]}:{...manifest,actions:[...manifest.actions]};if(cmd==="choose_action_executable")return holdExecutable?new Promise(r=>resolveExecutable=r):pickerResult;if(cmd==="preview_custom_rule"){if(holdPreview)return new Promise(r=>resolvePreview=r);return {matches:true,kind:"text",message:"Sample matches",plan:{text:args.sample.text}};}}}},confirm:()=>true};
 new Function("window","document",page.js)(window,document);await settle();
 await nodes.get("import").click();await settle();
 ensure(nodes.get("preview").textContent.includes('"id": "test"'),"manifest preview missing");
 ensure(!nodes.get("accept-import").hidden,"import approval not available");
 await nodes.get("accept-import").click();await settle();
 await nodes.get("save").click();await settle();
 const save=calls.filter(c=>c.cmd==="save_extensions").at(-1);
 ensure(save&&save.args.plugins[0].enabled===false,"new plugin imported enabled");
 ensure(save.args.expectedToken==="initial","extensions token missing");
 const enable=nodes.get("plugins").children[0].children.find(b=>b.textContent==="Enable");await enable.click();await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").at(-1).args.plugins[0].enabled===true,"plugin activation not saved");
 ensure(calls.filter(c=>c.cmd==="save_extensions").at(-1).args.expectedToken==="updated","extensions token not renewed");
 ensure(!calls.some(c=>c.cmd==="run_action"),"plugin executed during installation");
 await nodes.get("import").click();await settle();
 ensure(!nodes.get("accept-import").hidden,"pending preview unavailable");
 await nodes.get("plugins").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 ensure(nodes.get("accept-import").hidden&&nodes.get("cancel-import").hidden,"inspection left a different pending import actionable");
 await nodes.get("accept-import").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===2,"inspection unexpectedly saved an import");
 await nodes.get("rules").children[0].children.find(b=>b.textContent==="Edit").click();
 await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===2&&nodes.get("status").textContent.includes("action draft"),"saving silently ignored an unapplied rule edit");
 await nodes.get("cancel-edit").click();
 ensure(nodes.get("name").value===""&&nodes.get("template").value===""&&nodes.get("trigger").value==="always"&&nodes.get("action").value==="url","cancel edit did not restore form defaults");
 await nodes.get("import").click();await settle();await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===2&&nodes.get("status").textContent.includes("pending manifest"),"saving silently ignored pending manifest");
 await nodes.get("cancel-import").click();await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===3,"saving did not recover after cancelling draft");
 nodes.get("name").value="New action";await nodes.get("form").events.input();
 await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===3&&nodes.get("status").textContent.includes("action draft"),"new draft silently ignored");
 ensure(nodes.get("cancel-edit").textContent==="Clear draft","new draft has no clear button");
 await nodes.get("cancel-edit").click();
 ensure(nodes.get("name").value==="","clear draft did not reset the name");
 await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===4,"new draft could not be cleared");
 failReload=true;await nodes.get("reload-extensions").click();await settle();
 ensure(nodes.get("editor").disabled&&nodes.get("rules").children.length===0&&nodes.get("plugins").children.length===0,"failed reload retained stale extensions");
 await nodes.get("save").click();await settle();
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===4,"failed reload submitted stale extensions");
 failReload=false;await nodes.get("reload-extensions").click();await settle();
 ensure(!nodes.get("editor").disabled&&nodes.get("rules").children.length===1,"extensions editor did not recover");
 nodes.get("name").value="Source action";nodes.get("template").value="value";nodes.get("action").value="copy";nodes.get("trigger").value="source";
 await nodes.get("trigger").events.change();
 ensure(nodes.get("condition").disabled&&!nodes.get("source-condition").disabled&&!nodes.get("source-label").hidden,"source trigger editor controls incorrect");
 nodes.get("source-condition").value="clipboard";
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 let validated=calls.filter(c=>c.cmd==="validate_rule").at(-1).args.rule;
 ensure(validated.trigger.type==="source"&&validated.trigger.source==="clipboard","source trigger not serialized");
 const sourceRow=nodes.get("rules").children.find(li=>li.children[0].textContent.includes("Source action"));
 const obsoleteRemove=sourceRow.children.find(b=>b.textContent==="Remove");
 await sourceRow.children.find(b=>b.textContent==="Edit").click();
 ensure(nodes.get("trigger").value==="source"&&nodes.get("source-condition").value==="clipboard","source trigger edit did not restore value");
 nodes.get("trigger").value="has_image";await nodes.get("trigger").events.change();
 ensure(nodes.get("source-condition").disabled&&nodes.get("trigger-help").textContent.includes("raw image bytes"),"image trigger authority not explained");
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 validated=calls.filter(c=>c.cmd==="validate_rule").at(-1).args.rule;
 ensure(validated.trigger.type==="has_image"&&Object.keys(validated.trigger).length===1,"image trigger retained stale source condition");
 nodes.get("name").value="Path action";nodes.get("template").value="{files}";nodes.get("trigger").value="has_paths";await nodes.get("trigger").events.change();
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 validated=calls.filter(c=>c.cmd==="validate_rule").at(-1).args.rule;
 ensure(validated.trigger.type==="has_paths"&&Object.keys(validated.trigger).length===1,"file presence trigger not serialized");
 const before=nodes.get("rules").children.length;await obsoleteRemove.click();
 ensure(nodes.get("rules").children.length===before,"detached extension row removed a current rule");
 nodes.get("action").value="rpc";await nodes.get("action").events.change();
 ensure(!nodes.get("rpcmethod").disabled&&!nodes.get("args").disabled&&nodes.get("method").disabled&&nodes.get("template-label").textContent.includes(".exe"),"RPC builder exposed wrong controls");
 nodes.get("action").value="http";await nodes.get("action").events.change();
 ensure(!nodes.get("method").disabled&&nodes.get("rpcmethod").disabled&&nodes.get("args").disabled&&nodes.get("action-help").textContent.includes("POST"),"HTTP builder exposed wrong controls");
 nodes.get("action").value="copy";await nodes.get("action").events.change();
 ensure(nodes.get("method").disabled&&nodes.get("rpcmethod").disabled&&nodes.get("args").disabled,"copy builder exposed unrelated controls");
 nodes.get("rule-filter").value="Path action";await nodes.get("rule-filter").events.input();ensure(nodes.get("rules").children.length===1&&nodes.get("rules").children[0].children[0].textContent.includes("Path action"),"custom action filter did not match name");
 const filteredRemove=nodes.get("rules").children[0].children.find(b=>b.textContent==="Remove");nodes.get("rule-filter").value="";await nodes.get("rule-filter").events.input();const unfilteredCount=nodes.get("rules").children.length;await filteredRemove.click();ensure(nodes.get("rules").children.length===unfilteredCount,"detached filtered action removed a rule");
 nodes.get("action").value="program";await nodes.get("action").events.change();ensure(!nodes.get("choose-action-executable").hidden&&!nodes.get("choose-action-executable").disabled,"program picker not available");
 pickerResult="C:/Tools/tool.exe";await nodes.get("choose-action-executable").click();await settle();ensure(nodes.get("template").value===pickerResult,"picked executable not applied to draft");
 pickerResult=null;await nodes.get("choose-action-executable").click();await settle();ensure(nodes.get("template").value==="C:/Tools/tool.exe","cancelled picker erased executable draft");
 holdExecutable=true;const pendingExecutable=nodes.get("choose-action-executable").click();await settle();document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveExecutable("C:/obsolete.exe");await pendingExecutable;await settle();ensure(nodes.get("template").value==="C:/Tools/tool.exe","late picker changed draft after hide/reveal");
 nodes.get("action").value="url";await nodes.get("action").events.change();ensure(nodes.get("choose-action-executable").hidden&&nodes.get("choose-action-executable").disabled,"URL action exposed executable picker");
 nodes.get("name").value="Preview";nodes.get("template").value="{selection}";nodes.get("action").value="copy";nodes.get("trigger").value="always";nodes.get("sample-text").value="example & value";nodes.get("sample-source").value="selection";nodes.get("sample-app").value="editor.exe";nodes.get("sample-files").value="";
 const beforePreview=calls.length;await nodes.get("test-rule").click();await settle();const previewCalls=calls.slice(beforePreview);
 ensure(previewCalls.length===1&&previewCalls[0].cmd==="preview_custom_rule"&&previewCalls[0].args.sample.text==="example & value"&&previewCalls[0].args.rule.action.template==="{selection}","preview did not use only draft and explicit sample");
 ensure(nodes.get("sample-result").textContent.includes("example & value"),"preview result not displayed");
 await nodes.get("sample-text").events.input();ensure(nodes.get("sample-result").textContent==="","old sample result survived input change");
 await nodes.get("test-rule").click();await settle();
 ensure(nodes.get("sample-result").textContent.includes("Matches"),"sample preview unavailable before form edit");
 nodes.get("template").value="updated {selection}";await nodes.get("form").events.input();
 ensure(nodes.get("sample-result").textContent==="","form dirty listener replaced preview invalidation listener");
 holdPreview=true;const changedSample=nodes.get("test-rule").click();await settle();nodes.get("sample-text").value="new sample";await nodes.get("sample-text").events.input();resolvePreview({matches:true,kind:"text",message:"obsolete sample"});await changedSample;await settle();ensure(nodes.get("sample-result").textContent==="","old preview survived changed sample");
 const pendingPreview=nodes.get("test-rule").click();await settle();document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolvePreview({matches:true,kind:"text",message:"obsolete sample"});await pendingPreview;await settle();ensure(nodes.get("sample-result").textContent==="","obsolete sample preview published after visibility change");
 holdImport=true;const importing=nodes.get("import").click();await settle();document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveImport(manifest);await importing;await settle();holdImport=false;
 ensure(nodes.get("accept-import").hidden&&nodes.get("preview").textContent==="","late import restored stale review after visibility change");
 await nodes.get("import").click();await settle();ensure(!nodes.get("accept-import").hidden,"import did not recover after visibility change");
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();ensure(nodes.get("accept-import").hidden&&nodes.get("preview").textContent==="","hidden editor retained pending manifest approval");
 await nodes.get("cancel-edit").click();ensure(nodes.get("name").value===""&&nodes.get("template").value==="","cancel did not clear action draft");
 const originalCount=nodes.get("rules").children.length,firstRow=nodes.get("rules").children[0],firstLabel=firstRow.children[0].textContent;
 await firstRow.children.find(b=>b.textContent==="Duplicate").click();await settle();
 ensure(nodes.get("rules").children.length===originalCount+1&&nodes.get("rules").children[1].children[0].textContent===firstLabel+" (disabled)","duplicated rule was not inserted disabled");
 holdPreview=false;const duplicate=nodes.get("rules").children[1];await duplicate.children.find(b=>b.textContent==="Edit").click();await nodes.get("test-rule").click();await settle();
 ensure(calls.filter(c=>c.cmd==="preview_custom_rule").at(-1).args.rule.enabled===true&&nodes.get("sample-result").textContent.includes("Testing disabled draft"),"disabled duplicate could not be tested safely");
 await nodes.get("cancel-edit").click();ensure(nodes.get("name").value===""&&nodes.get("template").value==="","cancel did not clear action draft");
 ensure(nodes.get("rules").children[1].children[0].textContent.endsWith("(disabled)"),"preview activated disabled rule");
 await nodes.get("rules").children[1].children.find(b=>b.textContent==="Up").click();await settle();
 ensure(nodes.get("rules").children[0].children[0].textContent.endsWith("(disabled)"),"rule reorder did not change panel order");
 nodes.get("rule-filter").value="Search";await nodes.get("rule-filter").events.input();
 ensure(nodes.get("rules").children.every(li=>li.children.find(b=>b.textContent==="Up").disabled&&li.children.find(b=>b.textContent==="Down").disabled),"filtered list offered ambiguous ordering");
 nodes.get("rule-filter").value="";await nodes.get("rule-filter").events.input();
 await nodes.get("save").click();await settle();
 const reordered=calls.filter(c=>c.cmd==="save_extensions").at(-1).args.actions;
 ensure(reordered[0].enabled===false&&reordered[1].id==="rule"&&reordered[0].id!=="rule"&&JSON.stringify(reordered[0].action)===JSON.stringify(reordered[1].action),"duplicate/reorder not persisted with independent identity");
 const beforeExport=calls.filter(c=>c.cmd==="export_manifest").length,saveCount=calls.filter(c=>c.cmd==="save_extensions").length;
 ensure(nodes.get("export-custom").disabled,"empty export selection offered save");
 await nodes.get("export-all").click();ensure(nodes.get("export-count").textContent===reordered.length+" selected","export selection omitted rules");
 const check=nodes.get("export-rules").children[0].children[0].children[0];
 check.checked=false;await check.events.change();
 nodes.get("export-id").value="bad id";nodes.get("export-name").value="My tools";nodes.get("export-version").value="1.0.0";
 await nodes.get("export-custom").click();ensure(calls.filter(c=>c.cmd==="export_manifest").length===beforeExport,"invalid manifest identity reached native export");
 nodes.get("export-id").value="my-tools";await nodes.get("export-custom").click();await settle();
 const exported=calls.filter(c=>c.cmd==="export_manifest").at(-1).args.manifest;
 ensure(exported.schema===1&&exported.enabled===false&&exported.id==="my-tools"&&exported.actions.length===reordered.length-1&&exported.actions[0].id===reordered[1].id,"export lost reviewed selection or order");
 ensure(calls.filter(c=>c.cmd==="save_extensions").length===saveCount&&!calls.some(c=>c.cmd==="run_action"),"export saved settings or executed action");
 await nodes.get("export-clear").click();ensure(nodes.get("export-custom").disabled&&nodes.get("export-count").textContent==="0 selected","clear export selection left action enabled");
 check.checked=true;await check.events.change();ensure(nodes.get("export-count").textContent==="0 selected"&&nodes.get("export-custom").disabled,"detached export checkbox changed cleared selection");
 const staleRule=nodes.get("rules").children[0].children.find(b=>b.textContent==="Remove");
 const count=nodes.get("rules").children.length;const hiddenCalls=calls.length;
 document.hidden=true;document.events.visibilitychange();await nodes.get("save").click();await nodes.get("import").click();await nodes.get("form").events.submit({preventDefault(){}});
 ensure(nodes.get("editor").hidden&&calls.length===hiddenCalls,"hidden extensions editor remained actionable");
 document.hidden=false;document.events.visibilitychange();await staleRule.click();
 ensure(!nodes.get("editor").hidden&&nodes.get("rules").children.length===count,"obsolete extension row survived visibility transition");
 malformedImport=true;await nodes.get("import").click();await settle();ensure(nodes.get("accept-import").hidden&&nodes.get("status").textContent.includes("Invalid plugin"),"malformed import offered approval");malformedImport=false;
 malformedRule=true;await nodes.get("import").click();await settle();ensure(nodes.get("accept-import").hidden&&nodes.get("status").textContent.includes("Invalid plugin"),"malformed rule arguments offered import approval");malformedRule=false;
 await nodes.get("import").click();await nodes.get("accept-import").click();await settle();
 const priorRules=nodes.get("rules").children.length;
 await nodes.get("plugins").children[0].children.find(b=>b.textContent==="Copy actions").click();
 ensure(nodes.get("rules").children.length===priorRules+1&&nodes.get("rules").children.at(-1).children[0].textContent.endsWith("(disabled)"),"plugin copy not independently disabled");
 await nodes.get("save").click();await settle();
 const savedCopy=calls.filter(c=>c.cmd==="save_extensions").at(-1).args;
 ensure(savedCopy.actions.at(-1).id!=="rule"&&savedCopy.actions.at(-1).enabled===false&&savedCopy.plugins[0].actions[0].enabled===true,"plugin copy altered original or reused ID");
 blockedStore=true;await nodes.get("reload-extensions").click();await settle();ensure(nodes.get("editor").disabled&&nodes.get("status").textContent.includes("repair the file"),"unavailable settings store left extensions editable");blockedStore=false;
 fullCatalog=true;await nodes.get("reload-extensions").click();await settle();nodes.get("name").value="extra";nodes.get("template").value="extra";nodes.get("action").value="copy";nodes.get("trigger").value="always";
 const beforeLimit=calls.filter(c=>c.cmd==="validate_rule").length;await nodes.get("form").events.submit({preventDefault(){}});await settle();ensure(calls.filter(c=>c.cmd==="validate_rule").length===beforeLimit&&nodes.get("rules").children.length===100,"extension limit allowed an unsavable catalog");
 return tally.count();
}
async function historySmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[],intervals=[];
 let clock=1000*1000;
 class TestDate extends Date{static now(){return clock;}}
 let revision="1",rows=[{id:1,kind:"text",preview:"first",copied_at:1}],enabled=true,hold=false,pending,holdSearch=false,pendingSearch,failEntries=false,failDetail=false,failRevision=false,finishDelete,failCopy=false,malformedDetail=false,truncatedDetail=false,holdMainDetail=false,finishMainDetail;
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
   if(cmd==="history_revision"){if(failRevision)throw Error("revision unavailable");return revision;}
   if(cmd==="history_entries"){if(failEntries)throw Error("temporary read error");if(hold)return new Promise(r=>pending=r);return rows;}
   if(cmd==="history_available")return true;
   if(cmd==="history_enabled")return enabled;
   if(cmd==="set_history_enabled"){enabled=args.enabled;hold=false;revision="5";}
   if(cmd==="history_policy")return {max_items:100,retention_days:7,max_megabytes:64};
   if(cmd==="history_search"){if(holdSearch)return new Promise(r=>pendingSearch=r);return rows.filter(r=>r.id===1);}
   if(cmd==="history_remove"||cmd==="history_clear")return new Promise((_resolve,reject)=>finishDelete=reject);
   if(cmd==="history_copy"){if(failCopy)throw Error("item removed");return;}
   if(cmd==="history_detail"){if(holdMainDetail)await new Promise(r=>finishMainDetail=r);if(failDetail)throw Error("missing item");if(malformedDetail)return {text:"private",files:[],formats:null};return {text:"first",files:[],formats:["Text"],thumbnail:null,image_error:null,can_copy_text:true,can_copy_paths:false,preview_truncated:truncatedDetail};}
 }}},confirm:()=>true};
 new Function("window","document","setInterval","Date",page.js)(window,document,fn=>intervals.push(fn),TestDate);await settle();
 ensure(nodes.get("entries").children.length===1,"initial history missing");
 const reads=calls.filter(c=>c.cmd==="history_entries").length;
 await intervals[0]();await settle();ensure(calls.filter(c=>c.cmd==="history_entries").length===reads,"unchanged revision reread database");
 const inspect=nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect");
 await inspect.click();await settle();ensure(!nodes.get("detail").hidden,"detail unavailable");
 ensure(!nodes.get("detail-copy-text").disabled&&nodes.get("detail-copy-paths").disabled,"history detail did not advertise available representations");
 truncatedDetail=true;await inspect.click();await settle();ensure(nodes.get("detail-limit").textContent.includes("Preview shortened")&&!nodes.get("detail-copy-text").disabled,"shortened preview disabled exact native copy or hid truncation");truncatedDetail=false;
 await nodes.get("close-detail").click();ensure(nodes.get("detail-limit").textContent==="","closed preview retained truncation status");await inspect.click();await settle();
 await nodes.get("detail-copy-text").click();await settle();
 ensure(calls.some(c=>c.cmd==="history_copy"&&c.args.id===1&&c.args.mode==="plain_text")&&!calls.some(c=>c.cmd==="copy_text"),"detail copied preview instead of native record");
 failCopy=true;await nodes.get("detail-copy-text").click();await settle();
 ensure(nodes.get("detail").hidden&&nodes.get("detail-copy-text").disabled,"failed detail copy retained obsolete item");
 failCopy=false;await inspect.click();await settle();
 failDetail=true;await inspect.click();await settle();
 ensure(nodes.get("detail").hidden&&nodes.get("detail-text").textContent==="","failed inspection retained previous private detail");
 failDetail=false;malformedDetail=true;await inspect.click();await settle();
 ensure(nodes.get("detail").hidden&&nodes.get("detail-copy-text").disabled&&nodes.get("detail-text").textContent==="","malformed detail partially published private data");
 malformedDetail=false;await inspect.click();await settle();
 const beforePolicy=calls.filter(c=>c.cmd==="save_history_policy").length;nodes.get("retention-days").value="0";await nodes.get("retention").events.submit({preventDefault(){}});await settle();
 ensure(calls.filter(c=>c.cmd==="save_history_policy").length===beforePolicy&&nodes.get("entries").children.length===1,"invalid retention discarded rows or reached backend");
 nodes.get("retention-days").value="7";
 revision="2";rows=[];await intervals[0]();await settle();
 ensure(nodes.get("detail").hidden,"deleted item still visible");ensure(nodes.get("entries").children.length===0,"deleted item not removed");
 document.hidden=true;revision="3";await intervals[0]();await settle();
 ensure(calls.filter(c=>c.cmd==="history_entries").length===reads+1,"hidden window reread database");
 document.hidden=false;rows=[{id:1,kind:"text",preview:"first",copied_at:1}];
 nodes.get("search").value="content beyond preview";await nodes.get("full-search").click();await settle();
 ensure(calls.some(c=>c.cmd==="history_search"&&c.args.query==="content beyond preview"),"full history search not dispatched");
 ensure(nodes.get("entries").children.length===1,"full search incorrectly filtered by preview");
 ensure(String(nodes.get("max-items").value)==="100","retention limits not loaded");
 nodes.get("search").value="";await nodes.get("search").events.input();await settle();
 revision="4";hold=true;const delayed=intervals[0]();await settle();
 ensure(!nodes.get("enabled").disabled,"background history read blocked recording control");
 nodes.get("enabled").checked=false;await nodes.get("enabled").events.change();await settle();
 ensure(calls.some(c=>c.cmd==="set_history_enabled"&&!c.args.enabled),"recording opt-out ignored during background read");
 pending([{id:9,kind:"text",preview:"stale",copied_at:1}]);await delayed;await settle();
 ensure(nodes.get("entries").children.length===1&&nodes.get("entries").children[0].children[0].textContent.includes("first"),"obsolete history read replaced new data");
 ensure(!nodes.get("enabled").checked,"obsolete history read re-enabled recording indicator");
 nodes.get("enabled").checked=true;await nodes.get("enabled").events.change();await settle();
 holdSearch=true;nodes.get("search").value="long";const searching=nodes.get("full-search").click();await settle();
 ensure(nodes.get("entries").children.length===0,"pending search exposed rows from previous query");
 ensure(!nodes.get("enabled").disabled,"explicit search blocked opt-out");
 nodes.get("enabled").checked=false;await nodes.get("enabled").events.change();await settle();
 ensure(calls.filter(c=>c.cmd==="set_history_enabled").at(-1).args.enabled===false,"explicit search prevented opt-out");
 holdSearch=false;pendingSearch([{id:9,kind:"text",preview:"stale",copied_at:1}]);await searching;await settle();
 await intervals[0]();await settle();
 ensure(!nodes.get("enabled").checked&&nodes.get("entries").children[0].children[0].textContent.includes("first"),"late search changed recording or history state");
 nodes.get("search").value="";await nodes.get("search").events.input();await settle();
 failEntries=true;await nodes.get("refresh").click();await settle();
 ensure(nodes.get("entries").children.length===0,"failed manual refresh retained entries");
 failEntries=false;await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===1,"same-revision recovery did not retry failed read");
 await nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 failRevision=true;await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("detail").hidden,"failed revision read exposed obsolete history");
 ensure(nodes.get("enabled").disabled,"unknown state allowed opt-in");
 failRevision=false;await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===1&&!nodes.get("enabled").disabled,"revision recovery did not restore history controls");
 nodes.get("enabled").checked=true;await nodes.get("enabled").events.change();await settle();
 failRevision=true;await intervals[0]();await settle();
 ensure(!nodes.get("enabled").disabled,"revision failure prevented opt-out");
 nodes.get("enabled").checked=false;await nodes.get("enabled").events.change();await settle();
 ensure(calls.filter(c=>c.cmd==="set_history_enabled").at(-1).args.enabled===false,"opt-out failed during IPC read failure");
 failRevision=false;
 await intervals[0]();await settle();
 await nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 const remove=nodes.get("entries").children[0].children.find(b=>b.textContent==="Delete").click();await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("detail").hidden&&nodes.get("detail-text").textContent==="","pending deletion exposed stale detail");
 finishDelete(Error("delete acknowledgement lost"));await remove;await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("status").textContent.includes("acknowledgement lost"),"failed deletion restored unverified data");
 await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===1,"same-revision deletion recovery did not reload");
 await nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 const clearing=nodes.get("clear").click();await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("detail").hidden&&nodes.get("detail-text").textContent==="","pending clear exposed old history");
 rows=[];finishDelete(Error("clear acknowledgement lost"));await clearing;await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("status").textContent.includes("acknowledgement lost"),"failed clear exposed unverified history");
 await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===0,"clear recovery restored deleted records");
 // Hidden pages must not retain or restore private state, even with IPC in flight.
 rows=[{id:12,kind:"text",preview:"private row",copied_at:1}];revision="visible";
 await intervals[0]();await settle();
 const prior=nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect");
 await prior.click();await settle();ensure(!nodes.get("detail").hidden,"visibility test detail unavailable");
 nodes.get("search").value="private row";document.hidden=true;document.events.visibilitychange();await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("detail").hidden&&nodes.get("detail-text").textContent==="","hidden history retained private rows or detail");
 ensure(nodes.get("search").value===""&&nodes.get("formats").textContent==="","hidden history retained private search or formats");
 const beforeHidden=calls.length;await prior.click();await settle();ensure(calls.length===beforeHidden,"hidden detached history row dispatched IPC");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("entries").children.length===1&&!nodes.get("enabled").disabled,"visible history did not recover");
 revision="late";hold=true;const pendingHidden=intervals[0]();await settle();
 document.hidden=true;document.events.visibilitychange();pending([{id:88,kind:"text",preview:"late secret",copied_at:1}]);await pendingHidden;await settle();hold=false;
 ensure(nodes.get("entries").children.length===0,"late hidden history read restored private rows");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("entries").children.length===1&&nodes.get("entries").children[0].children[0].textContent.includes("private row"),"visible history failed to reload current rows");
 rows=[{id:12,kind:"text",preview:"private row",copied_at:1},{id:13,kind:"files",preview:"C:/file.txt",copied_at:1},{id:14,kind:"image",preview:"Image",copied_at:1}];revision="types";await intervals[0]();await settle();
 const oldCopy=nodes.get("entries").children[0].children.find(b=>b.textContent==="Copy");
 await nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 nodes.get("kind-filter").value="files";await nodes.get("kind-filter").events.change();
 ensure(nodes.get("visible-count").textContent==="1 shown"&&nodes.get("entries").children[0].children[0].textContent.includes("C:/file.txt")&&nodes.get("detail").hidden,"type filter did not hide unrelated rows and detail");
 const beforeFilter=calls.filter(c=>c.cmd==="history_copy").length;await oldCopy.click();await settle();ensure(calls.filter(c=>c.cmd==="history_copy").length===beforeFilter,"detached history row copied an excluded item");
 nodes.get("search").value="missing";await nodes.get("search").events.input();ensure(nodes.get("visible-count").textContent==="0 shown","type and text filters did not combine");
 nodes.get("search").value="";await nodes.get("search").events.input();nodes.get("kind-filter").value="all";await nodes.get("kind-filter").events.change();ensure(nodes.get("visible-count").textContent==="3 shown","clear filters did not restore displayed rows");
 rows=Array.from({length:120},(_,i)=>({id:i+1,kind:"text",preview:"entry "+i,copied_at:1}));revision="many";await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===50&&!nodes.get("show-more").hidden&&nodes.get("visible-count").textContent==="50 shown / 120","history did not bound initial rendering");
 await nodes.get("show-more").click();ensure(nodes.get("entries").children.length===100,"history expansion did not preserve order");
 await nodes.get("show-more").click();ensure(nodes.get("entries").children.length===120&&nodes.get("show-more").hidden,"history expansion did not reach end");
 nodes.get("search").value="entry 11";await nodes.get("search").events.input();ensure(nodes.get("entries").children.length===11,"filter failed across non-rendered rows");
 nodes.get("search").value="";await nodes.get("search").events.input();ensure(nodes.get("entries").children.length===50,"filter reset did not restore rendering limit");
 failCopy=true;await nodes.get("entries").children[0].children.find(b=>b.textContent==="Copy").click();await settle();ensure(!nodes.get("entries").children[0].children[0].textContent.endsWith("entry 0"),"failed copy retained unverified row");failCopy=false;
 await intervals[0]();await settle();await nodes.get("entries").children[0].children.find(b=>b.textContent==="Copy").click();await settle();ensure(nodes.get("status").textContent==="Original clipboard formats copied","original format copy outcome missing");
 // An old read can complete successfully after a retention/deletion
 // transaction advanced the native revision. Never republish its rows.
 revision="snapshot-start";hold=true;const superseded=intervals[0]();await settle();
 revision="snapshot-new";rows=[{id:201,kind:"text",preview:"new record",copied_at:1}];
 hold=false;pending([{id:200,kind:"text",preview:"obsolete record",copied_at:1}]);await superseded;await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("detail").hidden,"superseded history snapshot was published");
 await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===1&&nodes.get("entries").children[0].children[0].textContent.includes("new record"),"history revision retry failed");
 revision="snapshot-next";rows=[{id:202,kind:"text",preview:"x".repeat(182),copied_at:1}];await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("status").textContent.includes("Invalid history rows"),"oversized history preview was published");
 rows=[{id:203,kind:"text",preview:"current record",copied_at:1}];await intervals[0]();await settle();
 ensure(nodes.get("entries").children.length===1,"valid rows did not recover after malformed preview");
 holdMainDetail=true;const oldInspection=nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 revision="snapshot-delete";rows=[];holdMainDetail=false;finishMainDetail();await oldInspection;await settle();
 ensure(nodes.get("entries").children.length===0&&nodes.get("detail").hidden&&nodes.get("detail-text").textContent==="","old inspected content was republished after deletion");
 const broken=mockDom(page.html),brokenCalls=[];
 const brokenWindow={__TAURI__:{core:{invoke:async(cmd,args)=>{brokenCalls.push({cmd,args});
  if(cmd==="clipboard_enabled")throw Error("capture state inaccessible");
  if(cmd==="history_revision")return "1";
  if(cmd==="history_available")return true;
  if(cmd==="history_enabled")return true;
  if(cmd==="history_entries")throw Error("database inaccessible");
  if(cmd==="history_policy")return {max_items:100,retention_days:7,max_megabytes:64};
 }}},confirm:()=>true};
 new Function("window","document","setInterval","Date",page.js)(brokenWindow,broken.document,()=>0,TestDate);await settle();
 ensure(broken.nodes.get("enabled").checked&&!broken.nodes.get("enabled").disabled,"database or capture-state error prevented opt-out");
 ensure(broken.nodes.get("capture-state").textContent.includes("unavailable"),"capture error displayed as a known state");
 ensure(String(broken.nodes.get("max-items").value)==="100","database error prevented retention settings load");
 broken.nodes.get("enabled").checked=false;await broken.nodes.get("enabled").events.change();await settle();
 ensure(brokenCalls.some(c=>c.cmd==="set_history_enabled"&&!c.args.enabled),"database error blocked recording command");
 const unavailable=mockDom(page.html),unavailableCalls=[];
 let nativeCounter=0,holdNative=false,finishNative;
 const unavailableWindow={__TAURI__:{core:{invoke:async(cmd,args)=>{unavailableCalls.push({cmd,args});
  if(cmd==="history_available")return false;
  if(cmd==="history_revision")return "0";
  if(cmd==="native_history_entries"){const view={token:String(++nativeCounter),items:[{id:"windows",preview:"independent"}]};if(holdNative)await new Promise(r=>finishNative=r);return view;}
  if(cmd==="native_history_hide")return true;
 }}},confirm:()=>true};
 new Function("window","document","setInterval","Date",page.js)(unavailableWindow,unavailable.document,()=>0,TestDate);await settle();
 ensure(unavailable.nodes.get("enabled").disabled&&unavailable.nodes.get("save-limits").disabled,"unavailable store left mutation controls active");
 ensure(!unavailableCalls.some(c=>c.cmd==="history_entries"||c.cmd==="history_policy"),"unavailable store was queried");
 await unavailable.nodes.get("native-load").click();await settle();
 ensure(!unavailableCalls.some(c=>c.cmd==="native_history_entries"),"collapsed Windows history started a native read");
 unavailable.nodes.get("native-section").open=true;
 await unavailable.nodes.get("native-load").click();await settle();
 ensure(unavailable.nodes.get("native-items").children.length===1,"unavailable local store blocked native history");
 const nativeCopy=unavailable.nodes.get("native-items").children[0].children[1];
 await unavailable.nodes.get("native-hide").click();await settle();
 ensure(unavailable.nodes.get("native-items").children.length===0,"native preview hide retained private content");
 ensure(unavailableCalls.some(c=>c.cmd==="native_history_hide"&&c.args.token==="1"),"native preview was only hidden in UI, not revoked");
 await nativeCopy.click();await settle();
 ensure(!unavailableCalls.some(c=>c.cmd==="native_history_restore"),"hidden native preview remained actionable");
 await unavailable.nodes.get("native-load").click();await settle();
 ensure(unavailable.nodes.get("native-items").children.length===1,"native preview could not reload");
 await unavailable.nodes.get("native-items").children[0].children[1].click();await settle();
 ensure(unavailableCalls.some(c=>c.cmd==="native_history_restore"&&c.args.id==="windows"&&c.args.token==="2"),"Windows restore not bound to current preview");
 holdNative=true;const pendingNative=unavailable.nodes.get("native-load").click();await settle();
 await unavailable.nodes.get("native-hide").click();finishNative();await pendingNative;await settle();
 ensure(unavailable.nodes.get("native-items").children.length===0,"late native preview restored hidden content");
 ensure(unavailableCalls.some(c=>c.cmd==="native_history_hide"&&c.args.token==="3"),"late native preview was not revoked");
 holdNative=false;await unavailable.nodes.get("native-load").click();await settle();
 unavailable.document.hidden=true;unavailable.document.events.visibilitychange();await settle();
 ensure(unavailable.nodes.get("native-items").children.length===0&&unavailableCalls.some(c=>c.cmd==="native_history_hide"&&c.args.token==="4"),"hidden history did not revoke Windows preview");
 unavailable.document.hidden=false;unavailable.document.events.visibilitychange();await settle();await unavailable.nodes.get("native-load").click();await settle();
 unavailable.nodes.get("native-section").open=false;await unavailable.nodes.get("native-items").children[0].children[1].click();await settle();
 ensure(unavailableCalls.filter(c=>c.cmd==="native_history_restore").length===1,"collapsed section restored clipboard before toggle event");
 await unavailable.nodes.get("native-section").events.toggle();await settle();
 ensure(unavailable.nodes.get("native-items").children.length===0&&unavailableCalls.some(c=>c.cmd==="native_history_hide"&&c.args.token==="5"),"collapsed Windows history retained native preview");
 const recovery=mockDom(page.html),recoveryCalls=[],recoveryIntervals=[];
 let availableFails=true,policyFails=true,saveFails=true,policy={max_items:75,retention_days:3,max_megabytes:32},finishSave,holdSave=false,holdDetail=false,finishDetail,copiedAt=1;
 const recoveryWindow={__TAURI__:{core:{invoke:async(cmd,args)=>{recoveryCalls.push({cmd,args});
   if(cmd==="history_available"){if(availableFails)throw Error("IPC unavailable");return true;}
   if(cmd==="history_revision")return "1";
   if(cmd==="history_enabled")return true;
   if(cmd==="history_entries")return [{id:9,kind:"text",preview:"retention-sensitive",copied_at:copiedAt}];
   if(cmd==="history_detail"){if(holdDetail)await new Promise(r=>finishDetail=r);return {text:"retention-sensitive",files:[],formats:["Text"],thumbnail:null,image_error:null,can_copy_text:true,can_copy_paths:false,preview_truncated:false};}
   if(cmd==="history_policy"){if(policyFails)throw Error("policy unavailable");return policy;}
   if(cmd==="save_history_policy"){policy=args.policy;if(holdSave)await new Promise(r=>finishSave=r);if(saveFails)throw Error("cleanup failed");}
 }}},confirm:()=>true};
 new Function("window","document","setInterval","Date",page.js)(recoveryWindow,recovery.document,fn=>recoveryIntervals.push(fn),TestDate);await settle();
 ensure(recovery.nodes.get("save-limits").disabled,"initial IPC failure enabled retention save");
 availableFails=false;await recoveryIntervals[0]();await settle();
 ensure(recovery.nodes.get("save-limits").disabled&&!recovery.nodes.get("enabled").disabled,"unknown policy allowed save or blocked opt-out");
 await recovery.nodes.get("retention").events.submit({preventDefault(){}});await settle();
 ensure(!recoveryCalls.some(c=>c.cmd==="save_history_policy"),"unloaded retention submitted");
 policyFails=false;await recoveryIntervals[0]();await settle();
 ensure(!recovery.nodes.get("save-limits").disabled&&String(recovery.nodes.get("max-items").value)==="75","same-revision policy recovery failed");
 recovery.nodes.get("max-items").value="40";
 await recoveryIntervals[0]();await settle();
 ensure(String(recovery.nodes.get("max-items").value)==="40","ordinary poll overwrote unsaved limits");
 availableFails=true;await recovery.nodes.get("refresh").click();await settle();
 availableFails=false;await recoveryIntervals[0]();await settle();
 ensure(String(recovery.nodes.get("max-items").value)==="40"&&!recovery.nodes.get("save-limits").disabled,"temporary history failure discarded unchanged retention draft");
 await recovery.nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 ensure(!recovery.nodes.get("detail").hidden,"retention test detail not loaded");
 holdSave=true;const saving=recovery.nodes.get("retention").events.submit({preventDefault(){}});await settle();
 ensure(recovery.nodes.get("entries").children.length===0&&recovery.nodes.get("detail").hidden&&recovery.nodes.get("detail-text").textContent==="","pending retention cleanup retained old private data");
 finishSave();await saving;await settle();
 ensure(String(recovery.nodes.get("max-items").value)==="40"&&!recovery.nodes.get("save-limits").disabled&&recovery.nodes.get("status").textContent.includes("cleanup failed"),"partial persistence not reconciled");
 ensure(recovery.nodes.get("entries").children.length===0&&recovery.nodes.get("detail").hidden,"failed retention cleanup exposed old rows");
 holdSave=false;saveFails=false;await recoveryIntervals[0]();await settle();
 ensure(recovery.nodes.get("entries").children.length===1,"successful history read after failed cleanup did not recover");
 await recovery.nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 clock=(1+3*86400)*1000;
 await recoveryIntervals[0]();await settle();
 ensure(recovery.nodes.get("entries").children.length===1&&!recovery.nodes.get("detail").hidden,"exact retention boundary expired too early");
 clock+=1000;
 const expiryRead=recoveryCalls.filter(c=>c.cmd==="history_entries").length;
 const expiry=recoveryIntervals[0]();
 ensure(recovery.nodes.get("entries").children.length===0&&recovery.nodes.get("detail").hidden&&recovery.nodes.get("detail-text").textContent==="","expired private data remained visible before read");
 await expiry;await settle();
 ensure(recoveryCalls.filter(c=>c.cmd==="history_entries").length===expiryRead+1,"expiry with unchanged revision did not revalidate storage");
 ensure(recovery.nodes.get("entries").children.length===0,"late expired database response restored private preview");
 // A detail read can already be in progress when its row crosses the TTL.
 copiedAt=Math.floor(clock/1000);await recoveryIntervals[0]();await settle();
 ensure(recovery.nodes.get("entries").children.length===1,"fresh record did not recover after expiry");
 holdDetail=true;
 const inspecting=recovery.nodes.get("entries").children[0].children.find(b=>b.textContent==="Inspect").click();await settle();
 ensure(typeof finishDetail==="function","detail request was not pending");
 clock+=(3*86400+1)*1000;
 await recoveryIntervals[0]();
 ensure(recovery.nodes.get("entries").children.length===0&&recovery.nodes.get("detail").hidden,"pending detail prevented expiry");
 finishDetail();await inspecting;await settle();
 ensure(recovery.nodes.get("detail").hidden&&recovery.nodes.get("detail-text").textContent==="","late detail response restored expired data");
 return tally.count();
}
async function settingsSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[],clone=v=>JSON.parse(JSON.stringify(v));
 const flags=["enabled","autohide","reserve_space","show_media","show_clipboard","show_context","show_call","show_clock","show_desktop","show_files","context_first","prefer_selection","show_quick_apps","show_preview","show_windows_history","show_metrics","show_countdown","show_context_info","show_brand"];
 const profile={...Object.fromEntries(flags.map(x=>[x,true])),pinned_widgets:[],edge:"bottom",thickness:92,theme:"dark",accent:"blue",density:"comfortable",surface:"glass",widget_order:["desktop","custom","files","call","clipboard","media","metrics","countdown"]};
 profile.autohide=false;profile.reserve_space=false;
 const value={mode:"independent",default_profile:profile,profiles:{},translation_language:"ru",browser:"",terminal_directory:"",shortener:"is_gd",shortcut:"Ctrl+Alt+Space",clipboard_on_startup:false,selection_on_startup:true,excluded_apps:[],disabled_builtin_groups:[],extra_translation_languages:[]};
 let token="first",fail=false,persistence=true,failDiagnostics=false,failLoad=false,pickerResult=null,pickerFailure=false,pickerResolve=null,holdDiagnostics=false,resolveDiagnostics,monitorInventory=null,holdDisplays=false,resolveDisplays,malformed=false,holdSave=false,resolveSave;
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
   if(cmd==="get_settings_editor")return {value:{...clone(value),...(malformed?{default_profile:{}}:{}),ai:{endpoint:"private"},actions:[{secret:"private"}],quick_apps:[]},token,persistence_available:persistence};
   if(cmd==="display_info"){if(failLoad)throw Error("display inventory unavailable");if(holdDisplays)return new Promise(r=>resolveDisplays=r);return monitorInventory??[{id:"panel-test",name:"Display",x:-1920,y:-100,width:1920,height:1080,work_x:-1920,work_y:-100,work_width:1920,work_height:1040,scale:1.5,focused:true,panel_status:"visible"}];}
   if(cmd==="save_settings"){if(fail)throw Error("Panel settings changed elsewhere");if(holdSave)return new Promise(r=>resolveSave=r);return "next";}
   if(cmd==="choose_setting_path"){if(pickerFailure)throw Error("Path picker unavailable");if(pickerResult==="pending")return new Promise(r=>pickerResolve=r);return pickerResult;}
   if(cmd==="diagnostics"){if(holdDiagnostics)return new Promise(r=>resolveDiagnostics=r);if(failDiagnostics)throw Error("Diagnostics unavailable");return {status:"ok"};}
 }}},confirm:()=>true};
 new Function("window","document","structuredClone",page.js)(window,document,clone);await settle();
 ensure(nodes.get("profile").children.length===2,"display inventory missing");
 ensure(nodes.get("pin-count").textContent==="None pinned","initial pin count was wrong");
 nodes.get("show_call").checked=false;nodes.get("pin-microphone").checked=true;nodes.get("pin-microphone").events.change();ensure(nodes.get("pin-count").textContent==="1 pinned"&&nodes.get("show_call").checked,"pinning did not enable the widget");nodes.get("show_call").checked=false;nodes.get("show_call").events.change();ensure(nodes.get("pin-count").textContent==="1 pinned · 1 disabled"&&nodes.get("pin-microphone").checked,"disabled widget lost its saved pin");nodes.get("show_call").checked=true;nodes.get("show_call").events.change();nodes.get("pin-microphone").checked=false;nodes.get("pin-microphone").events.change();
 await nodes.get("nav-widgets").click();ensure(!nodes.get("page-widgets").hidden&&nodes.get("page-layout").hidden,"settings navigation did not switch pages");
 await nodes.get("nav-layout").click();ensure(!nodes.get("page-layout").hidden&&nodes.get("page-widgets").hidden,"settings navigation did not restore layout");
 ensure(nodes.get("profile").children[1].title.includes("@ (-1920, -100)")&&nodes.get("profile").children[1].textContent.includes("150%")&&nodes.get("profile").children[1].title.includes("work 1920×1040")&&nodes.get("profile").children[1].textContent.includes("focused"),"physical monitor topology missing from profile details");
 ensure(nodes.get("shortener").value==="is_gd","saved shortener not shown");
 ensure(!nodes.get("clipboard_on_startup").checked&&nodes.get("selection_on_startup").checked,"startup capture settings not loaded independently");
 nodes.get("selection_on_startup").checked=false;
 nodes.get("shortener").value="disabled";
 pickerResult="pending";const pendingPicker=nodes.get("choose-browser").click();await settle();
 ensure(nodes.get("editor-fields").disabled&&nodes.get("save-settings").disabled&&nodes.get("reload-settings").disabled,"picker did not serialize editor changes");
 await nodes.get("form").events.submit({preventDefault(){}});await nodes.get("reload-settings").click();
 ensure(!calls.some(c=>c.cmd==="save_settings")&&calls.filter(c=>c.cmd==="get_settings_editor").length===1,"save or reload dispatched during picker");
 pickerResolve("C:/Tools/browser.exe");await pendingPicker;
 ensure(nodes.get("browser").value==="C:/Tools/browser.exe"&&!nodes.get("editor-fields").disabled,"selected browser not applied");
 pickerResult=null;await nodes.get("choose-browser").click();ensure(nodes.get("browser").value==="C:/Tools/browser.exe","cancel cleared browser draft");
 pickerResult="C:/Projects";await nodes.get("choose-terminal-directory").click();ensure(nodes.get("terminal_directory").value==="C:/Projects","directory picker did not update draft");
 pickerFailure=true;await nodes.get("choose-terminal-directory").click();ensure(nodes.get("status").textContent.includes("Path picker unavailable")&&nodes.get("terminal_directory").value==="C:/Projects","picker failure damaged draft");pickerFailure=false;
 pickerResult="pending";const stalePicker=nodes.get("choose-terminal-directory").click();await settle();document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();pickerResolve("C:/obsolete");await stalePicker;await settle();ensure(nodes.get("terminal_directory").value==="C:/Projects"&&!nodes.get("editor-fields").disabled,"obsolete settings picker replaced current draft");pickerResult=null;
 const staleOrder=nodes.get("widget-order").children[0].children.find(b=>b.textContent==="Move down");
 nodes.get("profile").value="panel-test";await nodes.get("profile").events.change();ensure(nodes.get("display-details").textContent.includes("work 1920×1040"),"selected display geometry not shown in details");await staleOrder.click();
 ensure(nodes.get("widget-order").children[0].children[0].textContent==="desktop","detached widget row modified another monitor profile");
 nodes.get("profile").value="";await nodes.get("profile").events.change();
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 let save=calls.filter(c=>c.cmd==="save_settings").at(-1);
 ensure(save.args.expectedToken==="first","editor token missing");
 ensure(["ai","actions","plugins","quick_apps","history_policy"].every(k=>!(k in save.args.value)),"panel editor echoed unrelated private settings");
 ensure(save.args.value.shortener==="disabled","shortening opt-out not persisted");
 ensure(!save.args.value.clipboard_on_startup&&!save.args.value.selection_on_startup,"persistent no-capture startup choice lost");
 ensure(!calls.some(c=>c.cmd==="set_clipboard_enabled"||c.cmd==="set_selection_enabled"),"startup choices silently changed current session");
 ensure(save.args.value.browser==="C:/Tools/browser.exe"&&save.args.value.terminal_directory==="C:/Projects","picked paths not saved");
 ensure(Object.keys(save.args.value.profiles).length===0,"visiting display created an override");
 ensure(nodes.get("profile-state").textContent==="Default profile","default profile state missing");
 nodes.get("profile").value="panel-test";await nodes.get("profile").events.change();
 nodes.get("thickness").value="120";nodes.get("pin-microphone").checked=true;nodes.get("pin-playback").checked=true;nodes.get("show_context_info").checked=false;
 nodes.get("mode").value="mirrored";await nodes.get("mode").events.change();ensure(nodes.get("profile-mode-help").textContent.includes("default profile"),"mirrored mode did not explain dormant monitor overrides");
 nodes.get("mode").value="hybrid";await nodes.get("mode").events.change();ensure(nodes.get("mode-help").textContent.includes("focused display")&&!nodes.get("profile-mode-help").textContent,"hybrid mode help incorrect");
 monitorInventory=[{id:"panel-new",name:"Dock",width:1200,height:1920,x:0,y:0,work_x:0,work_y:0,work_width:1200,work_height:1880,scale:1,focused:true,panel_status:"visible"}];
 const reloadReads=calls.filter(c=>c.cmd==="get_settings_editor").length;await nodes.get("refresh-displays").click();await settle();
 ensure(nodes.get("profile").value==="panel-test"&&nodes.get("profile").children.some(o=>o.value==="panel-test"&&o.textContent.includes("disconnected"))&&nodes.get("profile").children.some(o=>o.value==="panel-new"),"hotplug refresh lost selected disconnected monitor or new display");
 ensure(nodes.get("thickness").value==="120"&&nodes.get("mode").value==="hybrid"&&calls.filter(c=>c.cmd==="get_settings_editor").length===reloadReads,"monitor refresh discarded unsaved profile or settings");
 holdDisplays=true;const refreshing=nodes.get("refresh-displays").click();await settle();ensure(nodes.get("editor-fields").disabled&&nodes.get("reload-settings").disabled,"topology refresh did not serialize editor");
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveDisplays([]);await refreshing;await settle();holdDisplays=false;
 ensure(nodes.get("profile").children.some(o=>o.value==="panel-new")&&nodes.get("thickness").value==="120","obsolete monitor refresh changed draft after hide/reveal");
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 save=calls.filter(c=>c.cmd==="save_settings").at(-1);
 ensure(save.args.expectedToken==="next","new editor token missing");
 ensure(save.args.value.profiles["panel-test"].thickness===120,"display edit not persisted");
 ensure(save.args.value.profiles["panel-test"].pinned_widgets.join(",")==="microphone,playback"&&save.args.value.default_profile.pinned_widgets.length===0&&!save.args.value.profiles["panel-test"].show_context_info,"monitor-specific pins or indicator preference not persisted independently");
 ensure(nodes.get("profile-state").textContent.includes("Independent override")&&nodes.get("profile-state").textContent.includes("Disconnected"),"saved disconnected override state missing");
 await nodes.get("reset-profile").click();
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(Object.keys(calls.filter(c=>c.cmd==="save_settings").at(-1).args.value.profiles).length===0,"reset created another override");
 ensure(nodes.get("profile-state").textContent.includes("Inherits defaults"),"reset did not identify inherited profile");
 ensure(!nodes.get("pin-microphone").checked&&!nodes.get("pin-playback").checked,"profile reset retained old pins");
 nodes.get("profile").value="";await nodes.get("profile").events.change();
 ensure(!nodes.get("profile").children.some(o=>o.value==="panel-test"),"deleted disconnected override remained selectable");
 nodes.get("thickness").value="150";nodes.get("pin-volume").checked=true;nodes.get("copy-target").value="panel-new";await nodes.get("copy-profile").click();
 nodes.get("profile").value="panel-new";await nodes.get("profile").events.change();ensure(nodes.get("thickness").value===150,"copied profile not applied to destination draft");
 ensure(nodes.get("pin-volume").checked,"copy profile did not preserve pins");
 await nodes.get("widget-order").children[0].children.find(b=>b.textContent==="Move down").click();
 ensure(nodes.get("widget-order").children[0].children[0].textContent==="custom","widget reorder failed");
 await nodes.get("reset-widget-order").click();ensure(nodes.get("widget-order").children[0].children[0].textContent==="desktop","default order not restored");
 nodes.get("thickness").value="0";nodes.get("profile").value="";await nodes.get("profile").events.change();ensure(nodes.get("profile").value==="panel-new"&&nodes.get("status").textContent.includes("Invalid profile"),"invalid draft lost during profile switch");
 nodes.get("thickness").value="160";nodes.get("autohide").checked=true;nodes.get("reserve_space").checked=true;const invalidSave=calls.filter(c=>c.cmd==="save_settings").length;await nodes.get("form").events.submit({preventDefault(){}});ensure(calls.filter(c=>c.cmd==="save_settings").length===invalidSave,"mutually exclusive settings dispatched");
 nodes.get("reserve_space").checked=false;
 nodes.get("translation_language").value="bad language";await nodes.get("form").events.submit({preventDefault(){}});ensure(calls.filter(c=>c.cmd==="save_settings").length===invalidSave&&nodes.get("status").textContent.includes("language codes"),"invalid language reached native save");
 nodes.get("translation_language").value="ru";nodes.get("extra_translation_languages").value="en,de,fr,es,it,pt,nl,pl,ja";await nodes.get("form").events.submit({preventDefault(){}});ensure(calls.filter(c=>c.cmd==="save_settings").length===invalidSave,"too many languages reached save");
 nodes.get("extra_translation_languages").value="en";nodes.get("excluded_apps").value="C:/private.exe";await nodes.get("form").events.submit({preventDefault(){}});ensure(calls.filter(c=>c.cmd==="save_settings").length===invalidSave,"path entered as excluded executable");
 nodes.get("excluded_apps").value="";
 holdSave=true;const pendingSave=nodes.get("form").events.submit({preventDefault(){}});await settle();ensure(nodes.get("reload-settings").disabled,"pending save allowed reload");document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveSave("recovered");await pendingSave;holdSave=false;ensure(!nodes.get("editor-fields").disabled&&nodes.get("status").textContent!=="Saved","obsolete save status published");
 fail=true;await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(nodes.get("status").textContent.includes("changed elsewhere"),"stale settings conflict not surfaced");
 ensure(!nodes.get("editor-fields").disabled,"editor stayed disabled after conflict");
 await nodes.get("diagnostics-refresh").click();
 ensure(nodes.get("diagnostics").value.includes("ok"),"diagnostics not displayed");
 failDiagnostics=true;await nodes.get("diagnostics-copy").click();
 ensure(nodes.get("diagnostics").value===""&&!calls.some(c=>c.cmd==="copy_text"),"failed diagnostics retained or copied old report");
 failDiagnostics=false;await nodes.get("diagnostics-copy").click();
 ensure(calls.some(c=>c.cmd==="copy_text"&&c.args.text.includes("ok")),"diagnostics did not recover");
 holdDiagnostics=true;const beforeCopy=calls.filter(c=>c.cmd==="copy_text").length;const diagnostic=nodes.get("diagnostics-copy").click();await settle();
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveDiagnostics({status:"obsolete"});await diagnostic;await settle();
 ensure(nodes.get("diagnostics").value===""&&calls.filter(c=>c.cmd==="copy_text").length===beforeCopy,"obsolete diagnostic copied after hide/reveal");
 holdDiagnostics=false;await nodes.get("diagnostics-refresh").click();ensure(nodes.get("diagnostics").value.includes("ok"),"diagnostics did not recover after hide");
 failLoad=true;await nodes.get("reload-settings").click();await settle();
 ensure(!nodes.get("editor-fields").disabled&&!nodes.get("save-settings").disabled,"failed monitor inventory prevented settings recovery");
 ensure(nodes.get("profile").children.length===1&&nodes.get("status").textContent.includes("Monitor inventory unavailable"),"failed monitor inventory was not disclosed");
 const savedMonitor=monitorInventory[0];
 failLoad=false;monitorInventory=[{...savedMonitor,work_width:0,work_height:0,panel_status:"invalid work area"}];
 await nodes.get("refresh-displays").click();await settle();
 ensure(nodes.get("profile").children.some(o=>o.value==="panel-new"&&o.title.includes("work area unavailable")),"invalid work area hid the known monitor profile");
 monitorInventory=[{...savedMonitor,scale:0,panel_status:"invalid work area"}];await nodes.get("refresh-displays").click();await settle();
 ensure(nodes.get("profile").children.some(o=>o.value==="panel-new"&&o.textContent.includes("DPI unavailable")),"invalid DPI prevented profile recovery");
 monitorInventory=[{...savedMonitor,work_x:-1}];await nodes.get("refresh-displays").click();await settle();
 ensure(nodes.get("status").textContent.includes("Invalid monitor inventory")&&nodes.get("profile").children.some(o=>o.value==="panel-new"),"out-of-monitor geometry replaced known inventory");
 monitorInventory=[savedMonitor];await nodes.get("refresh-displays").click();await settle();
 ensure(!nodes.get("editor-fields").disabled&&!nodes.get("save-settings").disabled&&nodes.get("profile").children.some(o=>o.value==="panel-new"&&o.title.includes("work 1200×1880")),"settings inventory did not recover");
 malformed=true;await nodes.get("reload-settings").click();await settle();ensure(nodes.get("editor-fields").disabled&&nodes.get("widget-order").children.length===0,"malformed settings snapshot left actionable profile");malformed=false;
 value.profiles=Object.fromEntries(Array.from({length:64},(_,i)=>["panel-old"+i,clone(profile)]));await nodes.get("reload-settings").click();await settle();
 nodes.get("profile").value="panel-new";await nodes.get("profile").events.change();
 const beforeOrder=nodes.get("widget-order").children[0].children[0].textContent;await nodes.get("widget-order").children[0].children.find(b=>b.textContent==="Move down").click();
 ensure(nodes.get("widget-order").children[0].children[0].textContent===beforeOrder&&nodes.get("status").textContent.includes("profile limit"),"widget reordering exceeded profile limit");
 nodes.get("thickness").value="160";const beforeCapacity=calls.filter(c=>c.cmd==="save_settings").length;await nodes.get("form").events.submit({preventDefault(){}});ensure(calls.filter(c=>c.cmd==="save_settings").length===beforeCapacity,"profile capacity exceeded in save");
 value.profiles={};
 persistence=false;await nodes.get("reload-settings").click();await settle();
 ensure(nodes.get("editor-fields").disabled&&nodes.get("save-settings").disabled,"invalid settings left editable");
 ensure(nodes.get("status").textContent.includes("repair the file"),"invalid settings repair instructions missing");
 const before=calls.filter(c=>c.cmd==="save_settings").length;
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(calls.filter(c=>c.cmd==="save_settings").length===before,"invalid settings submitted");
 await nodes.get("nav-diagnostics").click();ensure(nodes.get("editor-fields").hidden&&!nodes.get("page-diagnostics").hidden&&!nodes.get("reload-settings").disabled,"unavailable settings blocked diagnostics or reload");
 await nodes.get("diagnostics-refresh").click();ensure(nodes.get("diagnostics").value.includes("ok"),"diagnostics unavailable when settings corrupt");
 await nodes.get("open-actions-settings").click();ensure(calls.some(c=>c.cmd==="show_actions"),"custom actions editor not reachable");
 await nodes.get("open-ai-settings").click();await settle();
 ensure(calls.some(c=>c.cmd==="show_ai_settings")&&!calls.some(c=>c.cmd==="ai_run"),"AI settings require captured text or trigger a request");
 return tally.count();
}
async function desktopSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[],intervals=[];
 let clock=1000;class TestDate extends Date{static now(){return clock;}}
 let read=0,resolveOld,resolveChange,timerReads=0,resolveOldTimer,failMetrics=false,failTimer=false,failTimerChange=false,failPins=false,removed=false,pinReview="pin-1",holdPinEdit=false,resolvePinEdit,holdUtility=false,resolveUtility,resolveCommand,timerToken="0",pausedTimer=false,holdTimerState=false,speakerId="speaker-a",autoSpeakerMutation=false,holdLaunch=false,resolveLaunch,invalidMetrics=false;const windowEvents={};
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
   if(cmd==="confirm_terminal")return new Promise(r=>resolveCommand=r);
   if(cmd==="quick_launch"&&holdLaunch)return new Promise(r=>resolveLaunch=r);
   if(cmd==="show_history"&&holdUtility)return new Promise(r=>resolveUtility=r);
   if(cmd==="speaker_volume"){
     if(args.volume!==null||args.muted!==null){if(autoSpeakerMutation)return {volume:args.volume??70,muted:args.muted??false,device_token:speakerId};return new Promise(r=>resolveChange=r);}
     read++;if(read===1)return {volume:20,muted:false,device_token:"speaker-a"};
     if(read===2)return new Promise(r=>resolveOld=r);
     return {volume:70,muted:false,device_token:speakerId};
   }
   if(cmd==="countdown_status"){
     if(failTimer)throw Error("timer error");
     timerReads++;if(timerReads===2)return new Promise(r=>resolveOldTimer=r);
     return {remaining:holdTimerState?60:null,expired:false,paused:pausedTimer,token:timerToken};
   }
   if(cmd==="countdown_set_paused"){if(args.expectedToken!==timerToken)throw Error("Wrong pause generation");pausedTimer=args.paused;timerToken=String(Number(timerToken)+1);return {remaining:60,expired:false,paused:pausedTimer,token:timerToken};}
   if(cmd==="countdown_stop"||cmd==="countdown_start"){
     if(failTimerChange)throw Error("Countdown changed");
     if(args.expectedToken!==timerToken)throw Error("Wrong timer generation");
     timerToken=String(Number(timerToken)+1);
     return {remaining:cmd==="countdown_start"?60:null,expired:false,token:timerToken};
   }
   if(cmd==="system_metrics"){if(failMetrics)throw Error("metrics error");return invalidMetrics?{cpu:101,memory_used:2,memory_total:1}:{cpu:0,memory_used:0,memory_total:1};}
   if(cmd==="quick_apps"){if(failPins)throw Error("Pins unavailable");return {token:removed?"list-2":"list-1",items:removed?[]:[{id:"app-example",name:"Example",executable:"C:/example.exe",review_token:pinReview}]};}
   if(cmd==="edit_quick_app"){if(holdPinEdit)return new Promise(r=>resolvePinEdit=r);return;}
   if(cmd==="remove_quick_app"){removed=true;throw Error("Pinned app no longer exists");}
 }}},confirm:()=>true,addEventListener:(name,fn)=>windowEvents[name]=fn};
 new Function("window","document","setInterval","Date",page.js)(window,document,fn=>intervals.push(fn),TestDate);await settle();
 nodes.get("minutes").value="5";
 ensure(nodes.get("volume").value==="20","initial speaker missing");

 nodes.get("command-text").value=" ";await nodes.get("run-command").click();
 ensure(!calls.some(c=>c.cmd==="confirm_terminal"),"blank desktop command dispatched");
 nodes.get("command-text").value="Get-Date\nGet-Location";const command=nodes.get("run-command").click();await settle();
 ensure(nodes.get("run-command").disabled&&nodes.get("command-text").disabled,"desktop command remained editable during native confirmation");
 ensure(calls.some(c=>c.cmd==="confirm_terminal"&&c.args.text==="Get-Date\nGet-Location"&&c.args.targetToken===null),"desktop command did not use native approval");
 resolveCommand(false);await command;await settle();
 ensure(nodes.get("command-text").value==="Get-Date\nGet-Location"&&!nodes.get("run-command").disabled&&nodes.get("status").textContent==="Cancelled","cancelled command lost draft or stayed disabled");
 const accepted=nodes.get("run-command").click();await settle();resolveCommand(true);await accepted;await settle();
 ensure(nodes.get("status").textContent==="PowerShell launched","confirmed desktop command status missing");
 await nodes.get("desktop-ai").click();await settle();ensure(calls.some(c=>c.cmd==="show_ai_settings")&&!calls.some(c=>c.cmd==="ai_run"),"desktop AI tools did not open settings-only editor");
 holdUtility=true;const opening=nodes.get("desktop-history").click();await settle();
 ensure(nodes.get("desktop-files").disabled&&nodes.get("desktop-actions").disabled&&nodes.get("desktop-ai").disabled,"concurrent desktop utility opening allowed");
 const openingCount=calls.length;await nodes.get("desktop-files").click();ensure(calls.length===openingCount,"second utility dispatched while opening history");
 resolveUtility();await opening;holdUtility=false;await settle();
 await nodes.get("desktop-files").click();await nodes.get("desktop-actions").click();await settle();
 ensure(["show_history","show_files","show_actions"].every(cmd=>calls.some(c=>c.cmd===cmd&&c.args===undefined)),"desktop utilities were not routed through existing native entrypoints");
 nodes.get("calendar").value="2024-02-29";await nodes.get("calendar").events.change();
 const days=()=>nodes.get("calendar-grid").children.filter(n=>n.dataset.date);
 ensure(days().length===29&&days().at(-1).dataset.date==="2024-02-29","leap month rendered incorrectly");
 ensure(days().filter(n=>n.tabIndex===0).length===1&&days().at(-1).tabIndex===0,"calendar must expose only the selected day in Tab order");
 await days().at(-1).events.keydown({key:"PageDown",preventDefault(){}});ensure(nodes.get("calendar").value==="2024-03-29","PageDown did not retain day");
 await days().find(n=>n.tabIndex===0).events.keydown({key:"PageUp",shiftKey:true,preventDefault(){}});ensure(nodes.get("calendar").value==="2023-03-29","Shift+PageUp did not navigate a year");
 nodes.get("calendar").value="2024-03-31";await nodes.get("calendar").events.change();
 await days().at(-1).events.keydown({key:"PageUp",preventDefault(){}});ensure(nodes.get("calendar").value==="2024-02-29","PageUp did not clamp to leap month");
 await days().at(-1).events.keydown({key:"Home",preventDefault(){}});ensure(nodes.get("calendar").value==="2024-02-26","Home did not select Monday");
 await days().find(n=>n.tabIndex===0).events.keydown({key:"End",preventDefault(){}});ensure(nodes.get("calendar").value==="2024-03-03","End did not select Sunday across month");
 ensure(document.activeElement.dataset.date==="2024-03-03","keyboard calendar lost focus");
 nodes.get("calendar").value="1900-01-01";await nodes.get("calendar").events.change();
 await days()[0].events.keydown({key:"ArrowLeft",preventDefault(){}});ensure(nodes.get("calendar").value==="1900-01-01","calendar crossed minimum date");
 nodes.get("calendar").value="9999-12-31";await nodes.get("calendar").events.change();
 await days().at(-1).events.keydown({key:"PageDown",preventDefault(){}});ensure(nodes.get("calendar").value==="9999-12-31","calendar crossed maximum date");
 nodes.get("calendar").value="2024-02-29";await nodes.get("calendar").events.change();
 const oldDay=days()[0]; await nodes.get("calendar-next").click();ensure(days().length===31&&days()[0].dataset.date==="2024-03-01","next month failed");
 ensure(days()[0].tabIndex===0&&days().filter(n=>n.tabIndex===0).length===1,"browsed month lost keyboard entry point");
 await oldDay.click();ensure(days()[0].dataset.date==="2024-03-01","detached calendar row changed active month");
 await nodes.get("calendar-prev").click();ensure(days().length===29,"previous month failed");
 await days()[0].click();ensure(nodes.get("calendar").value==="2024-02-01","date selection not synchronized");
 await days()[0].events.keydown({key:"ArrowLeft",preventDefault(){}});ensure(nodes.get("calendar").value==="2024-01-31","keyboard navigation across month boundary failed");
 nodes.get("calendar").value="2023-02-29";await nodes.get("calendar").events.change();ensure(nodes.get("calendar").value==="2024-01-31","invalid date was accepted");
 const pending=intervals[2]();await settle();
 nodes.get("volume").value="70";
 const change=nodes.get("volume").events.change();await settle();
 ensure(nodes.get("volume").disabled,"volume stays interactive while changing");
 ensure(calls.some(c=>c.cmd==="speaker_volume"&&c.args.volume===70&&c.args.expectedDevice==="speaker-a"),"desktop speaker mutation lost displayed endpoint");
 resolveOld({volume:20,muted:false,device_token:"speaker-a"});await pending;await settle();
 ensure(nodes.get("volume").value==="70","stale speaker read overwrote user input");
 resolveChange({volume:70,muted:false,device_token:"speaker-a"});await change;await settle();
 ensure(nodes.get("volume").value==="70"&&!nodes.get("volume").disabled,"speaker change not published");
 const oldTimer=intervals[0]();await settle();await nodes.get("stop").click();await settle();
 resolveOldTimer({remaining:42,expired:false,token:"0"});await oldTimer;await settle();
 ensure(nodes.get("timer").textContent==="Stopped","stale countdown resurrected stopped timer");
 ensure(calls.some(c=>c.cmd==="countdown_stop"&&c.args.expectedToken==="0"),"countdown stop not bound to observed generation");
 failTimerChange=true;await nodes.get("start").click();await settle();
 ensure(nodes.get("status").textContent.includes("Countdown changed"),"countdown conflict not surfaced");
 failTimerChange=false;await nodes.get("start").click();await settle();
 ensure(calls.filter(c=>c.cmd==="countdown_start").at(-1).args.expectedToken==="1","countdown recovery lost current token");
 holdTimerState=true;await intervals[0]();await settle();const pauseToken=timerToken;
 await nodes.get("pause-countdown").click();await settle();ensure(nodes.get("timer").textContent.includes("Paused")&&nodes.get("pause-countdown").textContent==="Resume","pause state not displayed");
 ensure(calls.some(c=>c.cmd==="countdown_set_paused"&&c.args.paused===true&&c.args.expectedToken===pauseToken),"pause did not use reviewed timer generation");
 await nodes.get("pause-countdown").click();await settle();ensure(nodes.get("pause-countdown").textContent==="Pause"&&!nodes.get("timer").textContent.includes("Paused")&&calls.filter(c=>c.cmd==="countdown_set_paused").at(-1).args.paused===false,"resume did not restore running state");
 holdTimerState=false;await intervals[0]();await settle();ensure(nodes.get("pause-countdown").disabled,"stopped countdown offered pause");
 const actionStatus=nodes.get("status").textContent;
 failMetrics=true;await intervals[1]();ensure(nodes.get("metrics").textContent==="System metrics unavailable","failed metrics read retained stale values");
 ensure(nodes.get("status").textContent===actionStatus,"background metrics failure overwrote action status");
 failTimer=true;await intervals[0]();ensure(nodes.get("timer").textContent==="Unavailable","failed countdown read retained stale value");
 ensure(nodes.get("start").disabled&&nodes.get("stop").disabled,"unknown countdown remained actionable");
 ensure(nodes.get("status").textContent===actionStatus,"background timer failure overwrote action status");
 failTimer=false;failMetrics=false;await intervals[0]();await intervals[1]();
 ensure(nodes.get("timer").textContent==="Stopped"&&nodes.get("metrics").textContent.includes("CPU"),"polling did not recover");
 nodes.get("volume").events.pointerdown();const prior=read;await intervals[2]();ensure(read===prior,"speaker polled during drag");
 windowEvents.pointerup();await intervals[2]();ensure(read>prior,"release outside slider blocked polling");
 nodes.get("volume").events.pointerdown();const priorBlur=read;windowEvents.blur();await intervals[2]();ensure(read>priorBlur,"window blur left dragging state active");
 autoSpeakerMutation=true;speakerId="speaker-b";await intervals[2]();await settle();
 const mutations=()=>calls.filter(c=>c.cmd==="speaker_volume"&&c.args.volume!==null).length;
 const priorCancelled=mutations();nodes.get("volume").value="5";await nodes.get("volume").events.change();await settle();
 ensure(mutations()===priorCancelled,"cancelled slider gesture changed a replacement endpoint");
 nodes.get("volume").events.pointerdown();nodes.get("volume").value="10";windowEvents.pointercancel();await nodes.get("volume").events.change();await settle();
 ensure(mutations()===priorCancelled,"global cancellation dispatched obsolete desktop volume");
 nodes.get("volume").events.pointerdown();const priorStuck=read;clock+=6000;await intervals[2]();await settle();
 ensure(read>priorStuck,"stuck desktop pointer prevented speaker polling");
 nodes.get("volume").value="11";await nodes.get("volume").events.change();await settle();
 ensure(mutations()===priorCancelled,"expired desktop gesture changed speaker");
 nodes.get("volume").events.keydown({key:"ArrowRight"});nodes.get("volume").value="71";await nodes.get("volume").events.change();await settle();
 ensure(mutations()===priorCancelled+1&&calls.filter(c=>c.cmd==="speaker_volume"&&c.args.volume!==null).at(-1).args.expectedDevice==="speaker-b","keyboard volume did not recover after cancellation");
 ensure(nodes.get("pinned").children.length===1,"initial pinned app missing");
 const oldPin=nodes.get("pinned").children[0].children.find(b=>b.textContent==="Launch");
 failPins=true;await nodes.get("reload-pins").click();
 ensure(nodes.get("pinned").children.length===0&&nodes.get("pin-app").disabled,"failed pin load left stale actions");
 failPins=false;await nodes.get("reload-pins").click();
 ensure(nodes.get("pinned").children.length===1&&!nodes.get("pin-app").disabled,"pin reload did not recover");
 const launches=calls.filter(c=>c.cmd==="quick_launch").length;await oldPin.click();await settle();
 ensure(calls.filter(c=>c.cmd==="quick_launch").length===launches,"detached pinned app button remained actionable");
 await nodes.get("pinned").children[0].children.find(b=>b.textContent==="Launch").click();
  ensure(calls.some(c=>c.cmd==="quick_launch"&&c.args.id==="app-example"&&c.args.expectedPin==="pin-1"),"desktop launch lost reviewed pin identity");
  await nodes.get("pinned").children[0].children.find(b=>b.textContent==="Edit").click();await settle();
  ensure(nodes.get("app-label").value==="Example"&&nodes.get("app-path").value==="C:/example.exe"&&!nodes.get("cancel-pin-edit").hidden,"pinned app edit did not load selected row");
  nodes.get("app-label").value="Renamed";holdPinEdit=true;const editingPin=nodes.get("pin-app").click();await settle();
  ensure(nodes.get("app-label").disabled&&nodes.get("pin-app").disabled,"pin label remained editable during save");
  resolvePinEdit();await editingPin;await settle();holdPinEdit=false;ensure(!nodes.get("app-label").disabled,"pin label stayed disabled after save");
  ensure(calls.some(c=>c.cmd==="edit_quick_app"&&c.args.id==="app-example"&&c.args.name==="Renamed"&&c.args.expectedList==="list-1"),"pin edit did not bind original pin and catalog token");
  ensure(nodes.get("cancel-pin-edit").hidden&&nodes.get("app-label").value==="","saved pin left an edit draft");
  await nodes.get("pinned").children[0].children.find(b=>b.textContent==="Edit").click();await settle();await nodes.get("cancel-pin-edit").click();
  ensure(nodes.get("pin-app").textContent==="Save pinned app"&&nodes.get("app-path").value==="","cancelled edit retained original target");
  await nodes.get("pinned").children[0].children.find(b=>b.textContent==="Edit").click();await settle();nodes.get("app-label").value="Stale draft";pinReview="pin-new";await nodes.get("reload-pins").click();await settle();
  ensure(nodes.get("cancel-pin-edit").hidden&&nodes.get("app-label").value==="","reload silently rebased stale edit onto changed pin");
  await nodes.get("pinned").children[0].children.find(b=>b.textContent==="Remove").click();
  ensure(calls.some(c=>c.cmd==="remove_quick_app"&&c.args.expectedList==="list-1"),"pin deletion lost reviewed list identity");
 ensure(nodes.get("pinned").children.length===0,"failed pin mutation retained obsolete entry");
 ensure(nodes.get("status").textContent.includes("no longer exists"),"pin mutation error lost during reload");
 const validMutations=mutations();nodes.get("volume").value="101";await nodes.get("volume").events.change();await settle();ensure(mutations()===validMutations,"invalid volume reached native dispatch");
 const timerCalls=calls.filter(c=>c.cmd==="countdown_start").length;
 nodes.get("minutes").value="1.5";await nodes.get("start").click();ensure(calls.filter(c=>c.cmd==="countdown_start").length===timerCalls&&nodes.get("status").textContent.includes("whole minutes"),"fractional countdown dispatched");
 nodes.get("minutes").value="5";
 nodes.get("command-text").value="private command";nodes.get("app-label").value="private draft";
 const beforeHidden=nodes.get("volume").value;autoSpeakerMutation=false;nodes.get("volume").value="45";const pendingSpeaker=nodes.get("volume").events.change();await settle();
 document.hidden=true;document.events.visibilitychange();const before=calls.length;for(const tick of intervals)await tick();await settle();
 await nodes.get("desktop-history").click();await nodes.get("desktop-files").click();
 ensure(calls.length===before,"hidden desktop continued polling or opened utility");
 ensure(nodes.get("volume").disabled&&nodes.get("start").disabled&&nodes.get("pinned").children.length===0,"hidden desktop retained active controls");
 ensure(nodes.get("command-text").value===""&&nodes.get("app-label").value===""&&nodes.get("command-text").disabled,"hidden desktop retained private drafts");
 resolveChange({volume:45,muted:false,device_token:"obsolete"});await pendingSpeaker;await settle();
 ensure(nodes.get("volume").disabled&&nodes.get("volume-value").textContent==="","late speaker mutation restored hidden controls");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(!nodes.get("volume").disabled&&nodes.get("volume").value==="70"&&nodes.get("timer").textContent==="Stopped","desktop did not recover current native snapshots on reveal");
 invalidMetrics=true;await intervals[1]();ensure(nodes.get("metrics").textContent==="System metrics unavailable","invalid native metrics displayed");invalidMetrics=false;
  holdLaunch=true;const launch=nodes.get("launch").children[0].click();await settle();ensure(nodes.get("launch").children.every(b=>b.disabled),"quick launch remained interactive during dispatch");
 const launchesBefore=calls.filter(c=>c.cmd==="quick_launch").length;await nodes.get("launch").children[1].click();ensure(calls.filter(c=>c.cmd==="quick_launch").length===launchesBefore,"concurrent quick launch dispatched");
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveLaunch();await launch;await settle();holdLaunch=false;
 ensure(nodes.get("status").textContent!=="Launch requested"&&nodes.get("launch").children.every(b=>!b.disabled),"stale launch acknowledgement or disabled controls after reveal");
 return tally.count();
}
async function pathsSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[];
 const items=Array.from({length:21},(_,i)=>({path:"C:\\photo"+i+".png",directory:false,image:true,document:true}));
 items.push({path:"C:\\Folder",directory:true,image:false,document:false});
 let failReload=false,failGuard=false,holdReload=false,resolveReload,holdAction=false,rejectAction,malformed=false,unknownOutcome=false;
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});if(cmd==="selected_paths"){if(failReload)throw Error("load failed");if(holdReload)return new Promise(r=>resolveReload=r);if(malformed)return {items:[{path:"private",directory:true,image:true,document:false}],folder:null,omitted:0,token:"1"};return {items,folder:"C:\\Folder",omitted:3,token:"1"};}if(cmd==="selected_path_action"||cmd==="selected_subset_action"){if(failGuard)throw Error("File selection changed");if(holdAction)return new Promise((_,reject)=>rejectAction=reject);return unknownOutcome?null:"Opened";}}}}};
 new Function("window","document",page.js)(window,document);await settle();
 ensure(nodes.get("items").children.length===22,"selection was truncated silently");
 ensure(nodes.get("status").textContent.includes("3 unavailable"),"omitted paths not shown");
 ensure(nodes.get("copy-all").textContent==="Copy shown paths","partial selection mislabeled");
 ensure(nodes.get("images").disabled,"oversized batch silently allowed");
 await nodes.get("images").click();ensure(!calls.some(c=>c.cmd==="selected_path_action"&&c.args.action==="images"),"oversized batch dispatched");
 await nodes.get("items").children[0].children.find(b=>b.textContent==="Open document").click();await settle();
 ensure(calls.some(c=>c.cmd==="selected_path_action"&&c.args.action==="open_document"&&c.args.index===0&&c.args.expectedToken==="1"),"document action not bound to native displayed row");
 unknownOutcome=true;await nodes.get("copy-all").click();await settle();ensure(nodes.get("status").textContent.includes("outcome unavailable"),"unknown path action result appeared successful");unknownOutcome=false;
 await nodes.get("items").children.at(-1).children.find(b=>b.textContent==="Open folder").click();await settle();
 ensure(calls.some(c=>c.cmd==="selected_path_action"&&c.args.action==="open_folder"&&c.args.index===21),"folder action missing");
 const oldRow=nodes.get("items").children[0].children.find(b=>b.textContent==="Copy");
 ensure(calls.filter(c=>c.cmd==="selected_path_action").every(c=>Object.keys(c.args).sort().join(",")==="action,expectedToken,index"),"path commands trusted UI path strings");
 const failed=mockDom(page.html),failedCalls=[];
 const failedWindow={__TAURI__:{core:{invoke:async(cmd)=>{failedCalls.push(cmd);if(cmd==="selected_paths")throw Error("load failed");}}}};
 new Function("window","document",page.js)(failedWindow,failed.document);await settle();
 await failed.nodes.get("copy-all").click();await settle();
 await failed.nodes.get("folder-copy").click();await settle();
 ensure(!failedCalls.includes("selected_path_action"),"failed selection overwrote clipboard");
 await failed.nodes.get("folder-open").click();await failed.nodes.get("folder-terminal").click();await settle();
 ensure(!failedCalls.includes("selected_path_action"),"unavailable folder dispatched");
 failReload=true;await nodes.get("reload-paths").click();await settle();
 ensure(nodes.get("items").children.length===0&&nodes.get("folder").hidden,"failed reload retained stale paths");
 ensure(nodes.get("copy-all").disabled&&nodes.get("images").disabled,"failed reload left stale actions enabled");
 failReload=false;await nodes.get("reload-paths").click();await settle();
 ensure(nodes.get("items").children.length===22&&!nodes.get("folder").hidden,"reload recovery failed");
 const prior=calls.filter(c=>c.cmd==="selected_path_action").length;
 await oldRow.click();await settle();
 ensure(calls.filter(c=>c.cmd==="selected_path_action").length===prior,"obsolete path row remained actionable");
 failGuard=true;await nodes.get("copy-all").click();await settle();
 ensure(calls.filter(c=>c.cmd==="selected_path_action").at(-1).args.action==="copy_all"&&calls.filter(c=>c.cmd==="selected_path_action").at(-1).args.expectedToken==="1","copy-all lost native view identity");
 ensure(nodes.get("items").children.length===0&&nodes.get("folder").hidden&&nodes.get("copy-all").disabled,"stale path action did not invalidate view");
 failGuard=false;await nodes.get("reload-paths").click();await settle();
 ensure(nodes.get("items").children.length===22,"path list did not recover after stale token");
 const detached=nodes.get("items").children[0].children.find(b=>b.textContent==="Copy");
 document.hidden=true;document.events.visibilitychange();
 ensure(nodes.get("items").children.length===0&&nodes.get("folder-path").textContent===""&&nodes.get("copy-all").disabled,"hidden file window retained private paths");
 const count=calls.length;await detached.click();await settle();ensure(calls.length===count,"hidden path row invoked a command");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("items").children.length===22,"visible file window did not reload");
 holdReload=true;const pending=nodes.get("reload-paths").click();await settle();
 document.hidden=true;document.events.visibilitychange();
 document.hidden=false;document.events.visibilitychange();holdReload=false;
 resolveReload({items:[{path:"stale",directory:false}],folder:"stale",omitted:0,token:"stale"});await pending;await settle();
 ensure(nodes.get("items").children.length===22&&nodes.get("folder-path").textContent!=="stale","late selection restored obsolete paths after reveal");
 await nodes.get("check-images").click();await settle();ensure(nodes.get("checked-count").textContent==="21 checked"&&nodes.get("images-checked").disabled&&!nodes.get("copy-checked").disabled,"oversized checked image set not bounded");
 const firstCheck=nodes.get("items").children[0].children[1];firstCheck.checked=false;await firstCheck.events.change();ensure(!nodes.get("images-checked").disabled&&nodes.get("checked-count").textContent==="20 checked","subset could not be reduced to supported batch");
 await nodes.get("images-checked").click();await settle();let subsetCall=calls.filter(c=>c.cmd==="selected_subset_action").at(-1);ensure(subsetCall.args.indices.length===20&&subsetCall.args.indices[0]===1&&subsetCall.args.indices.at(-1)===20&&subsetCall.args.expectedToken==="1"&&subsetCall.args.action==="images","checked images not bound to native ordered indices");
 const folderCheck=nodes.get("items").children.at(-1).children[1];folderCheck.checked=true;await folderCheck.events.change();ensure(nodes.get("images-checked").disabled,"folder accepted in image subset");
 await nodes.get("copy-checked").click();await settle();subsetCall=calls.filter(c=>c.cmd==="selected_subset_action").at(-1);ensure(subsetCall.args.action==="copy"&&subsetCall.args.indices.at(-1)===21&&Object.keys(subsetCall.args).sort().join(",")==="action,expectedToken,indices","subset copy trusted path strings");
 await nodes.get("clear-checked").click();await settle();firstCheck.checked=true;await firstCheck.events.change();ensure(nodes.get("copy-checked").disabled&&nodes.get("checked-count").textContent==="0 checked","detached checkbox changed new selection");
 await nodes.get("check-all").click();ensure(nodes.get("checked-count").textContent==="22 checked"&&nodes.get("check-all").disabled,"select all did not include folders");
 await nodes.get("copy-checked").click();ensure(calls.filter(c=>c.cmd==="selected_subset_action").at(-1).args.indices.length===22,"all checked paths not copied");
 holdAction=true;const pendingAction=nodes.get("copy-checked").click();await settle();
 ensure(nodes.get("reload-paths").disabled&&nodes.get("items").children[0].children[1].disabled&&nodes.get("clear-checked").disabled,"busy path controls remained actionable");
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();
 holdAction=false;rejectAction(Error("obsolete action error"));await pendingAction;await settle();
 ensure(nodes.get("items").children.length===22&&!nodes.get("status").textContent.includes("obsolete"),"old path action polluted reopened view");
 malformed=true;await nodes.get("reload-paths").click();await settle();ensure(nodes.get("items").children.length===0&&nodes.get("copy-all").disabled,"malformed path view exposed controls");
 malformed=false;await nodes.get("reload-paths").click();await settle();
 document.hidden=true;document.events.visibilitychange();await nodes.get("copy-checked").click();ensure(nodes.get("checked-count").textContent==="0 checked"&&nodes.get("images-checked").disabled,"hidden subset retained actionable checks");
 return tally.count();
}
async function filesSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[],intervals=[];
 let holdProgress=false,resolveProgress,progressReply=null,failProgress=false;
 let cancelFolder=false,holdProcess=false,resolveProcess,holdOcr=false,resolveOcr,holdImagePreview=false,resolveImagePreview;
 let failProcess=false,previousAvailable=true;
 let failReload=false,failChoose=false,copyAccepted=true,ocrNumber=0,chosen=false,edited=false,failLanguages=false,unknownCancel=false,unknownOutput=false,appendReply={status:"cancelled"},rejectChoose=false,languages=[{tag:"ru-RU",name:"Русский"},{tag:"en-US",name:"English"}];
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
 if(cmd==="image_files"){if(failReload)throw Error("Image selection unavailable");return chosen?{files:[{path:"new.png"}],token:"2"}:{files:[{path:"a.png"},{path:"b.png"}],token:"1"};}
 if(cmd==="ocr_languages"){if(failLanguages)throw Error("Unavailable");return languages;}
 if(cmd==="edit_image_batch"){edited=true;return {files:[{path:"b.png"},{path:"a.png"}],token:"3"};}
 if(cmd==="recognize_images"){if(holdOcr)return new Promise(r=>resolveOcr=r);return {text:"recognized\r\ntext",token:"ocr-"+(++ocrNumber),recognized:1,empty:0,failed:chosen?[]:[{file:"b.png",error:"decode failed"}],cancelled:false,operation_id:args.operationId};}
 if(cmd==="image_operation_progress"){if(holdProgress)return new Promise(r=>resolveProgress=r);if(failProgress)throw Error("Private progress details");return progressReply;}
 if(cmd==="cancel_image_operation")return unknownCancel?null:true;
 if(cmd==="copy_ocr_text")return copyAccepted;
 if(cmd==="save_ocr_text")return "C:/OpenSill-OCR.txt";
 if(cmd==="preview_image_file"){if(holdImagePreview)return new Promise(r=>resolveImagePreview=r);return {width:720,height:440,input_bytes:2048,thumbnail:"data:image/png;base64,YQ=="};}
 if(cmd==="output_file_action")return unknownOutput?null:args.action==="copy_path"?"Output path copied":"Cancelled";
 if(cmd==="copy_output_paths")return "1 output path(s) copied";
 if(cmd==="append_images")return appendReply;
 if(cmd==="choose_images"){if(failChoose)throw Error("Picker response lost");if(rejectChoose)return {status:"rejected",message:"Choose up to 20 local image files"};chosen=true;return {status:"selected",selection:{files:[{path:"new.png"}],token:"2"}};}
 if(cmd==="image_output_available")return previousAvailable;
 if(cmd==="process_images"){if(failProcess)throw Error("Output processing failed");if(cancelFolder)return {saved:[],sizes:[],failed:[],cancelled:true,token:null,preserved:true,operation_id:args.operationId};if(holdProcess)return new Promise(r=>resolveProcess=r);return {saved:["output.png"],sizes:[{input_bytes:2048,output_bytes:1024,width:640,height:320}],failed:[],cancelled:false,token:args.operationId,preserved:false,operation_id:args.operationId};}
 }}}};
 new Function("window","document","setInterval",page.js)(window,document,fn=>intervals.push(fn));await settle();
 ensure(nodes.get("width").disabled&&nodes.get("height").disabled,"conversion implicitly resized input by default");
 const previewButton=()=>nodes.get("files").children[0].children.find(b=>b.textContent==="Preview");
 await previewButton().click();await settle();ensure(!nodes.get("image-preview").hidden&&nodes.get("image-preview-info").textContent.includes("720 × 440")&&nodes.get("image-preview-photo").src.startsWith("data:image/png;base64,"),"image preview missing thumbnail and original dimensions");
 ensure(calls.some(c=>c.cmd==="preview_image_file"&&c.args.expectedToken==="1"&&c.args.index===0&&Object.keys(c.args).length===2),"image preview trusted UI path strings");
 await nodes.get("close-image-preview").click();ensure(nodes.get("image-preview").hidden&&!nodes.get("image-preview-photo").src,"closed image preview retained local bytes");
 holdImagePreview=true;const oldPreview=previewButton().click();await settle();document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();resolveImagePreview({width:1,height:1,input_bytes:1,thumbnail:"data:image/png;base64,YQ=="});await oldPreview;await settle();holdImagePreview=false;
 ensure(nodes.get("image-preview").hidden&&!nodes.get("image-preview-photo").src,"obsolete image preview restored after hide/reveal");
 ensure(nodes.get("ocr-language").children.length===3&&nodes.get("ocr-language").value==="","installed OCR languages or automatic option missing");
 nodes.get("ocr-language").value="ru-RU";await nodes.get("ocr-language").events.change();
 await nodes.get("ocr").click();await settle();
 ensure(nodes.get("ocr-result").value==="recognized\r\ntext","partial OCR result lost");
 ensure(calls.some(c=>c.cmd==="recognize_images"&&c.args.language==="ru-RU"),"explicit OCR language missing");
 ensure(nodes.get("ocr-errors").children[0].textContent.includes("decode failed"),"OCR failure not reported");
 ensure(nodes.get("status").textContent==="1 recognized · 0 no text · 1 failed","OCR counts wrong");
 nodes.get("ocr-result").value="recognized\ntext";
 await nodes.get("copy-ocr").click();await settle();
 ensure(calls.some(c=>c.cmd==="copy_ocr_text"&&c.args.expectedToken==="ocr-1"&&Object.keys(c.args).length===1),"OCR copy did not use native result identity");
 ensure(!calls.some(c=>c.cmd==="copy_text"),"OCR copy trusted textarea-normalized text");
 await nodes.get("save-ocr").click();await settle();
 ensure(calls.some(c=>c.cmd==="save_ocr_text"&&c.args.expectedToken==="ocr-1"&&Object.keys(c.args).length===1)&&nodes.get("status").textContent==="OCR saved: C:/OpenSill-OCR.txt","OCR export lost reviewed identity or status");
 copyAccepted=false;await nodes.get("copy-ocr").click();await settle();
 ensure(nodes.get("ocr-result").value===""&&nodes.get("copy-ocr").disabled&&nodes.get("save-ocr").disabled&&nodes.get("status").textContent.includes("changed"),"stale OCR result remained exportable");
 copyAccepted=true;await nodes.get("ocr").click();await settle();
 const firstRow=nodes.get("files").children[0];
 ensure(firstRow.children[1].disabled&&!firstRow.children[2].disabled,"image ordering boundaries unavailable");
 await firstRow.children[2].click();await settle();
 ensure(edited&&calls.some(c=>c.cmd==="edit_image_batch"&&c.args.expectedToken==="1"&&c.args.index===0&&c.args.operation==="down"),"image ordering did not use reviewed batch");
 ensure(nodes.get("files").children[0].children[0].textContent==="1. b.png"&&nodes.get("ocr-result").value===""&&nodes.get("copy-ocr").disabled,"order or OCR invalidation missing");
 await nodes.get("choose").click();await settle();
 ensure(nodes.get("ocr-result").value===""&&nodes.get("ocr-errors").children.length===0,"old OCR result survived new batch");
 const copies=calls.filter(c=>c.cmd==="copy_ocr_text").length;
 await nodes.get("copy-ocr").click();await settle();
 ensure(calls.filter(c=>c.cmd==="copy_ocr_text").length===copies,"empty OCR overwrote clipboard");
 await nodes.get("ocr").click();await settle();
 const ocrCalls=calls.filter(c=>c.cmd==="recognize_images");
 ensure(ocrCalls[0].args.expectedToken==="1"&&ocrCalls.at(-1).args.expectedToken==="2","OCR did not bind to reviewed selection");
 nodes.get("format").value="png";await nodes.get("format").events.change();
 ensure(nodes.get("quality").disabled,"lossless format exposed irrelevant JPEG quality");
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 let conversion=calls.filter(c=>c.cmd==="process_images").at(-1);
 ensure(conversion.args.expectedToken==="2"&&!conversion.args.resizeEnabled&&conversion.args.width===0&&conversion.args.quality===100,"format-only conversion sent resize or wrong token");
 ensure(nodes.get("output").children[0].children[0].textContent.includes("2.0 KiB → 1.0 KiB · 50.0% smaller · 640 × 320"),"compression result lacks actual byte savings and dimensions");
 ensure(nodes.get("output-summary").textContent.includes("Total: 2.0 KiB → 1.0 KiB")&&!nodes.get("copy-output-paths").disabled,"batch output summary or copy control missing");
 await nodes.get("copy-output-paths").click();await settle();
 ensure(calls.some(c=>c.cmd==="copy_output_paths"&&c.args.expectedToken===conversion.args.operationId&&Object.keys(c.args).length===1)&&nodes.get("status").textContent==="1 output path(s) copied","copy all trusted UI paths or lost result");
 const oldOutput=nodes.get("output").children[0].children[1];
 await oldOutput.click();await settle();
 ensure(calls.some(c=>c.cmd==="reveal_output"&&c.args.expectedToken===conversion.args.operationId&&c.args.index===0&&!("text" in c.args)),"output reveal missing");
 const outputRow=nodes.get("output").children[0],copyOutput=outputRow.children[2],openOutput=outputRow.children[3];
 await copyOutput.click();await settle();
 ensure(nodes.get("status").textContent==="Output path copied"&&calls.some(c=>c.cmd==="output_file_action"&&c.args.expectedToken===conversion.args.operationId&&c.args.index===0&&c.args.action==="copy_path"&&Object.keys(c.args).length===3),"output copy used wrong native identity");
 await openOutput.click();await settle();ensure(nodes.get("status").textContent==="Cancelled"&&calls.some(c=>c.cmd==="output_file_action"&&c.args.action==="open_document"),"native output open cancellation not shown");
 unknownOutput=true;await copyOutput.click();await settle();ensure(nodes.get("status").textContent.includes("outcome unavailable"),"unknown output acknowledgement appeared successful");unknownOutput=false;
 cancelFolder=true;await nodes.get("form").events.submit({preventDefault(){}});await settle();cancelFolder=false;
 ensure(nodes.get("output").children[0].children[0].textContent.includes("output.png")&&nodes.get("status").textContent.includes("previous results retained"),"cancelled folder picker lost previous committed output");
 await nodes.get("output").children[0].children[1].click();await settle();ensure(calls.filter(c=>c.cmd==="reveal_output").at(-1).args.expectedToken===conversion.args.operationId,"preserved result lost its native operation token");
 failProcess=true;await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(calls.filter(c=>c.cmd==="image_output_available").at(-1).args.expectedToken===conversion.args.operationId&&nodes.get("status").textContent.includes("previous results retained"),"failed job did not reconcile prior native output");
 ensure(!nodes.get("copy-output-paths").disabled&&nodes.get("output").children[0].children[0].textContent.includes("output.png"),"verified prior output lost after failed job");
 previousAvailable=false;await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(nodes.get("copy-output-paths").disabled&&nodes.get("output").children[0].children[1].disabled&&nodes.get("status").textContent.includes("without actions"),"unknown committed output became actionable");
 failProcess=false;previousAvailable=true;
 nodes.get("resize-enabled").checked=true;await nodes.get("resize-enabled").events.change();
 ensure(!nodes.get("width").disabled&&!nodes.get("height").disabled,"explicit resize did not enable dimensions");
 const beforeInvalid=calls.filter(c=>c.cmd==="process_images").length;
 nodes.get("width").value="16000";nodes.get("height").value="16000";
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(calls.filter(c=>c.cmd==="process_images").length===beforeInvalid&&nodes.get("output").children[0].children[0].textContent.includes("output.png"),"oversize bounds revoked prior output or reached native processing");
 nodes.get("width").value="640";nodes.get("height").value="480";nodes.get("format").value="jpg";await nodes.get("format").events.change();nodes.get("quality").value="0";
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 ensure(calls.filter(c=>c.cmd==="process_images").length===beforeInvalid&&nodes.get("status").textContent.includes("quality")&&nodes.get("output").children.length===1,"invalid quality discarded prior output");
 nodes.get("quality").value="70";
 await nodes.get("form").events.submit({preventDefault(){}});await settle();
 conversion=calls.filter(c=>c.cmd==="process_images").at(-1);
 ensure(conversion.args.resizeEnabled&&conversion.args.width===640&&conversion.args.height===480&&conversion.args.quality===70,"resize and compression settings lost");
 const revealCount=calls.filter(c=>c.cmd==="reveal_output").length;
 await oldOutput.click();await settle();
 ensure(calls.filter(c=>c.cmd==="reveal_output").length===revealCount,"obsolete output control remained actionable");
 const oldActions=calls.filter(c=>c.cmd==="output_file_action").length;await copyOutput.click();await openOutput.click();await settle();ensure(calls.filter(c=>c.cmd==="output_file_action").length===oldActions,"detached output buttons dispatched old action");
 failChoose=true;await nodes.get("choose").click();await settle();
 ensure(nodes.get("ocr-result").value===""&&nodes.get("copy-ocr").disabled&&nodes.get("status").textContent.includes("Picker response lost"),"failed picker acknowledgement retained stale OCR");
 failChoose=false;await nodes.get("ocr").click();await settle();
 failReload=true;await nodes.get("reload-images").click();await settle();
 ensure(nodes.get("files").children.length===0&&nodes.get("ocr-result").value==="","failed reload retained stale input/output");
 ensure(nodes.get("ocr").disabled&&nodes.get("process").disabled&&nodes.get("copy-ocr").disabled,"failed reload left stale actions enabled");
 ensure(nodes.get("copy-output-paths").disabled&&nodes.get("output-summary").textContent==="","failed reload left stale output paths copyable");
 const count=calls.filter(c=>c.cmd==="copy_ocr_text").length;await nodes.get("copy-ocr").click();await settle();
 ensure(calls.filter(c=>c.cmd==="copy_ocr_text").length===count,"failed reload allowed stale OCR copy");
 failReload=false;await nodes.get("reload-images").click();await settle();
 ensure(!nodes.get("ocr").disabled&&!nodes.get("process").disabled,"recovery did not re-enable image operations");
 await nodes.get("ocr").click();await settle();
 const priorOcrCalls=calls.filter(c=>c.cmd==="recognize_images").length;nodes.get("ocr-language").value="invalid-lang";await nodes.get("ocr").click();await settle();
 ensure(calls.filter(c=>c.cmd==="recognize_images").length===priorOcrCalls&&nodes.get("ocr-result").value==="recognized\r\ntext","invalid language destroyed current OCR result");
 nodes.get("ocr-language").value="en-US";await nodes.get("ocr-language").events.change();
 ensure(nodes.get("copy-ocr").disabled&&nodes.get("ocr-result").value==="","language switch retained obsolete OCR");
 failLanguages=true;await nodes.get("reload-ocr-languages").click();await settle();
 ensure(nodes.get("ocr-language").value==="en-US"&&nodes.get("ocr-language-status").textContent.includes("Unavailable"),"failed enumeration silently replaced language");
 failLanguages=false;languages=[{tag:"ru-RU",name:"Русский"}];await nodes.get("reload-ocr-languages").click();await settle();
 ensure(nodes.get("ocr-language").value===""&&nodes.get("ocr-language-status").textContent.includes("Previous language unavailable"),"removed language not surfaced");
 await nodes.get("ocr").click();await settle();
 ensure(calls.filter(c=>c.cmd==="recognize_images").at(-1).args.language===null,"automatic OCR mode not passed");
 holdProcess=true;
 const processing=nodes.get("form").events.submit({preventDefault(){}});await settle();
 const active=calls.filter(c=>c.cmd==="process_images").at(-1).args;
 ensure(!nodes.get("cancel-operation").disabled&&nodes.get("controls").disabled,"cancel unavailable during processing");
 progressReply={phase:"convert",completed:1,total:2,cancelled:false};await intervals[0]();await settle();
 ensure(!nodes.get("job-progress").hidden&&nodes.get("job-progress").value===1&&nodes.get("job-progress").max===2&&nodes.get("job-progress-label").textContent.includes("1/2"),"native progress not displayed");
 ensure(calls.some(c=>c.cmd==="image_operation_progress"&&c.args.operationId===active.operationId),"progress queried wrong operation");
 failProgress=true;
 await intervals[0]();
 ensure(!nodes.get("job-progress").hidden,"transient progress failure immediately removed last known progress");
 await intervals[0]();
 ensure(nodes.get("job-progress").hidden&&nodes.get("job-progress-label").textContent.includes("Progress unavailable"),"repeated progress errors were hidden");
 ensure(!nodes.get("job-progress-label").textContent.includes("Private progress")&&!nodes.get("cancel-operation").disabled,"progress error leaked details or blocked cancellation");
 failProgress=false;await intervals[0]();
 ensure(!nodes.get("job-progress").hidden&&nodes.get("job-progress-label").textContent.includes("1/2"),"valid progress did not recover");
 const savedProgress=progressReply;progressReply={phase:"unknown",total:2,completed:0,cancelled:false};
 await intervals[0]();await intervals[0]();
 ensure(nodes.get("job-progress").hidden&&nodes.get("job-progress-label").textContent.includes("Progress unavailable"),"malformed progress was silently ignored");
 progressReply=savedProgress;await intervals[0]();
 unknownCancel=true;await nodes.get("cancel-operation").click();await settle();ensure(!nodes.get("cancel-operation").disabled&&nodes.get("status").textContent.includes("outcome unavailable"),"unknown cancellation falsely acknowledged");unknownCancel=false;
 await nodes.get("cancel-operation").click();await settle();
 ensure(calls.some(c=>c.cmd==="cancel_image_operation"&&c.args.operationId===active.operationId),"cancel not bound to active operation");
 holdProgress=true;const lateProgress=intervals[0]();await settle();
 const resolveLateProgress=resolveProgress;
 resolveProcess({saved:["partial.png"],sizes:[{input_bytes:1024,output_bytes:2048,width:null,height:null}],failed:[],cancelled:true,token:null,preserved:false,operation_id:active.operationId});await processing;await settle();holdProcess=false;
 ensure(nodes.get("job-progress").hidden&&nodes.get("job-progress-label").textContent==="","completed operation retained progress");
 ensure(nodes.get("cancel-operation").disabled&&nodes.get("status").textContent==="Cancelled · 1 files saved · 0 failed","partial cancellation result lost");
 ensure(nodes.get("output").children[0].children.slice(1).every(b=>b.disabled),"unbound output still offered actions");
 ensure(nodes.get("output").children[0].children[0].textContent.includes("100.0% larger")&&!nodes.get("output").children[0].children[0].textContent.includes("×"),"larger PDF output mislabeled as compression or image dimensions");
 holdOcr=true;const ocrPending=nodes.get("ocr").click();await settle();
 const currentOcr=calls.filter(c=>c.cmd==="recognize_images").at(-1).args;
 ensure(currentOcr.operationId!==active.operationId&&!nodes.get("cancel-operation").disabled,"OCR reused earlier operation identity");
 const nextProgress=intervals[0]();await settle();
 ensure(calls.filter(c=>c.cmd==="image_operation_progress").at(-1).args.operationId===currentOcr.operationId,"obsolete pending progress blocked the next operation");
 const progressCalls=calls.filter(c=>c.cmd==="image_operation_progress").length;
 resolveLateProgress({phase:"convert",completed:2,total:2,cancelled:true});await lateProgress;await settle();
 ensure(nodes.get("job-progress").hidden&&nodes.get("job-progress-label").textContent==="","late progress replaced the next operation's state");
 await intervals[0]();await settle();
 ensure(calls.filter(c=>c.cmd==="image_operation_progress").length===progressCalls,"obsolete progress released a newer request's lease");
 resolveProgress({phase:"ocr",completed:0,total:1,cancelled:false});await nextProgress;holdProgress=false;await settle();
 ensure(!nodes.get("job-progress").hidden&&nodes.get("job-progress-label").textContent.includes("Recognizing images"),"current progress did not recover after obsolete request");
 await nodes.get("cancel-operation").click();await settle();
 ensure(calls.filter(c=>c.cmd==="cancel_image_operation").at(-1).args.operationId===currentOcr.operationId,"OCR cancel targeted old job");
 resolveOcr({text:"partial recognition",token:"partial",recognized:1,empty:0,failed:[],cancelled:true,operation_id:currentOcr.operationId});await ocrPending;await settle();
 ensure(nodes.get("status").textContent.startsWith("Cancelled · 1 recognized")&&!nodes.get("copy-ocr").disabled,"cancelled OCR did not retain completed recognition");
 holdOcr=true;const hiddenRecognition=nodes.get("ocr").click();await settle();
 const priorRow=nodes.get("files").children[0].children[3];
 document.hidden=true;document.events.visibilitychange();
 ensure(nodes.get("files").children.length===0&&nodes.get("output").children.length===0&&nodes.get("ocr-result").value===""&&nodes.get("controls").disabled&&nodes.get("cancel-operation").disabled,"hidden image tools retained private DOM or active controls");
 const hiddenCalls=calls.length;await priorRow.click();await settle();
 ensure(calls.length===hiddenCalls,"hidden image row dispatched IPC");
 resolveOcr({text:"finished while minimized",token:"hidden-result",recognized:1,empty:0,failed:[],cancelled:false,operation_id:calls.filter(c=>c.cmd==="recognize_images").at(-1).args.operationId});await hiddenRecognition;holdOcr=false;
 ensure(nodes.get("ocr-result").value===""&&nodes.get("status").textContent==="Image tools hidden","late OCR response exposed hidden data");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("ocr-result").value==="finished while minimized"&&!nodes.get("copy-ocr").disabled&&nodes.get("files").children.length===1,"revealing image tools discarded a completed OCR result");
 await nodes.get("copy-ocr").click();await settle();
 ensure(calls.filter(c=>c.cmd==="copy_ocr_text").at(-1).args.expectedToken==="hidden-result","revealed OCR lost its native result token");
 const beforeRow=calls.length;await priorRow.click();await settle();
 ensure(calls.length===beforeRow,"obsolete image row remained actionable after reveal");
 holdProcess=true;const hiddenConversion=nodes.get("form").events.submit({preventDefault(){}});await settle();
 const operation=calls.filter(c=>c.cmd==="process_images").at(-1).args.operationId;
 document.hidden=true;document.events.visibilitychange();
 resolveProcess({saved:["minimized-output.png"],sizes:[{input_bytes:2048,output_bytes:1024}],failed:[],cancelled:false,token:operation,preserved:false,operation_id:operation});await hiddenConversion;holdProcess=false;
 ensure(nodes.get("output").children.length===0,"late conversion exposed hidden paths");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("output").children[0].children[0].textContent.startsWith("minimized-output.png")&&!nodes.get("output").children[0].children[1].disabled,"revealing image tools discarded completed files");
 await nodes.get("output").children[0].children[1].click();await settle();
 ensure(calls.filter(c=>c.cmd==="reveal_output").at(-1).args.expectedToken===operation,"revealed output lost native operation identity");
 await nodes.get("append-images").click();await settle();ensure(calls.filter(c=>c.cmd==="append_images").at(-1).args.expectedToken==="2"&&nodes.get("output").children.length===1,"cancelled add invalidated completed output");
 appendReply={status:"rejected",message:"Choose up to 20 images in total"};await nodes.get("append-images").click();await settle();ensure(nodes.get("output").children.length===1&&nodes.get("status").textContent.includes("20 images"),"rejected append invalidated reviewed output");
 rejectChoose=true;await nodes.get("choose").click();await settle();rejectChoose=false;ensure(nodes.get("output").children.length===1&&nodes.get("status").textContent.includes("20 local image"),"rejected replacement discarded reviewed output");
 appendReply={status:"selected",selection:{files:[{path:"new.png"}],token:"2"}};await nodes.get("append-images").click();await settle();ensure(nodes.get("output").children.length===1&&nodes.get("status").textContent==="No new images added","duplicate selection invalidated results");
 appendReply={status:"selected",selection:{files:[{path:"new.png"},{path:"added.png"}],token:"4"}};await nodes.get("append-images").click();await settle();ensure(nodes.get("files").children.length===2&&nodes.get("files").children[1].children[0].textContent==="2. added.png"&&nodes.get("output").children.length===0,"append did not retain order or invalidate obsolete output");
 appendReply={status:"selected",selection:{files:Array.from({length:20},(_,i)=>({path:i+".png"})),token:"5"}};await nodes.get("append-images").click();await settle();ensure(nodes.get("append-images").disabled,"full image batch still offered add");
 holdProcess=true;const wrongOutput=nodes.get("form").events.submit({preventDefault(){}});await settle();
 resolveProcess({saved:["unverified.png"],sizes:[{input_bytes:1,output_bytes:1}],failed:[],cancelled:false,token:"other:9",preserved:false,operation_id:"other:9"});await wrongOutput;await settle();holdProcess=false;
 ensure(nodes.get("output").children.length===0&&nodes.get("copy-output-paths").disabled&&nodes.get("status").textContent.includes("Invalid processing response"),"foreign operation result became actionable");
 holdProcess=true;const incomplete=nodes.get("form").events.submit({preventDefault(){}});await settle();
 const incompleteId=calls.filter(c=>c.cmd==="process_images").at(-1).args.operationId;
 resolveProcess({saved:["only-one.png"],sizes:[{input_bytes:1,output_bytes:1}],failed:[],cancelled:false,token:incompleteId,preserved:false,operation_id:incompleteId});await incomplete;await settle();holdProcess=false;
 ensure(nodes.get("output").children.length===0&&nodes.get("status").textContent.includes("Invalid processing response"),"incomplete successful batch became actionable");
 holdOcr=true;const wrongOcr=nodes.get("ocr").click();await settle();
 resolveOcr({text:"foreign result",token:"foreign",recognized:1,empty:19,failed:[],cancelled:false,operation_id:"other:9"});await wrongOcr;holdOcr=false;
 ensure(nodes.get("ocr-result").value===""&&nodes.get("copy-ocr").disabled&&nodes.get("save-ocr").disabled&&nodes.get("status").textContent.includes("Invalid OCR result"),"foreign OCR operation result became actionable");
 const appendCount=calls.filter(c=>c.cmd==="append_images").length;await nodes.get("append-images").click();await settle();ensure(calls.filter(c=>c.cmd==="append_images").length===appendCount,"full batch attempted to append");
 return tally.count();
}
async function panelRaceSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[],windowEvents={};
 const context={interactive:true,context_stamp:"race",context:{snapshot:{kind:"empty",status:"ready",has_files:false,image_available:false,source:"clipboard",sequence:null,preview:null},executable:"",target_token:null,call_control:null,actions:[],builtins:[],quick_apps:[]},profile:{pinned_widgets:["microphone","call_timer","volume","playback"],show_brand:false,show_context_info:false,show_context:true,show_call:true,show_media:true,show_clipboard:true,edge:"bottom",theme:"dark"},clipboard_enabled:true,selection_enabled:true,history_enabled:false,media:{media_available:true,microphone:{muted:false,device_token:"mic-a"},speaker:{volume:40,muted:false,device_token:"speaker-a"},media:null},call_timer:{elapsed:null,token:"0"}};
 let pending=null,hold=false,fail=false,holdMic=false,holdTimer=false,resolveMic,resolveTimer,failMic=false,failSpeaker=false,holdSpeaker=false,resolveSpeaker,holdBuiltin=false,resolveBuiltin,holdValidation=false,resolveValidation,failCallTimer=false;
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
 if(cmd==="panel_context"){if(fail)throw Error("panel unavailable");if(hold)return new Promise(r=>pending=r);return context;}
 if(cmd==="validate_panel_context"&&holdValidation)return new Promise(r=>resolveValidation=r);
 if(cmd==="microphone"){if(failMic)throw Error("audio timeout");if(holdMic)return new Promise(r=>resolveMic=r);return {muted:true,device_token:"mic-a"};}
 if(cmd==="timer_set"){if(failCallTimer)throw Error("Call timer changed");if(holdTimer)return new Promise(r=>resolveTimer=r);return {elapsed:args.running?0:null,token:"1"};}
 if(cmd==="speaker_volume"){if(failSpeaker)throw Error("speaker timeout");if(holdSpeaker)return new Promise(r=>resolveSpeaker=r);return {volume:40,muted:true,device_token:"speaker-a"};}
 if(cmd==="run_builtin"&&holdBuiltin)return new Promise(r=>resolveBuiltin=r);
 }}},addEventListener:(name,fn)=>windowEvents[name]=fn};
 const api=new Function("window","document","setInterval",page.js+"\nreturn {poll};")(window,document,()=>0);
 ensure(nodes.get("capture").disabled&&nodes.get("microphone").disabled,"unknown initial capture/audio state exposed");
 await settle();
 ensure(!nodes.get("microphone").hidden&&!nodes.get("timer").hidden&&!nodes.get("controls").hidden&&nodes.get("widgets").children.filter(n=>n.dataset.pin==="volume").every(n=>!n.hidden),"audio race test requires actual visible pinned controls");
 const system=async()=>{if(nodes.get("tool-tabs").hidden)await nodes.get("tools").click();await nodes.get("tool-system").click();ensure(!nodes.get("capture").hidden&&!nodes.get("controls").hidden,"system control not visible");};
 hold=true;const old=api.poll();await settle();await nodes.get("microphone").click();
 pending(context);await old;ensure(nodes.get("microphone").textContent==="Mic muted","late poll reverted microphone");
 ensure(calls.filter(c=>c.cmd==="microphone").at(-1).args.muted===true,"Mic on did not request explicit mute");
 const oldTimer=api.poll();await settle();await nodes.get("timer").click();pending(context);await oldTimer;
 ensure(nodes.get("timer").textContent.includes("Stop"),"late poll reverted timer");
 hold=false;await api.poll();
 holdMic=true;const mic=nodes.get("microphone").click();await settle();
 const beforeMic=calls.filter(c=>c.cmd==="panel_context").length;
 await api.poll();ensure(calls.filter(c=>c.cmd==="panel_context").length===beforeMic,"poll started during microphone mutation");
 const beforeConcurrent=calls.length;await nodes.get("timer").click();await nodes.get("capture").click();await settle();
 ensure(calls.length===beforeConcurrent,"concurrent panel mutation bypassed active microphone operation");
 resolveMic({muted:true,device_token:"mic-a"});await mic;holdMic=false;
 ensure(nodes.get("microphone").textContent==="Mic muted","mic completion not reflected");
 ensure(calls.filter(c=>c.cmd==="microphone").every(c=>c.args.expectedDevice==="mic-a"&&typeof c.args.muted==="boolean"),"microphone mutation lost displayed endpoint or explicit mute state");
 holdTimer=true;const timer=nodes.get("timer").click();await settle();
 const beforeTimer=calls.filter(c=>c.cmd==="panel_context").length;
 await api.poll();ensure(calls.filter(c=>c.cmd==="panel_context").length===beforeTimer,"poll started during call timer mutation");
 resolveTimer({elapsed:0,token:"1"});await timer;holdTimer=false;
 ensure(nodes.get("timer").textContent.includes("Stop"),"timer completion not reflected");
 ensure(calls.filter(c=>c.cmd==="timer_set").at(-1).args.running===true&&calls.filter(c=>c.cmd==="timer_set").at(-1).args.expectedToken==="0","call timer start not bound to displayed generation");
 failCallTimer=true;await nodes.get("timer").click();await settle();
 ensure(nodes.get("timer").disabled&&nodes.get("timer").textContent==="Timer unavailable","stale call timer remained actionable");
 failCallTimer=false;await api.poll();
 ensure(!nodes.get("timer").disabled,"call timer did not recover after conflict");
 await api.poll();
 await nodes.get("widgets").children.find(b=>b.textContent==="Speaker mute").click();await settle();
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Unmute speaker"),"speaker action result missing");
 ensure(nodes.get("widgets").children.filter(b=>["Unmute speaker","Volume +","Volume −"].includes(b.textContent)).every(b=>b.dataset.iconOnly==="true"&&b.dataset.icon&&b.title===b.textContent&&b.getAttribute("aria-label")===b.textContent),"speaker controls were not accessible icon controls");
 ensure(nodes.get("widgets").children.find(b=>b.textContent==="Unmute speaker").getAttribute("aria-pressed")==="true","speaker mute state was not exposed");
 ensure(calls.some(c=>c.cmd==="speaker_volume"&&c.args.muted===true&&c.args.expectedDevice==="speaker-a"),"panel mute lost displayed endpoint");
 await nodes.get("widgets").children.find(b=>b.textContent==="Volume +").click();await settle();
 ensure(calls.some(c=>c.cmd==="speaker_volume"&&c.args.delta===5&&c.args.volume===null&&c.args.expectedDevice==="speaker-a"),"volume increment bypassed identified endpoint");
 await api.poll();ensure(nodes.get("widgets").children.some(b=>b.textContent==="Speaker mute"),"unchanged backend snapshot did not reconcile local speaker");
  const slider=nodes.get("widgets").children.find(b=>b.className==="volume-control").children.find(b=>b.type==="range");
  const beforeCancelled=calls.filter(c=>c.cmd==="speaker_volume").length;
  slider.events.pointerdown();slider.value="5";slider.events.input();slider.events.pointercancel();await slider.events.change();await settle();
  ensure(calls.filter(c=>c.cmd==="speaker_volume").length===beforeCancelled,"cancelled panel slider dispatched a volume mutation");
  slider.events.pointerdown();slider.value="9";windowEvents.pointercancel();await slider.events.change();await settle();
  ensure(calls.filter(c=>c.cmd==="speaker_volume").length===beforeCancelled,"global pointer cancellation dispatched stale volume");
  slider.events.keydown({key:"ArrowRight"});slider.value="41";await slider.events.change();await settle();
  ensure(calls.filter(c=>c.cmd==="speaker_volume").length===beforeCancelled+1,"keyboard volume did not recover after global cancellation");
 await system();await nodes.get("capture").click();ensure(nodes.get("capture").dataset.icon==="clipboard-off","paused clipboard did not change glyph");await system();await nodes.get("capture").click();ensure(nodes.get("capture").dataset.icon==="clipboard","resumed clipboard did not restore glyph");
 const changes=calls.filter(c=>c.cmd==="set_clipboard_enabled");ensure(changes.length===2&&!changes[0].args.enabled&&changes[1].args.enabled,"consecutive capture toggles used stale state");
 await system();await nodes.get("selection").click();await system();await nodes.get("selection").click();
 const selections=calls.filter(c=>c.cmd==="set_selection_enabled");ensure(selections.length===2&&!selections[0].args.enabled&&selections[1].args.enabled,"consecutive selection toggles used stale state");
 fail=true;await api.poll();
 ensure(nodes.get("capture").disabled&&nodes.get("selection").disabled&&nodes.get("timer").disabled,"failed poll left stateful controls available");
 ensure(!nodes.get("widgets").children.some(b=>b.textContent==="Speaker mute"),"failed poll retained media actions");
 fail=false;await api.poll();
 ensure(!nodes.get("capture").disabled&&!nodes.get("microphone").disabled,"recovered poll did not restore controls");
 failMic=true;await nodes.get("microphone").click();
 ensure(nodes.get("microphone").disabled&&nodes.get("microphone").textContent==="Mic unavailable","failed microphone operation left obsolete state");
 failMic=false;await api.poll();
 ensure(!nodes.get("microphone").disabled,"successful poll did not recover microphone");
 failSpeaker=true;await nodes.get("widgets").children.find(b=>b.textContent==="Speaker mute").click();
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Toggle system mute"),"failed speaker operation left obsolete mute state");
 ensure(!nodes.get("widgets").children.some(b=>b.textContent==="Speaker mute"||b.textContent==="Unmute speaker"),"stale speaker action still available");
 failSpeaker=false;await api.poll();
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Speaker mute"),"speaker recovery missing");
 const invalidSlider=nodes.get("widgets").children.find(b=>b.className==="volume-control").children.find(b=>b.type==="range");const beforeInvalid=calls.filter(c=>c.cmd==="speaker_volume").length;invalidSlider.value="101";await invalidSlider.events.change();ensure(calls.filter(c=>c.cmd==="speaker_volume").length===beforeInvalid,"invalid slider value reached native mutation");
 holdSpeaker=true;const differentSpeaker=nodes.get("widgets").children.find(b=>b.textContent==="Volume +").click();await settle();resolveSpeaker({volume:90,muted:false,device_token:"different"});await differentSpeaker;holdSpeaker=false;ensure(!nodes.get("widgets").children.some(b=>b.textContent==="Volume +"),"wrong endpoint reply replaced reviewed speaker");
 await api.poll();context.media.speaker={volume:101,muted:false,device_token:"speaker-a"};await api.poll();ensure(!nodes.get("widgets").children.some(b=>b.className==="volume-control"),"invalid native speaker snapshot exposed slider");context.media.speaker={volume:40,muted:false,device_token:"speaker-a"};await api.poll();
 holdMic=true;const differentMic=nodes.get("microphone").click();await settle();resolveMic({muted:true,device_token:"different"});await differentMic;holdMic=false;ensure(nodes.get("microphone").disabled,"wrong microphone endpoint reply became actionable");await api.poll();
 context.media.media={title:"Unknown player",artist:"",app:"",playing:true,can_play:true,can_pause:true,can_toggle:true,can_next:true,can_previous:true};
 await api.poll();
 ensure(!nodes.get("widgets").children.some(b=>["Pause","Next","Previous"].includes(b.textContent)),"unidentified media exposed unbound session actions");
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Media controls unavailable"),"unidentified session not explained");
 context.media.media={...context.media.media,app:"player.exe"};
 await api.poll();ensure(nodes.get("widgets").children.some(b=>b.textContent==="Pause"),"identified session did not recover");
 const reviewedMedia=context.media.media;
 context.media.media_available=false;await api.poll();
 ensure(!nodes.get("widgets").children.some(b=>b.textContent.includes("Unknown player")),"unavailable media retained stale title");
 context.media.media=null;await api.poll();
 ensure(!nodes.get("widgets").children.some(b=>["Pause","Play / pause","Next","Previous"].includes(b.textContent))&&nodes.get("widgets").children.some(b=>b.textContent==="Media controls unavailable"),"native media failure appeared to be absent session");
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Volume +"),"media failure suppressed speaker controls");
 context.media.media_available=true;await api.poll();
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Play / pause"),"confirmed absence did not restore generic control");
 context.media.media={...reviewedMedia,playing:"false"};await api.poll();
 ensure(!nodes.get("widgets").children.some(b=>["Pause","Play","Play / pause","Next","Previous"].includes(b.textContent))&&nodes.get("widgets").children.some(b=>b.textContent==="Media controls unavailable"),"malformed media state offered an unreviewed playback action");
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Volume +"),"malformed media blocked independent speaker controls");
 context.media.media=reviewedMedia;await api.poll();ensure(nodes.get("widgets").children.some(b=>b.textContent==="Pause"),"valid media response did not restore playback");
 // Calls must retain speaker controls even when music playback is hidden.
 context.profile.show_call=true;context.profile.show_media=false;await api.poll();
 ensure(nodes.get("widgets").children.some(b=>b.textContent==="Volume +"),"call-only profile lost speaker controls");
 ensure(!nodes.get("widgets").children.some(b=>["Pause","Next","Previous","Play / pause"].includes(b.textContent)),"call-only profile exposed music controls");
 await nodes.get("widgets").children.find(b=>b.textContent==="Volume +").click();await settle();
 ensure(calls.some(c=>c.cmd==="speaker_volume"&&c.args.delta===5&&c.args.expectedDevice==="speaker-a"),"call speaker operation lost endpoint identity");
 context.profile.show_media=true;await api.poll();
 ensure(nodes.get("widgets").children.filter(b=>b.textContent==="Volume +").length===1,"call and music widgets duplicated volume controls");
 context.profile.show_call=false;context.profile.show_media=false;await api.poll();
 ensure(!nodes.get("widgets").children.some(b=>b.textContent==="Volume +"||b.textContent==="Speaker mute"),"disabled call and music widgets retained audio actions");
 context.profile.show_call=true;context.profile.show_media=true;
 context.profile.show_preview=true;context.context_stamp="selection";
 context.context.snapshot={preview:"private selection",text:"unreviewed raw secret",kind:"text",status:"ready",source:"selection",sequence:null,has_files:false,image_available:false};
 context.context.builtins=[{id:"copy",label:"Copy",value:""}];
 await api.poll();ensure(nodes.get("preview").textContent==="private selection"&&nodes.get("actions").children.length===1,"selection preview missing or raw data exposed");
 hold=true;const oldSelection=api.poll();await settle();
 windowEvents.blur();
 ensure(nodes.get("preview").hidden&&nodes.get("preview").textContent===""&&nodes.get("actions").children.length===0,"blur retained selection or actions during pending IPC");
 pending(context);await oldSelection;
 ensure(nodes.get("preview").hidden&&nodes.get("actions").children.length===0,"late pre-blur poll restored private selection");
 hold=false;context.context_stamp="new";context.context.snapshot={preview:"new context",kind:"text",status:"ready",source:"clipboard",sequence:123,has_files:false,image_available:false};
 await api.poll();ensure(nodes.get("preview").textContent==="new context","post-blur polling did not recover");
 holdValidation=true;
 const copyCount=calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="copy").length;
 const button=nodes.get("actions").children[0];
 const clicking=button.click();await settle();
 ensure(typeof resolveValidation==="function","action did not await native validation");
 windowEvents.blur();resolveValidation();await clicking;await settle();
 ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="copy").length===copyCount,"validation reply dispatched obsolete action after blur");
 holdValidation=false;await api.poll();
 await nodes.get("actions").children[0].click();await settle();
 ensure(calls.filter(c=>c.cmd==="run_builtin"&&c.args.id==="copy").length===copyCount+1,"fresh action did not recover after blur");
 const oldCopy=nodes.get("actions").children[0],oldWidget=nodes.get("widgets").children.find(b=>b.textContent==="Desktop");
 context.interactive=false;await api.poll();
 ensure(nodes.get("preview").hidden&&nodes.get("preview").textContent===""&&nodes.get("actions").children.length===0&&nodes.get("widgets").children.length===0,"collapsed panel retained sensitive content or widgets");
 ensure(nodes.get("settings").disabled&&nodes.get("refresh").disabled&&nodes.get("microphone").disabled,"collapsed panel retained interactive controls");
 const totalCalls=calls.length;await oldCopy.click();await oldWidget.click();await settle();
 ensure(calls.length===totalCalls,"detached pre-collapse controls dispatched IPC");
 context.interactive=true;await api.poll();
 ensure(nodes.get("preview").textContent==="new context"&&!nodes.get("settings").disabled&&nodes.get("actions").children.length===1,"expanded panel did not restore fresh context");
 context.context_stamp="no-preview";context.context.snapshot={text:"should not render",files:["C:/secret.txt"],kind:"text",status:"ready",preview:null,source:"clipboard",sequence:123,has_files:true,image_available:false};
 await api.poll();ensure(nodes.get("preview").hidden&&nodes.get("preview").textContent==="","panel rendered raw data without native preview");
 context.context_stamp="visibility";context.context.snapshot={preview:"visible private text",kind:"text",status:"ready",source:"selection",sequence:null,has_files:false,image_available:false};
 await api.poll();ensure(nodes.get("preview").textContent==="visible private text","visibility fixture not rendered");
 hold=true;const pendingVisible=api.poll();await settle();
 document.hidden=true;document.events.visibilitychange();
 ensure(nodes.get("preview").hidden&&nodes.get("actions").children.length===0&&nodes.get("widgets").children.length===0,"hidden panel retained private context");
 pending(context);await pendingVisible;hold=false;
 ensure(nodes.get("preview").hidden&&nodes.get("actions").children.length===0,"hidden panel restored an obsolete poll");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("preview").textContent==="visible private text"&&nodes.get("actions").children.length===1,"revealed panel did not recover fresh context");
 const hide=()=>{document.hidden=true;document.events.visibilitychange();};
 const reveal=async()=>{document.hidden=false;document.events.visibilitychange();await settle();};
 holdMic=true;const hiddenMic=nodes.get("microphone").click();await settle();hide();
 resolveMic({muted:true,device_token:"obsolete"});await hiddenMic;holdMic=false;
 ensure(nodes.get("microphone").disabled&&nodes.get("microphone").textContent==="Mic unavailable","hidden panel applied delayed microphone state");
 await reveal();ensure(!nodes.get("microphone").disabled&&nodes.get("microphone").textContent==="Mic on","microphone failed to reload after reveal");
 holdTimer=true;const hiddenTimer=nodes.get("timer").click();await settle();hide();
 resolveTimer({elapsed:100,token:"obsolete"});await hiddenTimer;holdTimer=false;
 ensure(nodes.get("timer").disabled&&nodes.get("timer").textContent==="Timer unavailable","hidden panel applied delayed timer state");
 await reveal();ensure(!nodes.get("timer").disabled&&nodes.get("timer").textContent==="Start call timer","timer failed to reload after reveal");
 holdSpeaker=true;const hiddenSpeaker=nodes.get("widgets").children.find(b=>b.textContent==="Volume +").click();await settle();hide();
 resolveSpeaker({volume:99,muted:true,device_token:"obsolete"});await hiddenSpeaker;holdSpeaker=false;
 ensure(nodes.get("widgets").children.length===0&&nodes.get("status").textContent==="Panel hidden","hidden panel restored speaker or status");
 await reveal();ensure(nodes.get("widgets").children.some(b=>b.textContent==="Speaker mute"),"speaker failed to reload after reveal");
 holdBuiltin=true;const hiddenAction=nodes.get("actions").children[0].click();await settle();hide();
 resolveBuiltin("obsolete operation result");await hiddenAction;holdBuiltin=false;
 ensure(nodes.get("status").textContent==="Panel hidden"&&nodes.get("actions").children.length===0,"hidden panel exposed delayed action status");
 await reveal();ensure(nodes.get("actions").children.length===1,"action strip failed to reload after reveal");
 holdBuiltin=true;const confirmed=nodes.get("actions").children[0].click();await settle();windowEvents.blur();
 resolveBuiltin("Saved: C:/private/file.png");await confirmed;await settle();holdBuiltin=false;
 ensure(nodes.get("status").textContent==="File saved"&&nodes.get("preview").hidden&&nodes.get("actions").children.length===0,"native confirmation blur lost receipt or exposed private path");
 await api.poll();holdBuiltin=true;const declined=nodes.get("actions").children[0].click();await settle();windowEvents.blur();
 resolveBuiltin("Cancelled");await declined;await settle();holdBuiltin=false;
 ensure(nodes.get("status").textContent==="Cancelled","native confirmation blur lost cancellation receipt");
 await api.poll();
 const savedContext=context.context;
 context.context=null;context.context_stamp="unmatched";await api.poll();
 ensure(nodes.get("actions").children.length===0&&nodes.get("capture").disabled,"changed context stamp without payload retained old controls");
 context.context=savedContext;await api.poll();ensure(nodes.get("actions").children.length===1,"panel did not recover from inconsistent snapshot");
 for(const bad of [{source:"unknown"},{kind:"unknown"},{sequence:12},{preview:"x".repeat(102)},{preview:undefined}]){
   context.context={...savedContext,snapshot:{...savedContext.snapshot,...bad}};
   await api.poll();ensure(nodes.get("actions").children.length===0&&nodes.get("capture").disabled&&nodes.get("preview").hidden,"invalid snapshot retained actionable or private state");
   context.context=savedContext;await api.poll();ensure(nodes.get("actions").children.length===1,"valid snapshot failed to recover");
 }
 context.context={...savedContext,call_control:"End call",target_token:null};await api.poll();
 ensure(nodes.get("capture").disabled&&!nodes.get("widgets").children.some(b=>b.textContent==="End call"),"unbound call control accepted");
 context.context=savedContext;context.interactive=undefined;await api.poll();ensure(nodes.get("capture").disabled,"missing native interactivity accepted");
 context.interactive=true;await api.poll();ensure(nodes.get("actions").children.length===1,"valid native interactivity did not recover");
 return tally.count();
}
async function aiSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[];let failInitial=true,failSwitch=true,approve=true,failStore=true,holdRun=false,resolveRun,failCurrent=false,lastRequest=null,copyAvailable=true,holdKeyStatus=false,resolveKeyStatus,malformedConfig=false,unknownCopy=false,unknownCancel=false;
 nodes.get("preset").value="Translate";
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
  if(cmd==="ai_seed")return {text:"selected text",instruction:"",editor_token:"7"};
  if(cmd==="get_ai_config"){
   if(!args&&failInitial){failInitial=false;throw Error("initial load failed");}
   if(args?.provider==="open_ai"&&failSwitch)throw Error("switch failed");
   if(args?.provider==="open_ai"&&failCurrent)throw Error("current provider unavailable");
   const provider=args?.provider||"ollama";if(malformedConfig)return {provider,endpoint:null,model:42};return {provider,endpoint:"https://"+provider+".example/v1",model:provider+"-model"};
  }
  if(cmd==="ai_run"){lastRequest=args.requestId;if(holdRun)return new Promise(r=>resolveRun=r);return {token:lastRequest,text:"answer\r\nnext"};}
  if(cmd==="ai_cancel")return unknownCancel?null:true;
  if(cmd==="ai_key_status"){if(holdKeyStatus)return new Promise(r=>resolveKeyStatus=r);return args.config.provider==="open_ai";}
  if(cmd==="ai_copy_result")return unknownCopy?"unexpected":copyAvailable&&args.expectedToken===lastRequest;
  if(cmd==="ai_store_key"&&failStore)throw Error("Credential storage unavailable");
 }}},confirm:()=>approve};
 new Function("window","document",page.js)(window,document);await settle();
 ensure(nodes.get("text").value==="selected text","initial config failure discarded seed");
 ensure(nodes.get("run").disabled&&nodes.get("store").disabled,"unloaded provider left active");
 await nodes.get("reload-provider").click();await settle();
 ensure(!nodes.get("run").disabled&&nodes.get("provider").value==="ollama","retry did not restore provider");
 ensure(nodes.get("key-status").textContent==="No stored key for this endpoint","local no-key status unavailable");
 holdKeyStatus=true;const checking=nodes.get("check-key").click();await settle();
 nodes.get("endpoint").value="https://edited.example/v1";await nodes.get("endpoint").events.input();
 resolveKeyStatus(true);await checking;await settle();holdKeyStatus=false;
 ensure(nodes.get("key-status").textContent.includes("unknown"),"late key status applied to a different endpoint");
 nodes.get("endpoint").value="https://ollama.example/v1";await nodes.get("endpoint").events.input();
 nodes.get("key").value="secret";nodes.get("provider").value="open_ai";await nodes.get("provider").events.change();await settle();
 ensure(nodes.get("provider").value==="ollama"&&nodes.get("key").value==="","failed switch kept wrong provider or credential");
 await nodes.get("run").click();await settle();
 ensure(calls.some(c=>c.cmd==="ai_run"&&c.args.config.provider==="ollama"&&c.args.text==="selected text"),"request dispatched with wrong provider");
 nodes.get("model").value="unsaved";await nodes.get("model").events.input();
 ensure(nodes.get("result").value===""&&nodes.get("copy").disabled,"edited model retained prior answer or enabled copy");
 approve=false;nodes.get("provider").value="open_ai";await nodes.get("provider").events.change();await settle();
 ensure(nodes.get("provider").value==="ollama"&&nodes.get("model").value==="unsaved","cancelled switch discarded unsaved model");
 await nodes.get("save").click();await settle();
 ensure(calls.some(c=>c.cmd==="save_ai_config"&&c.args.config.model==="unsaved"&&c.args.editorToken==="7"),"model save lost reviewed editor identity");
 failSwitch=false;nodes.get("provider").value="open_ai";await nodes.get("provider").events.change();await settle();
 ensure(nodes.get("model").value==="open_ai-model"&&nodes.get("result").value==="","provider switch left prior result or model");
 ensure(nodes.get("key-status").textContent==="Stored key available for this endpoint"&&nodes.get("key").value==="","stored credential indicator exposed key or failed to follow provider");
 await nodes.get("copy").click();await settle();ensure(!calls.some(c=>c.cmd==="copy_text"||c.cmd==="ai_copy_result"),"empty result overwrote clipboard");
 await nodes.get("run").click();await settle();ensure(!nodes.get("copy").disabled,"valid AI response cannot be copied");
 nodes.get("result").value="answer\nnext";await nodes.get("copy").click();await settle();
 ensure(calls.some(c=>c.cmd==="ai_copy_result"&&c.args.expectedToken===lastRequest)&&!calls.some(c=>c.cmd==="copy_text"),"AI result copy was not bound to native result identity");
 unknownCopy=true;await nodes.get("copy").click();await settle();ensure(nodes.get("copy").disabled&&nodes.get("status").textContent.includes("outcome unavailable"),"unknown copy acknowledgement appeared successful");unknownCopy=false;
 nodes.get("key").value="unsaved replacement";await nodes.get("key").events.input();
 const beforeKey=calls.filter(c=>c.cmd==="ai_run").length;await nodes.get("run").click();await settle();
 ensure(calls.filter(c=>c.cmd==="ai_run").length===beforeKey&&nodes.get("status").textContent.includes("Store or clear"),"request ignored a typed replacement key");
 await nodes.get("clear-key").click();ensure(nodes.get("key").value===""&&!calls.some(c=>c.cmd==="ai_delete_key"),"clearing typed key deleted stored credentials");
 nodes.get("instruction").value="я".repeat(2049);await nodes.get("instruction").events.input();await nodes.get("run").click();await settle();
 ensure(calls.filter(c=>c.cmd==="ai_run").length===beforeKey&&nodes.get("input-budget").textContent.includes("4098 / 4096")&&nodes.get("status").textContent.includes("byte limit"),"multibyte instruction bypassed native-size preflight");nodes.get("instruction").value="Translate";
 const beforeBlank=calls.filter(c=>c.cmd==="ai_run").length;nodes.get("instruction").value=" ";await nodes.get("run").click();await settle();ensure(calls.filter(c=>c.cmd==="ai_run").length===beforeBlank&&nodes.get("status").textContent.includes("nonblank"),"blank instruction reached provider");nodes.get("instruction").value="Translate";
 holdRun=true;const pending=nodes.get("run").click();await settle();
 nodes.get("text").value="changed input";await nodes.get("text").events.input();
 resolveRun({token:lastRequest,text:"obsolete"});await pending;await settle();holdRun=false;
 ensure(nodes.get("copy").disabled&&nodes.get("result").value==="","late AI response restored obsolete result");
 await nodes.get("run").click();await settle();
 ensure(!nodes.get("copy").disabled,"AI response did not recover after input change");
 holdRun=true;const cancelled=nodes.get("run").click();await settle();
 ensure(!nodes.get("cancel-ai").disabled&&nodes.get("run").disabled,"AI cancel unavailable during request");
 unknownCancel=true;await nodes.get("cancel-ai").click();await settle();ensure(!nodes.get("cancel-ai").disabled&&nodes.get("status").textContent.includes("outcome unavailable"),"unknown cancellation falsely acknowledged");unknownCancel=false;
 await nodes.get("cancel-ai").click();await settle();
 ensure(calls.some(c=>c.cmd==="ai_cancel"&&c.args.requestId===lastRequest),"AI cancel not bound to request");
 resolveRun({token:lastRequest,text:"cancelled response"});await cancelled;await settle();holdRun=false;
 ensure(nodes.get("copy").disabled&&nodes.get("result").value===""&&nodes.get("cancel-ai").disabled,"cancelled response became actionable");
 await nodes.get("run").click();await settle();copyAvailable=false;await nodes.get("copy").click();await settle();
 ensure(nodes.get("copy").disabled&&nodes.get("result").value==="","obsolete native result remained copyable");
 copyAvailable=true;await nodes.get("run").click();await settle();
 ensure(!nodes.get("copy").disabled,"fresh request did not recover after cancellation");
 nodes.get("key").value="endpoint-specific-key";
 nodes.get("endpoint").value="https://other.example/v1";await nodes.get("endpoint").events.input();
 ensure(nodes.get("key").value===""&&nodes.get("copy").disabled,"endpoint edit retained key or stale result");
 ensure(nodes.get("key-status").textContent.includes("unknown"),"endpoint edit retained old credential status");
 nodes.get("key").value="new-key";approve=false;nodes.get("provider").value="ollama";await nodes.get("provider").events.change();await settle();
 ensure(nodes.get("provider").value==="open_ai"&&nodes.get("key").value==="new-key","cancelled provider switch discarded typed key");
 await nodes.get("store").click();await settle();
 ensure(nodes.get("key").value==="new-key"&&nodes.get("status").textContent.includes("Credential storage unavailable"),"failed key storage discarded retry input or hid error");
 failStore=false;await nodes.get("store").click();await settle();
 ensure(nodes.get("key").value===""&&nodes.get("status").textContent==="Key stored","successful credential write did not clear password field");
 ensure(nodes.get("key-status").textContent==="Stored key available for this endpoint","successful credential write did not update status");
 const stores=calls.filter(c=>c.cmd==="ai_store_key");
 ensure(stores.length===2&&stores.every(c=>c.args.config.provider==="open_ai"&&c.args.config.endpoint==="https://other.example/v1"&&c.args.editorToken==="7"),"key retry missing or used wrong endpoint/editor");
 approve=true;failCurrent=true;
 await nodes.get("reload-provider").click();await settle();
 ensure(nodes.get("run").disabled&&nodes.get("store").disabled&&nodes.get("copy").disabled,"failed current-provider reload retained active stale settings");
 const oldRequests=calls.filter(c=>c.cmd==="ai_run").length;
 await nodes.get("run").click();await settle();
 ensure(calls.filter(c=>c.cmd==="ai_run").length===oldRequests,"unavailable provider submitted a request");
 failCurrent=false;malformedConfig=true;await nodes.get("reload-provider").click();await settle();
 ensure(nodes.get("run").disabled&&nodes.get("endpoint").value===""&&nodes.get("model").value==="","malformed provider response enabled controls");
 malformedConfig=false;await nodes.get("reload-provider").click();await settle();
 ensure(!nodes.get("run").disabled,"provider reload did not recover");
 ensure(calls.filter(c=>c.cmd==="ai_key_status").every(c=>c.args.editorToken==="7"),"credential status not bound to editor");
 await nodes.get("delete").click();await settle();
 ensure(calls.some(c=>c.cmd==="ai_delete_key"&&c.args.editorToken==="7"),"credential deletion lost editor identity");
 nodes.get("text").value="unsaved private draft";nodes.get("instruction").value="unsaved instruction";
 nodes.get("key").value="unsaved secret";await nodes.get("key").events.input();document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();
 ensure(nodes.get("key").value===""&&nodes.get("status").textContent.includes("cleared"),"hide/reveal retained typed key");
 holdRun=true;const minimized=nodes.get("run").click();await settle();
 const minimizedId=lastRequest;
 document.hidden=true;document.events.visibilitychange();
 ensure(["text","instruction","result","key"].every(id=>nodes.get(id).value===""),"hidden AI editor retained displayed private data");
 ensure(["run","copy","store","cancel-ai"].every(id=>nodes.get(id).disabled),"hidden AI controls remained active");
 const hiddenCalls=calls.length;await nodes.get("run").click();await nodes.get("cancel-ai").click();await settle();
 ensure(calls.length===hiddenCalls,"hidden AI editor dispatched commands");
 resolveRun({token:minimizedId,text:"completed while minimized"});await minimized;holdRun=false;
 ensure(nodes.get("result").value===""&&nodes.get("status").textContent==="AI editor hidden","hidden AI response exposed private result");
 document.hidden=false;document.events.visibilitychange();
 ensure(nodes.get("text").value==="unsaved private draft"&&nodes.get("instruction").value==="unsaved instruction"&&nodes.get("key").value==="","revealed editor lost draft or restored secret key");
 ensure(nodes.get("result").value==="completed while minimized"&&!nodes.get("copy").disabled,"revealed editor discarded completed AI response");
 await nodes.get("copy").click();await settle();
 ensure(calls.filter(c=>c.cmd==="ai_copy_result").at(-1).args.expectedToken===minimizedId,"revealed result lost native request identity");
 holdRun=true;const active=nodes.get("run").click();await settle();
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();
 ensure(!nodes.get("cancel-ai").disabled&&nodes.get("run").disabled,"revealed pending AI request cannot be cancelled");
 await nodes.get("cancel-ai").click();await settle();
 resolveRun({token:lastRequest,text:"cancelled private result"});await active;holdRun=false;
 ensure(nodes.get("result").value===""&&nodes.get("copy").disabled,"cancel after reveal accepted obsolete result");
 const failed=mockDom(page.html),failedCalls=[];let seedReady=false;
 new Function("window","document",page.js)({__TAURI__:{core:{invoke:async(cmd,args)=>{failedCalls.push({cmd,args});
  if(cmd==="ai_seed")return {editor_token:seedReady?"recovered":"",text:"unexpected",instruction:""};
  if(cmd==="ai_key_status")return false;
  if(cmd==="ai_run")return {token:args.requestId,text:"recovered answer"};
  if(cmd==="get_ai_config")return {provider:"ollama",endpoint:"http://localhost:11434",model:"model"};
 }}},confirm:()=>true},failed.document);await settle();
 ensure(["run","store","delete","check-key","save"].every(id=>failed.nodes.get(id).disabled),"missing editor identity enabled provider/credential mutations");
 ensure(!failedCalls.some(c=>c.cmd==="ai_key_status"),"missing editor identity read credential status");
 ensure(!failed.nodes.get("retry-editor").hidden&&!failed.nodes.get("retry-editor").disabled,"failed editor offered no initialization retry");
 failed.nodes.get("text").value="user draft";await failed.nodes.get("text").events.input();
 failed.nodes.get("instruction").value="user instruction";await failed.nodes.get("instruction").events.input();
 seedReady=true;await failed.nodes.get("retry-editor").click();await settle();
 ensure(failed.nodes.get("retry-editor").hidden&&!failed.nodes.get("run").disabled&&failed.nodes.get("text").value==="user draft"&&failed.nodes.get("instruction").value==="user instruction","recovered editor lost draft or failed to enable controls");
 await failed.nodes.get("run").click();await settle();
 ensure(failedCalls.some(c=>c.cmd==="ai_run"&&c.args.editorToken==="recovered"&&c.args.requestId==="recovered:1"&&c.args.text==="user draft"),"recovered editor did not use new native request identity");
 return tally.count();
}
async function resultSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html),calls=[];let resolve,first=true,acceptCopy=true,failLoad=false,holdResult=false,resolveResult,current={text:"next result",token:"next"};
 const window={__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});
  if(cmd==="action_result"){if(first){first=false;return new Promise(r=>resolve=r);}if(failLoad)throw Error("unavailable");if(holdResult)return new Promise(r=>resolveResult=r);return current;}
  if(cmd==="copy_action_result")return acceptCopy;
 }}}};
 new Function("window","document",page.js)(window,document);await settle();
 ensure(nodes.get("copy").disabled,"copy enabled before load");
 await nodes.get("copy").click();ensure(calls.length===1,"unloaded result modified clipboard");
 resolve({text:"exact\r\nresult",token:"first"});await settle();
 ensure(!nodes.get("copy").disabled,"valid result cannot be copied");
 // A browser textarea can normalize CRLF, and the IPC must not trust that value.
 nodes.get("result").value="exact\nresult";
 await nodes.get("copy").click();await settle();
 ensure(calls.some(c=>c.cmd==="copy_action_result"&&c.args.expectedToken==="first"&&Object.keys(c.args).length===1),"result copy lost native identity");
 ensure(!calls.some(c=>c.cmd==="copy_text"),"result copy used webview-normalized text");
 acceptCopy=false;const before=calls.filter(c=>c.cmd==="copy_action_result").length;
 await nodes.get("copy").click();await settle();
 ensure(nodes.get("result").value==="next result"&&nodes.get("status").textContent.includes("Review"),"stale result not replaced for review");
 ensure(calls.filter(c=>c.cmd==="copy_action_result").length===before+1,"stale copy automatically retried on replacement");
 acceptCopy=true;await nodes.get("copy").click();await settle();
 ensure(calls.filter(c=>c.cmd==="copy_action_result").at(-1).args.expectedToken==="next","replacement identity not used");
 acceptCopy="unexpected";await nodes.get("copy").click();await settle();
 ensure(nodes.get("copy").disabled&&nodes.get("result").value===""&&nodes.get("status").textContent.includes("outcome unavailable"),"unknown copy acknowledgement appeared successful");
 acceptCopy=true;await nodes.get("reload-result").click();await settle();
 failLoad=true;await nodes.get("reload-result").click();await settle();
 ensure(nodes.get("result").value===""&&nodes.get("copy").disabled,"failed reload retained stale result");
 failLoad=false;await nodes.get("reload-result").click();await settle();
 ensure(!nodes.get("copy").disabled,"result reload did not recover");
 document.hidden=true;document.events.visibilitychange();
 ensure(nodes.get("result").value===""&&nodes.get("copy").disabled,"hidden result retained private text");
 const hiddenCount=calls.length;await nodes.get("copy").click();await settle();ensure(calls.length===hiddenCount,"hidden result dispatched copy");
 document.hidden=false;document.events.visibilitychange();await settle();
 ensure(nodes.get("result").value==="next result"&&!nodes.get("copy").disabled,"visible result did not recover");
 holdResult=true;const loading=nodes.get("reload-result").click();await settle();
 document.hidden=true;document.events.visibilitychange();document.hidden=false;document.events.visibilitychange();
 holdResult=false;resolveResult({text:"obsolete secret",token:"obsolete"});await loading;await settle();
 ensure(nodes.get("result").value==="next result"&&!nodes.get("copy").disabled,"late response replaced current result after reveal");
 current={text:"a\0b",token:"invalid"};await nodes.get("reload-result").click();await settle();
 ensure(nodes.get("copy").disabled&&nodes.get("result").value===""&&nodes.get("status").textContent.includes("Invalid action result"),"embedded NUL became copyable");
 current={text:"я".repeat(262145),token:"oversized"};await nodes.get("reload-result").click();await settle();
 ensure(nodes.get("copy").disabled&&nodes.get("result").value===""&&nodes.get("status").textContent.includes("byte limit"),"oversized multibyte response became copyable");
 current={text:"valid",token:"valid"};await nodes.get("reload-result").click();await settle();
 ensure(!nodes.get("copy").disabled&&nodes.get("result").value==="valid","valid result failed to recover");
 const empty=mockDom(page.html);
 new Function("window","document",page.js)({__TAURI__:{core:{invoke:async()=>({text:"",token:"empty"})}}},empty.document);await settle();
 ensure(empty.nodes.get("copy").disabled&&empty.nodes.get("status").textContent==="Empty result","empty result enabled copy");
 const failed=mockDom(page.html);
 new Function("window","document",page.js)({__TAURI__:{core:{invoke:async()=>{throw Error("unavailable");}}}},failed.document);await settle();
 ensure(failed.nodes.get("copy").disabled&&failed.nodes.get("status").textContent.includes("unavailable"),"failed result enabled copy");
 const missing=mockDom(page.html);
 new Function("window","document",page.js)({__TAURI__:{core:{invoke:async()=>null}}},missing.document);await settle();
 ensure(missing.nodes.get("copy").disabled&&missing.nodes.get("status").textContent.includes("no longer available"),"missing native result enabled copy");
 return tally.count();
}
async function qrSmoke(page){
 const tally=assertionCounter(),ensure=tally.check;
 const {document,nodes}=mockDom(page.html);
 const svg='<svg xmlns="http://www.w3.org/2000/svg"></svg>';
 let current=svg,hold=false,resolveQr,token="first",calls=[],holdCopy=false,resolveCopy,saveResult="C:/OpenSill-QR.png";
 new Function("window","document",page.js)({__TAURI__:{core:{invoke:async(cmd,args)=>{calls.push({cmd,args});if(cmd==="qr_data")return hold?new Promise(r=>resolveQr=r):{svg:current,token};if(cmd==="save_qr")return saveResult;if(cmd==="copy_qr"&&holdCopy)return new Promise(r=>resolveCopy=r);}}}},document);await settle();
 ensure(nodes.get("qr").hidden&&nodes.get("copy-qr").disabled&&nodes.get("save-qr").disabled,"QR visible or exportable before image decode");
 ensure(nodes.get("qr").src==="data:image/svg+xml;charset=utf-8,"+encodeURIComponent(svg),"QR source not safely encoded");
 nodes.get("qr").events.load();ensure(!nodes.get("qr").hidden&&!nodes.get("copy-qr").disabled&&!nodes.get("save-qr").disabled,"loaded QR hidden or export unavailable");
 await nodes.get("copy-qr").click();await nodes.get("save-qr").click();await settle();ensure(calls.some(c=>c.cmd==="copy_qr"&&c.args.expectedToken==="first")&&calls.some(c=>c.cmd==="save_qr"&&c.args.expectedToken==="first"),"QR export not bound to native record");
 saveResult=null;await nodes.get("save-qr").click();ensure(nodes.get("status").textContent==="Cancelled","QR save cancellation missing");
 saveResult={unexpected:true};await nodes.get("save-qr").click();ensure(nodes.get("status").textContent.includes("outcome unavailable"),"unknown QR save falsely appeared successful");saveResult="C:/OpenSill-QR.png";
 nodes.get("qr").events.error();ensure(nodes.get("qr").hidden&&nodes.get("status").textContent.includes("could not"),"QR decode error not surfaced");
 const stale=nodes.get("qr");document.hidden=true;document.events.visibilitychange();
 ensure(stale.hidden&&!stale.src,"hidden QR retained encoded content");
 stale.events.load();ensure(stale.hidden,"hidden QR became visible from delayed decode");
 current='<svg id="fresh"></svg>';token="second";document.hidden=false;document.events.visibilitychange();await settle();
 const fresh=nodes.get("qr");ensure(fresh!==stale&&fresh.hidden&&fresh.src.endsWith(encodeURIComponent(current)),"QR reveal did not reload current data");
 stale.events.error();ensure(!nodes.get("status").textContent.includes("could not"),"old QR error changed current status");
 fresh.events.load();ensure(!fresh.hidden,"fresh QR did not display");
 document.hidden=true;document.events.visibilitychange();hold=true;document.hidden=false;document.events.visibilitychange();await settle();
 document.hidden=true;document.events.visibilitychange();resolveQr({svg:'<svg id="obsolete"></svg>',token:"obsolete"});await settle();
 ensure(nodes.get("qr").hidden&&!nodes.get("qr").src,"late QR response restored hidden content");
 hold=false;document.hidden=false;document.events.visibilitychange();await settle();nodes.get("qr").events.load();ensure(!nodes.get("qr").hidden,"QR did not recover after obsolete load");
 holdCopy=true;const copying=nodes.get("copy-qr").click();await settle();ensure(nodes.get("save-qr").disabled,"concurrent QR export allowed");
 document.hidden=true;document.events.visibilitychange();await nodes.get("copy-qr").click();document.hidden=false;document.events.visibilitychange();await settle();nodes.get("qr").events.load();resolveCopy();await copying;await settle();ensure(!nodes.get("copy-qr").disabled&&!nodes.get("status").textContent.includes("copied"),"obsolete QR copy acknowledgement changed new display");
 ensure(calls.filter(c=>c.cmd==="copy_qr").length===2&&calls.filter(c=>c.cmd==="copy_qr").at(-1).args.expectedToken==="second","hidden QR dispatched copy or stale token");
 const failed=mockDom(page.html);let failure=true,attempts=0;
 new Function("window","document",page.js)({__TAURI__:{core:{invoke:async()=>{attempts++;if(failure)throw Error("unavailable");return {svg,token:"recovered"};}}}},failed.document);await settle();
 ensure(failed.nodes.get("qr").hidden&&failed.nodes.get("status").textContent.includes("unavailable"),"failed QR displayed");
 ensure(!failed.nodes.get("reload-qr").disabled,"QR load failure has no retry");
 failure=false;await failed.nodes.get("reload-qr").click();await settle();
 ensure(attempts===2&&failed.nodes.get("copy-qr").disabled,"QR retry did not wait for decode");
 failed.nodes.get("qr").events.load();ensure(!failed.nodes.get("copy-qr").disabled,"recovered QR cannot export");
 failed.document.hidden=true;failed.document.events.visibilitychange();await failed.nodes.get("reload-qr").click();ensure(attempts===2&&failed.nodes.get("reload-qr").disabled,"hidden QR retried");
 return tally.count();
}
module.exports={mockDomSelfTest,panelIconContract,contract,assetContract,assetContractSelfTest,backendContract,backendContractSelfTest,panelSmoke,actionSmoke,historySmoke,settingsSmoke,desktopSmoke,pathsSmoke,filesSmoke,panelRaceSmoke,aiSmoke,resultSmoke,qrSmoke};
if(typeof require==="function"&&require.main===module){
 const fs=require("node:fs"),path=require("node:path");
 const root=path.resolve(__dirname,".."),read=p=>fs.readFileSync(path.join(root,p),"utf8");
 const pages={};
 for(const file of fs.readdirSync(path.join(root,"ui")).filter(p=>p.endsWith(".js"))){
   const name=file.slice(0,-3);pages[name]={js:read("ui/"+file),html:read("ui/"+(name==="app"?"index":name)+".html")};
 }
 const sources=Object.fromEntries(fs.readdirSync(path.join(root,"src-tauri/src")).filter(p=>p.endsWith(".rs")).map(p=>[p.slice(0,-3),read("src-tauri/src/"+p)]));
 (async()=>{console.log("Mock DOM self-checks:",await mockDomSelfTest());console.log("Local assets:",assetContract(pages,new Set(fs.readdirSync(path.join(root,"ui")))));console.log("Local asset self-checks:",assetContractSelfTest());console.log("Backend contract:",backendContract(sources,pages));console.log("Backend contract self-checks:",backendContractSelfTest());console.log(contract(read("src-tauri/src/main.rs"),pages,read("crates/opensill-core/src/builtins.rs")));console.log("Panel icons:",panelIconContract(pages.app.html,read("ui/style.css")));console.log("Panel assertions:",await panelSmoke(pages.app));console.log("Panel race assertions:",await panelRaceSmoke(pages.app));console.log("Action lifecycle assertions:",await actionSmoke(pages.actions));console.log("History assertions:",await historySmoke(pages.history));console.log("Settings assertions:",await settingsSmoke(pages.settings));console.log("Desktop assertions:",await desktopSmoke(pages.desktop));console.log("Path assertions:",await pathsSmoke(pages.paths));console.log("Image assertions:",await filesSmoke(pages.files));console.log("AI assertions:",await aiSmoke(pages.ai));console.log("Result assertions:",await resultSmoke(pages.result));console.log("QR assertions:",await qrSmoke(pages.qr));})().catch(e=>{console.error(e);process.exitCode=1;});
}
