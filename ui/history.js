"use strict";
const invoke=window.__TAURI__.core.invoke,$=id=>document.getElementById(id);
let entries=[],busy=false,polling=false,recordingBusy=false,recordingKnown=false,storageAvailable=false,policyKnown=false,inspected=null,revision=null,fullQuery=null,detailEpoch=0,dataEpoch=0,rowEpoch=0;
let retentionDays=null,visibleLimit=50,lastPolicy=null;
const PAGE_SIZE=50;
function unexpired(row){
 return retentionDays===null||row.copied_at>=Math.floor(Date.now()/1000)-retentionDays*86400;
}
// Time passing does not itself change the native database revision. Hide
// expired rows and detail even before an asynchronous SQLite read completes.
function expireDisplayed(){
 const retained=entries.filter(unexpired);
 if(retained.length===entries.length)return;
 entries=retained;revision=null;
 if(inspected!==null&&!entries.some(r=>r.id===inspected))closeDetail();
 render();
}
$("enabled").disabled=true;
function setStorageControls(available){
 storageAvailable=available;
 if(!available){policyKnown=false;retentionDays=null;}
 for(const id of ["search","kind-filter","full-search","clear"])$(id).disabled=!available;
 for(const id of ["max-items","retention-days","max-megabytes","save-limits"])$(id).disabled=!available||!policyKnown;
}
setStorageControls(false);
function closeDetail(){detailEpoch++;inspected=null;$("formats").textContent="";$("detail-copy-text").disabled=$("detail-copy-paths").disabled=true;$("detail").hidden=true;$("thumbnail").removeAttribute("src");$("detail-text").textContent="";$("detail-error").textContent="";$("detail-limit").textContent="";}
$("close-detail").addEventListener("click",closeDetail);
async function inspect(id){
 if(document.hidden||!entries.some(row=>row.id===id&&unexpired(row)))throw Error("History item no longer available");
 closeDetail();const epoch=++detailEpoch;const dataAtStart=dataEpoch;
 const reviewedRevision=await invoke("history_revision");
 if(epoch!==detailEpoch||dataAtStart!==dataEpoch||document.hidden)return;
 if(typeof reviewedRevision!=="string"||!reviewedRevision)throw Error("Invalid history revision");
 const d=await invoke("history_detail",{id});if(epoch!==detailEpoch||dataAtStart!==dataEpoch||document.hidden)return;
 const after=await invoke("history_revision");
 if(epoch!==detailEpoch||dataAtStart!==dataEpoch||document.hidden)return;
 if(typeof after!=="string"||!after||after!==reviewedRevision){invalidateRows();throw Error("History changed during inspection; refresh and select the item again");}
 if(!visibleRows().some(row=>row.id===id)){expireDisplayed();return;}
 if(typeof d?.text!=="string"||d.text.length>65536||!Array.isArray(d.files)||d.files.length>100||d.files.some(x=>typeof x!=="string")||d.files.reduce((sum,x)=>sum+x.length+2,0)>65536||
    !Array.isArray(d.formats)||d.formats.length>7||d.formats.some(x=>typeof x!=="string")||
    !(d.thumbnail===null||typeof d.thumbnail==="string"&&d.thumbnail.length<=700000&&/^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(d.thumbnail))||typeof d.preview_truncated!=="boolean"||
    !(d.image_error===null||typeof d.image_error==="string")||typeof d.can_copy_text!=="boolean"||
    typeof d.can_copy_paths!=="boolean")throw Error("Invalid history detail");
 inspected=id;$("detail").hidden=false;$("formats").textContent=d.formats.join(" · ");$("detail-text").textContent=[d.text,...d.files].filter(Boolean).join("\n");$("thumbnail").hidden=!d.thumbnail;if(d.thumbnail)$("thumbnail").src=d.thumbnail;else $("thumbnail").removeAttribute("src");$("detail-error").textContent=d.image_error||"";$("detail-limit").textContent=d.preview_truncated?"Preview shortened for responsiveness. Copy restores the original stored content or full available text/paths.":"";$("detail-copy-text").disabled=d.can_copy_text!==true;$("detail-copy-paths").disabled=d.can_copy_paths!==true;}
for(const [id,mode] of [["detail-copy-text","plain_text"],["detail-copy-paths","paths"]])$(id).addEventListener("click",()=>run(async()=>{
 if(document.hidden||$(id).disabled||inspected===null||!visibleRows().some(row=>row.id===inspected))throw Error("History item no longer available");
 const reviewed=inspected,epoch=detailEpoch;
 try{await invoke("history_copy",{id:reviewed,mode});if(epoch===detailEpoch&&!document.hidden)$("status").textContent=mode==="paths"?"File paths copied as text":"Plain text copied";}
 catch(e){if(epoch===detailEpoch&&!document.hidden){closeDetail();revision=null;throw e;}}
}));
async function run(work){if(busy||document.hidden)return;busy=true;dataEpoch++;const epoch=dataEpoch;try{await work();}catch(e){if(epoch===dataEpoch&&!document.hidden)$("status").textContent=String(e);}finally{busy=false;}}
function visibleRows(){
 const query=fullQuery===null?$("search").value.toLocaleLowerCase():"",kind=$("kind-filter").value||"all";
 return entries.filter(r=>unexpired(r)&&(kind==="all"||r.kind===kind)&&r.preview.toLocaleLowerCase().includes(query));
}
function render(){
  const epoch=++rowEpoch,visible=document.hidden?[]:visibleRows();
  const shown=visible.slice(0,visibleLimit);
  $("entries").replaceChildren();$("visible-count").textContent=shown.length+" shown"+(visible.length>shown.length?" / "+visible.length:"");
  $("show-more").hidden=document.hidden||shown.length>=visible.length;
  $("show-more").disabled=document.hidden||shown.length>=visible.length;
  if(inspected!==null&&!shown.some(r=>r.id===inspected))closeDetail();
  for(const row of shown){
    const li=document.createElement("li"), span=document.createElement("span");
    span.textContent=row.kind+" · "+new Date(row.copied_at*1000).toLocaleString()+"\n"+row.preview;li.append(span);
    const details=document.createElement("button");details.textContent="Inspect";details.addEventListener("click",()=>{if(epoch===rowEpoch&&!document.hidden)return run(()=>inspect(row.id));});li.append(details);
    for(const [label,cmd] of [["Copy","history_copy"],["Delete","history_remove"]]){
      const b=document.createElement("button");b.textContent=label;b.addEventListener("click",()=>run(async()=>{
        if(epoch!==rowEpoch||document.hidden||!visibleRows().some(item=>item.id===row.id))throw Error("History item no longer available");
        if(cmd==="history_remove"){
          // Deletion may commit before its IPC acknowledgement is lost.
          // Revoke the displayed item until a successful read verifies it.
          entries=entries.filter(item=>item.id!==row.id);revision=null;
          if(inspected===row.id)closeDetail();render();
        }
        const operationEpoch=dataEpoch;
        try{
          if(cmd==="history_copy")await invoke("history_copy",{id:row.id,mode:"original"});else await invoke(cmd,{id:row.id});
        }catch(e){if(operationEpoch===dataEpoch&&!document.hidden){entries=entries.filter(item=>item.id!==row.id);revision=null;render();}throw e;}
        if(operationEpoch===dataEpoch&&!document.hidden){
          await load();
          if(operationEpoch===dataEpoch&&!document.hidden)$("status").textContent=cmd==="history_copy"?"Original clipboard formats copied":"History item deleted";
        }
      }));li.append(b);
    }
    $("entries").append(li);
  }
}
async function updateCapture(epoch=dataEpoch){
 try{
  const enabled=await invoke("clipboard_enabled");if(epoch!==dataEpoch||document.hidden)return;
  $("capture-state").textContent=enabled===true?"Clipboard capture active":enabled===false?"Clipboard capture paused — no new records will be collected":"Clipboard capture status unavailable";
 }catch(_){if(epoch===dataEpoch&&!document.hidden)$("capture-state").textContent="Clipboard capture status unavailable";}
}
function invalidateRows(){
 revision=null;entries=[];visibleLimit=PAGE_SIZE;closeDetail();render();
}
function historyReadFailed(){
 invalidateRows();$("capture-state").textContent="Clipboard capture status unavailable";
 // Keep an already-known opt-out usable even if an IPC read fails.
 // Do not let a user opt in against unknown storage state.
 policyKnown=false;setStorageControls(storageAvailable);
 if(!recordingBusy)$("enabled").disabled=!recordingKnown||!$("enabled").checked;
}
async function load(epoch=dataEpoch){
 try{await loadState(epoch);}catch(e){if(epoch===dataEpoch&&!document.hidden)historyReadFailed();throw e;}
}
async function loadState(epoch=dataEpoch){
  const queryAtStart=fullQuery;await updateCapture(epoch);
  if(epoch!==dataEpoch||queryAtStart!==fullQuery||document.hidden)return;
  const rev=await invoke("history_revision");
  if(epoch!==dataEpoch||queryAtStart!==fullQuery||document.hidden)return;
  if(typeof rev!=="string"||!rev)throw Error("Invalid history revision");
  const available=await invoke("history_available");
  if(epoch!==dataEpoch||queryAtStart!==fullQuery||document.hidden)return;
  if(typeof available!=="boolean")throw Error("Invalid history storage state");
  setStorageControls(available);
  if(!storageAvailable){
    recordingKnown=false;$("enabled").checked=false;$("enabled").disabled=true;
    entries=[];closeDetail();render();revision=rev;
    $("status").textContent="Local history unavailable — repair settings/data directory and restart. Windows history is independent.";
    return;
  }
  const enabled=await invoke("history_enabled");
  if(epoch!==dataEpoch||queryAtStart!==fullQuery||document.hidden)return;
  if(typeof enabled!=="boolean")throw Error("Invalid recording state");
  if(!recordingBusy){$("enabled").checked=enabled;recordingKnown=true;$("enabled").disabled=false;}
  // Recording control is available even if querying the SQLite store fails.
  let rows;
  try{rows=await (queryAtStart===null?invoke("history_entries"):invoke("history_search",{query:queryAtStart}));}
  catch(e){if(epoch===dataEpoch&&queryAtStart===fullQuery&&!document.hidden){revision=null;entries=[];closeDetail();render();}throw e;}
  if(epoch!==dataEpoch||queryAtStart!==fullQuery||document.hidden)return;
  // A read may finish before a concurrent deduplication, deletion or
  // retention transaction completes. Do not publish rows from an older
  // revision; the next poll will retry the same query against current data.
  const after=await invoke("history_revision");
  if(epoch!==dataEpoch||queryAtStart!==fullQuery||document.hidden)return;
  if(typeof after!=="string"||!after)throw Error("Invalid history revision");
  if(after!==rev){invalidateRows();$("status").textContent="History changed during read; refreshing…";return;}
  if(!Array.isArray(rows)||rows.length>500||rows.some(row=>!Number.isSafeInteger(row?.id)||row.id<=0||typeof row.preview!=="string"||Array.from(row.preview).length>181||
    !["text","rich text","files","image"].includes(row.kind)||!Number.isSafeInteger(row.copied_at)||row.copied_at<0||row.copied_at>8640000000000)||
    new Set(rows.map(row=>row.id)).size!==rows.length)throw Error("Invalid history rows");
  entries=rows;revision=rev;expireDisplayed();
  if(inspected!==null&&!entries.some(r=>r.id===inspected))closeDetail();
  render();$("status").textContent=entries.length+(fullQuery===null?" items":" matching items")+" · "+(enabled?"Recording future copies":"Recording disabled");
}
async function refreshIfChanged(){
  if(document.hidden)return;
  expireDisplayed();
  if(busy||polling||recordingBusy)return;
  polling=true;const epoch=dataEpoch;
  try{
    const next=await invoke("history_revision");
    if(epoch!==dataEpoch||busy||document.hidden)return;
    if(typeof next!=="string"||!next)throw Error("Invalid history revision");
    if(next!==revision)await load(epoch);else await updateCapture(epoch);
  }catch(e){if(epoch===dataEpoch&&!busy&&!document.hidden){historyReadFailed();$("status").textContent=String(e);}}
  finally{
    try{if(epoch===dataEpoch&&!busy&&storageAvailable&&!policyKnown)await loadPolicy(epoch);}
    catch(e){if(epoch===dataEpoch&&!busy&&!document.hidden)$("status").textContent=String(e);}
    finally{polling=false;}
  }
}
setInterval(refreshIfChanged,1000);
// Opt-out must not wait for a full search, inspection or other DB operation.
$("enabled").addEventListener("change",async()=>{
 if(document.hidden||!storageAvailable||!recordingKnown||recordingBusy)return;
 recordingBusy=true;$("enabled").disabled=true;dataEpoch++;closeDetail();
 const desired=$("enabled").checked,epoch=dataEpoch;let failure=null;
 try{await invoke("set_history_enabled",{enabled:desired});}
 catch(e){failure=e;if(epoch===dataEpoch&&!document.hidden)$("enabled").checked=!desired;}
 finally{
  recordingBusy=false;$("enabled").disabled=document.hidden;dataEpoch++;revision=null;
  if(!document.hidden){
   $("status").textContent=failure?String(failure):(desired?"Recording future copies":"Recording disabled");
   if(!busy)await run(load);
   if(failure&&!document.hidden)$("status").textContent=String(failure);
  }
 }
});
$("refresh").addEventListener("click",()=>run(async()=>{try{await load();}finally{if(!policyKnown)await loadPolicy();}}));
$("clear").addEventListener("click",()=>run(async()=>{if(!window.confirm("Delete all stored clipboard history?"))return;const epoch=dataEpoch;invalidateRows();await invoke("history_clear");if(epoch===dataEpoch&&!document.hidden)await load();}));
$("show-more").addEventListener("click",()=>{if(!document.hidden){visibleLimit+=PAGE_SIZE;render();}});
$("kind-filter").addEventListener("change",()=>{if(document.hidden)return;visibleLimit=PAGE_SIZE;closeDetail();render();});
$("search").addEventListener("input",()=>{
 if(document.hidden)return;visibleLimit=PAGE_SIZE;closeDetail();
 if(fullQuery!==null){fullQuery=null;revision=null;dataEpoch++;entries=[];render();closeDetail();$("status").textContent="Refreshing history…";run(load);}
 else render();
});
async function fullSearch(){
 fullQuery=$("search").value.trim()||null;revision=null;entries=[];visibleLimit=PAGE_SIZE;closeDetail();render();
 $("status").textContent="Searching history…";await load();
}
$("full-search").addEventListener("click",()=>run(fullSearch));
$("search").addEventListener("keydown",e=>{if(e.key==="Enter"){e.preventDefault();run(fullSearch);}});
run(async()=>{try{await load();}finally{await loadPolicy();}});

let nativeEpoch=0,nativeToken=null;
async function revokeNative(token){
    if(token===null)return;
    await invoke("native_history_hide",{token});
}
async function hideNative(){
    const epoch=++nativeEpoch,token=nativeToken;nativeToken=null;$("native-items").replaceChildren();
    try{await revokeNative(token);}catch(e){if(epoch===nativeEpoch&&!document.hidden)$("status").textContent=String(e);}
}
$("native-hide").addEventListener("click",hideNative);
$("native-section").addEventListener("toggle",()=>{if(!$("native-section").open)void hideNative();});
$("native-load").addEventListener("click",()=>run(async()=>{
    const hiding=hideNative(),epoch=nativeEpoch;await hiding;
    if(epoch!==nativeEpoch||document.hidden||!$("native-section").open)return;
    const view=await invoke("native_history_entries");
    if(typeof view?.token!=="string"||!view.token||!Array.isArray(view.items)||view.items.length>100||view.items.some(item=>typeof item?.id!=="string"||!item.id||item.id.length>1024||typeof item.preview!=="string"||Array.from(item.preview).length>181)||new Set(view.items.map(item=>item.id)).size!==view.items.length){
        if(typeof view?.token==="string"&&view.token)await revokeNative(view.token);
        throw Error("Invalid Windows history preview");
    }
    if(epoch!==nativeEpoch||document.hidden||!$("native-section").open){await revokeNative(view.token);return;}
    nativeToken=view.token;
    for(const item of view.items){const li=document.createElement("li"),span=document.createElement("span"),b=document.createElement("button");span.textContent=item.preview;b.textContent="Copy";b.addEventListener("click",()=>run(async()=>{
        if(document.hidden||!$("native-section").open||epoch!==nativeEpoch||nativeToken!==view.token)throw Error("Windows history preview changed; load it again");
        try{await invoke("native_history_restore",{id:item.id,token:view.token});if(epoch===nativeEpoch)$("status").textContent="Restored Windows history item";}
        catch(e){if(epoch===nativeEpoch)await hideNative();throw e;}
    }));li.append(span,b);$("native-items").append(li);}
    $("status").textContent=view.items.length+" Windows history items";
}));

function validPolicy(p){
 return Number.isInteger(p?.max_items)&&p.max_items>=10&&p.max_items<=500&&Number.isInteger(p.retention_days)&&p.retention_days>=1&&p.retention_days<=30&&Number.isInteger(p.max_megabytes)&&p.max_megabytes>=8&&p.max_megabytes<=128;
}
async function loadPolicy(epoch=dataEpoch,replaceDraft=false){
 if(!storageAvailable)return;
 policyKnown=false;setStorageControls(true);
 const p=await invoke("history_policy");
 if(epoch!==dataEpoch||!storageAvailable||document.hidden)return;
 if(!validPolicy(p))throw Error("Invalid history retention settings");
 // Recovering from a temporary read failure must not discard a draft
 // when the stored limits are unchanged. A confirmed save (including a
 // partial failure) or a genuinely changed policy remains authoritative.
 const same=lastPolicy&&["max_items","retention_days","max_megabytes"].every(k=>lastPolicy[k]===p[k]);
 if(replaceDraft||!same){$("max-items").value=p.max_items;$("retention-days").value=p.retention_days;$("max-megabytes").value=p.max_megabytes;}
 lastPolicy={...p};retentionDays=p.retention_days;policyKnown=true;setStorageControls(true);expireDisplayed();
}
$("retention").addEventListener("submit",e=>{e.preventDefault();run(async()=>{
 if(!storageAvailable||!policyKnown)return;
 const policy={max_items:Number($("max-items").value),retention_days:Number($("retention-days").value),max_megabytes:Number($("max-megabytes").value)};
 if(!validPolicy(policy))throw Error("History limits: 10–500 items, 1–30 days, 8–128 MiB (whole numbers)");
 if(!window.confirm("Apply retention limits and delete records that exceed them?"))return;
 const epoch=dataEpoch;
 // A smaller retention budget may invalidate any displayed row or detail.
 // Do not retain the old private data while a cleanup is running or after
 // a partial persistence failure. A successful read must repopulate it.
 policyKnown=false;setStorageControls(true);invalidateRows();
 try{await invoke("save_history_policy",{policy});}
 catch(e){if(epoch===dataEpoch&&!document.hidden){try{await loadPolicy(epoch,true);}catch(_){}}throw e;}
 if(epoch!==dataEpoch||document.hidden)return;
 await loadPolicy(epoch,true);await load(epoch);if(epoch===dataEpoch&&!document.hidden)$("status").textContent="Retention settings saved";
});});


// A minimized/hidden WebView must not retain private rows, thumbnails or a
// Windows-history preview. Pending IPC responses are invalidated immediately.
// On return, normal revision polling recovers even if a prior read is busy.
document.addEventListener("visibilitychange",()=>{
 if(document.hidden){
  dataEpoch++;fullQuery=null;$("search").value="";invalidateRows();$("enabled").disabled=true;
  $("status").textContent="History hidden";
  $("capture-state").textContent="Clipboard capture status unavailable";
  void hideNative();
 }else{revision=null;void refreshIfChanged();}
});
