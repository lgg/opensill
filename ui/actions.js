"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let rules=[],plugins=[],busy=false,editing=null,pendingImport=null,loaded=false,token="",draftDirty=false,rowEpoch=0,visibilityEpoch=0,sampleEpoch=0,exportEpoch=0,reloadOnReveal=false;
const exportSelection=new Set();
const fields={text_regex:"pattern",application:"executable",file_extension:"extension",kind:"kind"};
const triggerHelp={always:"Show for every available context.",text_regex:"Match selected or copied text with a Rust regular expression.",application:"Match an executable basename, such as chrome.exe.",file_extension:"Match a path extension without the dot, such as png.",kind:"Use empty, text, url, path or json.",has_paths:"Match copied file lists or one selected/copied path.",has_image:"Match clipboard images. Only the availability flag is exposed; actions do not receive raw image bytes.",source:"Match non-empty selected text or current clipboard content."};
function updateTrigger(){
 const type=$("trigger").value,source=type==="source",hasCondition=Boolean(fields[type]);
 $("condition-label").hidden=!hasCondition;$("condition").disabled=!hasCondition;
 $("source-label").hidden=!source;$("source-condition").disabled=!source;
 $("trigger-help").textContent=triggerHelp[type]||"Choose a trigger.";
}
$("trigger").addEventListener("change",()=>{updateTrigger();if(!busy)draftDirty=true;});
const actionHelp={
 url:["URL template","Use a fixed HTTP(S) host. Input placeholders are URL-encoded."],
 copy:["Text template","Copy literal text or expand the selected text and paths."],
 program:["Absolute .exe path","Choose a local Windows executable. Arguments are separate JSON strings, not shell code."],
 power_shell:["Fixed PowerShell command","No input placeholders. The exact command requires native confirmation."],
 ai:["AI instruction","Opens the external AI editor; no request is sent until separately confirmed."],
 http:["HTTP endpoint","HTTPS or loopback only. GET sends input in the URL; POST sends JSON. Requires confirmation."],
 shortcut:["Keyboard shortcut","For example Ctrl+Alt+M. Dispatch requires confirmation and the original target window."],
 rpc:["Absolute .exe path","Trusted local JSON-RPC executable, not a sandbox. Arguments are literal strings; selection and paths are sent in the request."]
};
function updateAction(){
 const type=$("action").value,help=actionHelp[type]||["Action value","Choose an action type."];
 $("template-label").textContent=help[0];$("action-help").textContent=help[1];
 const executable=type==="program"||type==="rpc";$("choose-action-executable").hidden=!executable;$("choose-action-executable").disabled=!executable;
 for(const [id,visible] of [["method",type==="http"],["rpcmethod",type==="rpc"],["args",type==="program"||type==="rpc"]]){
  $(id+"-label").hidden=!visible;$(id).disabled=!visible;
 }
}
$("action").addEventListener("change",()=>{updateAction();if(!busy)draftDirty=true;});
async function run(fn){if(busy||document.hidden)return;busy=true;const epoch=visibilityEpoch;$("editor").disabled=true;$("reload-extensions").disabled=true;try{await fn();}catch(e){if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent=String(e);}finally{busy=false;$("editor").disabled=!loaded||document.hidden;$("reload-extensions").disabled=document.hidden;exportControls();if(reloadOnReveal&&!document.hidden){reloadOnReveal=false;if(!loaded)void run(load);}}}
function button(text,fn){const b=document.createElement("button"),epoch=rowEpoch;b.type="button";b.textContent=text;b.addEventListener("click",()=>{if(!busy&&loaded&&epoch===rowEpoch&&!document.hidden)return fn();});return b;}
function row(label,enabled,toggle,remove,extra){
 const li=document.createElement("li"),span=document.createElement("span");
 span.textContent=label+(enabled===false?" (disabled)":"");li.append(span,button(enabled===false?"Enable":"Disable",toggle),...extra,button("Remove",remove));return li;
}
function reorder(items,index,direction){
 const next=index+direction;if(next<0||next>=items.length)return;
 [items[index],items[next]]=[items[next],items[index]];render();$("status").textContent="Order changed; save to apply";
}
function orderButtons(items,index,filtered=false){
 return [-1,1].map(direction=>{const b=button(direction<0?"Up":"Down",()=>{if(!filtered)reorder(items,index,direction);});b.disabled=filtered||index+direction<0||index+direction>=items.length;return b;});
}
function newRuleId(){
 let id;do{id="action-"+Date.now().toString(36)+"-"+Math.random().toString(36).slice(2,8);}while(rules.some(r=>r.id===id));return id;
}
function actionCount(){return rules.length+plugins.reduce((sum,p)=>sum+p.actions.length,0);}
function canAddRules(count){return rules.length+count<=100&&actionCount()+count<=250;}
function validRule(r){
 const id=typeof r?.id==="string"&&/^[A-Za-z0-9_.-]{1,64}$/.test(r.id);
 if(!id||typeof r.name!=="string"||!r.name.trim()||!Object.hasOwn(triggerHelp,r.trigger?.type)||!Object.hasOwn(actionHelp,r.action?.type)||!(r.enabled===undefined||typeof r.enabled==="boolean"))return false;
 const t=r.trigger,a=r.action;
 if(Object.hasOwn(fields,t.type)&&typeof t[fields[t.type]]!=="string")return false;
 if(t.type==="kind"&&!["empty","text","url","path","json"].includes(t.kind))return false;
 if(t.type==="source"&&!["selection","clipboard"].includes(t.source))return false;
 if(a.type==="program"||a.type==="rpc")return typeof a.executable==="string"&&Array.isArray(a.args)&&a.args.every(x=>typeof x==="string")&&(a.type!=="rpc"||typeof a.method==="string");
 if(a.type==="http")return typeof a.url==="string"&&["get","post"].includes(a.method);
 if(a.type==="ai")return typeof a.instruction==="string";
 if(a.type==="shortcut")return typeof a.chord==="string";
 return typeof a.template==="string";
}
function validManifest(p){
 return p?.schema===1&&typeof p.id==="string"&&/^[A-Za-z0-9_.-]{1,64}$/.test(p.id)&&typeof p.name==="string"&&p.name.trim()&&typeof p.version==="string"&&p.version.trim()&&(p.enabled===undefined||typeof p.enabled==="boolean")&&Array.isArray(p.actions)&&p.actions.length<=40&&p.actions.every(validRule)&&new Set(p.actions.map(r=>r.id)).size===p.actions.length;
}
function duplicateRule(r){
 if(!canAddRules(1)){$("status").textContent="Extension limit reached";return;}
 const copy=JSON.parse(JSON.stringify(r));copy.id=newRuleId();copy.enabled=false;
 rules.splice(rules.indexOf(r)+1,0,copy);render();$("status").textContent="Duplicated disabled; edit, enable and save when ready";
}
function exportControls(){
 const count=exportSelection.size,disabled=busy||!loaded||document.hidden;
 $("export-count").textContent=count+" selected"+(count>40?" · Limit 40":"");
 $("export-all").disabled=disabled||!rules.length||rules.length>40||count===rules.length;
 $("export-clear").disabled=disabled||!count;
 $("export-custom").disabled=disabled||!count||count>40;
}
function renderExport(){
 const known=new Set(rules.map(r=>r.id));
 for(const id of exportSelection)if(!known.has(id))exportSelection.delete(id);
 const root=$("export-rules"),epoch=++exportEpoch;
 root.replaceChildren();
 for(const rule of rules){
  const li=document.createElement("li"),label=document.createElement("label"),check=document.createElement("input"),name=document.createElement("span");
  check.type="checkbox";check.checked=exportSelection.has(rule.id);check.setAttribute("aria-label","Export "+rule.name);
  name.textContent=rule.name+(rule.enabled===false?" (disabled)":"");
  check.addEventListener("change",()=>{if(busy||document.hidden||epoch!==exportEpoch||!loaded){check.checked=exportSelection.has(rule.id);return;}if(check.checked)exportSelection.add(rule.id);else exportSelection.delete(rule.id);exportControls();});
  label.append(check,name);li.append(label);root.append(li);
 }
 exportControls();
}
$("export-all").addEventListener("click",()=>{if(busy||document.hidden||!loaded||rules.length>40)return;for(const rule of rules)exportSelection.add(rule.id);renderExport();});
$("export-clear").addEventListener("click",()=>{if(busy||document.hidden||!loaded)return;exportSelection.clear();renderExport();});
$("export-custom").addEventListener("click",()=>run(async()=>{
 if(!loaded||!exportSelection.size||exportSelection.size>40)return;
 if(hasDraft())throw Error("Apply or cancel the action draft before exporting");
 if(pendingImport!==null)throw Error("Accept or cancel the pending manifest before exporting");
 const id=$("export-id").value.trim(),name=$("export-name").value.trim(),version=$("export-version").value.trim();
 if(!/^[A-Za-z0-9_.-]{1,64}$/.test(id)||!name||!version)throw Error("Enter a valid plugin ID, name and version");
 const actions=rules.filter(rule=>exportSelection.has(rule.id)).map(rule=>JSON.parse(JSON.stringify(rule)));
 if(!actions.length||actions.length!==exportSelection.size)throw Error("Export selection changed; choose again");
 const epoch=visibilityEpoch;
 const saved=await invoke("export_manifest",{manifest:{schema:1,id,name,version,enabled:false,actions}});
 if(typeof saved!=="boolean")throw Error("Export result unavailable; check the destination");
 if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent=saved?"Plugin manifest exported (disabled)":"Cancelled";
}));
function copyPluginRules(plugin){
 if(!plugin.actions.length){$("status").textContent="Plugin contains no actions";return;}
 if(!canAddRules(plugin.actions.length)){$("status").textContent="Extension limit reached; remove unused actions before copying";return;}
 if(!window.confirm("Copy all "+plugin.actions.length+" plugin actions into the custom editor? Copies start disabled; the plugin is unchanged."))return;
 for(const rule of plugin.actions){const copy=JSON.parse(JSON.stringify(rule));copy.id=newRuleId();copy.enabled=false;rules.push(copy);}
 render();$("status").textContent="Copied "+plugin.actions.length+" disabled custom actions; edit and save to apply";
}
function render(){
 rowEpoch++;
 if(document.hidden)return;
 const filter=$("rule-filter").value.trim().toLocaleLowerCase();
 $("rules").replaceChildren(...rules.flatMap((r,i)=>{if(filter&&![r.name,r.trigger.type,r.action.type].some(value=>value.toLocaleLowerCase().includes(filter)))return [];return [row(r.name+" · "+r.action.type,r.enabled,()=>{r.enabled=r.enabled===false;render();},()=>{if(editing===r.id)reset();rules.splice(i,1);render();},[button("Edit",()=>edit(r)),button("Duplicate",()=>duplicateRule(r)),...orderButtons(rules,i,Boolean(filter))])];}));
 renderExport();
 $("plugins").replaceChildren(...plugins.map((p,i)=>row(p.name+" · v"+p.version+" · "+p.actions.length+" actions",p.enabled,()=>{p.enabled=p.enabled===false;render();},()=>{plugins.splice(i,1);render();},[button("Inspect",()=>{clearImport();$("preview").textContent=JSON.stringify(p,null,2);}),button("Copy actions",()=>copyPluginRules(p)),button("Export",()=>run(async()=>{const epoch=visibilityEpoch,result=await invoke("export_manifest",{manifest:p});if(typeof result!=="boolean")throw Error("Export result unavailable; check the destination");if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent=result?"Exported":"Cancelled";})),...orderButtons(plugins,i)])));
}
$("rule-filter").addEventListener("input",()=>{if(!busy&&!document.hidden)render();});
$("choose-action-executable").addEventListener("click",()=>run(async()=>{
 if(!loaded||!["program","rpc"].includes($("action").value))return;
 const epoch=visibilityEpoch,type=$("action").value;
 const path=await invoke("choose_action_executable");
 if(epoch!==visibilityEpoch||document.hidden||$("action").value!==type)return;
 if(path===null)return;
 if(typeof path!=="string"||!path)throw Error("Executable unavailable");
 clearSampleResult();$("template").value=path;draftDirty=true;$("status").textContent="Executable selected; review arguments and apply the action.";
}));
function clearSampleResult(){sampleEpoch++;$("sample-result").textContent="";}
for(const id of ["sample-text","sample-app","sample-files","sample-source","sample-image"])for(const event of ["input","change"])$(id).addEventListener(event,clearSampleResult);
$("form").addEventListener("input",clearSampleResult);$("form").addEventListener("change",clearSampleResult);
$("test-rule").addEventListener("click",()=>run(async()=>{
 clearSampleResult();if(!loaded)return;
 const epoch=visibilityEpoch,sampleVersion=sampleEpoch,rule=draftRule();
 const sample={text:$("sample-text").value,executable:$("sample-app").value.trim(),files:$("sample-files").value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean),source:$("sample-source").value||null,image:$("sample-image").checked};
 // Test a disabled draft without enabling it in the catalog.
 const result=await invoke("preview_custom_rule",{rule:{...rule,enabled:true},sample});
 if(epoch!==visibilityEpoch||sampleVersion!==sampleEpoch||document.hidden)return;
 if(typeof result?.matches!=="boolean"||typeof result.message!=="string"||!["empty","text","url","path","json"].includes(result.kind))throw Error("Invalid preview response");
 $("sample-result").textContent=(result.matches?"Matches":"Does not match")+" · "+result.kind+"\n"+(rule.enabled===false?"Testing disabled draft only; activation unchanged.\n":"")+result.message+(result.plan?"\n\n"+JSON.stringify(result.plan,null,2):"");
}));
function hasDraft(){return editing!==null||draftDirty||$("name").value.trim()||$("template").value.trim();}
function reset(){clearSampleResult();editing=null;draftDirty=false;$("form").reset();$("submit").textContent="Add action";$("cancel-edit").textContent="Clear draft";updateTrigger();updateAction();}
for(const event of ["input","change"])$("form").addEventListener(event,()=>{if(!busy)draftDirty=true;});
function edit(r){
 if(hasDraft()&&!window.confirm("Discard current action draft?"))return;
 clearSampleResult();editing=r.id;$("name").value=r.name;$("trigger").value=r.trigger.type;$("condition").value=r.trigger[fields[r.trigger.type]]||"";$("source-condition").value=r.trigger.source||"selection";updateTrigger();
 const a=r.action;$("action").value=a.type;$("template").value=a.template??a.executable??a.instruction??a.url??a.chord??"";
 $("args").value=JSON.stringify(a.args||[]);$("method").value=a.method==="post"?"post":"get";$("rpcmethod").value=a.type==="rpc"?a.method:"transform";updateAction();
 $("submit").textContent="Apply edit";$("cancel-edit").textContent="Cancel edit";
}
$("cancel-edit").addEventListener("click",()=>{if(!busy&&!document.hidden)reset();});
function draftRule(){
 const type=$("trigger").value,c=$("condition").value,trigger={type};if(fields[type])trigger[fields[type]]=c;else if(type==="source")trigger.source=$("source-condition").value;
 const a=$("action").value,t=$("template").value,action={type:a};
 if(a==="program"||a==="rpc"){action.executable=t;action.args=JSON.parse($("args").value);if(!Array.isArray(action.args)||action.args.some(x=>typeof x!=="string"))throw Error("Arguments must be an array of strings");if(a==="rpc")action.method=$("rpcmethod").value;}
 else if(a==="ai")action.instruction=t;else if(a==="http"){action.url=t;action.method=$("method").value;}else if(a==="shortcut")action.chord=t;else action.template=t;
 const old=rules.find(r=>r.id===editing);
 const rule={id:old?.id??newRuleId(),name:$("name").value,enabled:old?.enabled!==false,trigger,action};
 return rule;
}
$("form").addEventListener("submit",e=>{e.preventDefault();return run(async()=>{
 if(!loaded)return;
 const rule=draftRule(),old=rules.find(r=>r.id===editing),epoch=visibilityEpoch;
 if(!old&&!canAddRules(1))throw Error("Extension limit reached");
 await invoke("validate_rule",{rule});
 if(epoch!==visibilityEpoch||document.hidden)return;
 if(old)rules[rules.indexOf(old)]=rule;else rules.push(rule);
 reset();render();$("status").textContent="Validated; save to activate";
 });});
$("import").addEventListener("click",()=>run(async()=>{
 clearImport();const epoch=visibilityEpoch,p=await invoke("import_manifest");
 if(epoch!==visibilityEpoch||document.hidden)return;
 if(p===null){$("status").textContent="Cancelled";return;}
 if(!validManifest(p))throw Error("Invalid plugin manifest response");
 pendingImport=p;$("preview").textContent=JSON.stringify(p,null,2);$("accept-import").hidden=false;$("cancel-import").hidden=false;$("status").textContent="Review manifest below before importing";
}));
function clearImport(){pendingImport=null;$("accept-import").hidden=true;$("cancel-import").hidden=true;$("preview").textContent="";}
$("cancel-import").addEventListener("click",()=>{if(!busy&&!document.hidden)clearImport();});
$("accept-import").addEventListener("click",()=>run(async()=>{
 if(!pendingImport)return;
 const p=pendingImport;const old=plugins.find(x=>x.id===p.id);
 if((!old&&plugins.length>=30)||actionCount()-(old?.actions.length||0)+p.actions.length>250)throw Error("Extension limit reached; remove unused entries before importing");
 if(old&&!window.confirm("Replace installed plugin "+old.name+" with version "+p.version+"?"))return;
 p.enabled=false; // Import/update is inert until separately enabled and saved.
 if(old)plugins[plugins.indexOf(old)]=p;else plugins.push(p);
 clearImport();render();$("status").textContent="Imported disabled. Review, enable and save when ready.";
}));
$("save").addEventListener("click",()=>run(async()=>{if(!loaded)return;if(hasDraft())throw Error("Apply or cancel the action draft before saving");if(pendingImport!==null)throw Error("Accept or cancel the pending manifest before saving");const epoch=visibilityEpoch,next=await invoke("save_extensions",{actions:JSON.parse(JSON.stringify(rules)),plugins:JSON.parse(JSON.stringify(plugins)),expectedToken:token});if(typeof next!=="string"||!next){loaded=false;token="";throw Error("Save response unavailable; reload extensions before editing");}token=next;if(epoch===visibilityEpoch&&!document.hidden)$("status").textContent="Saved";}));
async function load(){
 // Reload was explicitly requested. Do not retain an editable old token
 // or actionable rows when the current settings cannot be retrieved.
 loaded=false;token="";rules=[];plugins=[];exportSelection.clear();clearImport();reset();render();
 const epoch=visibilityEpoch,s=await invoke("get_extensions_editor");
 if(epoch!==visibilityEpoch||document.hidden)return;
 if(s?.persistence_available===false)throw Error("Settings file unavailable or invalid; repair the file and restart OpenSill before editing extensions");
 if(typeof s?.token!=="string"||!s.token||!Array.isArray(s.actions)||s.actions.length>100||s.actions.some(r=>!validRule(r))||new Set(s.actions.map(r=>r.id)).size!==s.actions.length||
    !Array.isArray(s.plugins)||s.plugins.length>30||s.plugins.some(p=>!validManifest(p))||new Set(s.plugins.map(p=>p.id)).size!==s.plugins.length||
    s.actions.length+s.plugins.reduce((sum,p)=>sum+p.actions.length,0)>250)throw Error("Invalid extension catalog");
 rules=s.actions;plugins=s.plugins;token=s.token;loaded=true;render();
}
$("reload-extensions").addEventListener("click",()=>{if(!busy&&!document.hidden&&(!loaded||window.confirm("Reload extensions and discard unsaved changes?")))run(load);});
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){clearSampleResult();clearImport();visibilityEpoch++;rowEpoch++;exportEpoch++;reloadOnReveal=false;$("editor").hidden=true;$("editor").disabled=true;$("reload-extensions").disabled=true;return;}
 $("editor").hidden=false;$("editor").disabled=busy||!loaded;$("reload-extensions").disabled=busy;
 if(!loaded){if(busy)reloadOnReveal=true;else void run(load);}else render();
});
if(document.hidden){$("editor").hidden=true;$("reload-extensions").disabled=true;}else run(load);
