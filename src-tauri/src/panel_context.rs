//! Single panel context IPC. Keyboard focus can retain the exact external target and
//! selection until the panel loses focus. No retained target is reused by another panel.
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle,Manager,WebviewWindow};
use crate::{actions::{self,Available},clipboard::{ClipboardState,Snapshot},selection::SelectionState,settings::Preferences};

#[derive(Clone)]
struct Frozen{panel:String,target:isize,pid:u32,selection_epoch:u64,selection:Option<Snapshot>}
#[derive(Default)]
pub struct KeyboardContext(Mutex<Option<Frozen>>);
impl KeyboardContext{
    pub fn capture(&self,app:&AppHandle,panel:&str){
        let data=crate::foreground::target().and_then(|target|{
            let pid=crate::foreground::window_pid(target)?;
            let state=app.state::<SelectionState>();let selection_epoch=state.generation();let selection=state.for_target(Some(target));
            Some(Frozen{panel:panel.to_owned(),target,pid,selection_epoch,selection})
        });
        *self.0.lock().unwrap_or_else(|e|e.into_inner())=data;
    }
    pub fn clear(&self,panel:&str){
        let mut s=self.0.lock().unwrap_or_else(|e|e.into_inner());
        if s.as_ref().is_some_and(|v|v.panel==panel){*s=None;}
    }
    fn for_panel(&self,window:&WebviewWindow)->Option<Frozen>{
        if !window.is_focused().unwrap_or(false){return None;}
        self.0.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
            .filter(|s|s.panel==window.label()&&crate::foreground::window_pid(s.target)==Some(s.pid)).cloned()
    }
}
/// Target-sensitive actions may use a retained HWND only from the actual focused panel.
pub fn action_target(app:&AppHandle)->Option<isize>{
    if let Some(target)=crate::foreground::target(){return Some(target);}
    let state=app.state::<KeyboardContext>();
    app.webview_windows().into_values().find_map(|w|state.for_panel(&w).map(|s|s.target))
}
#[derive(Serialize)]
pub struct PanelContext{
    pub snapshot:Snapshot,
    pub clipboard_enabled:bool,
    pub selection_enabled:bool,
    pub selection_status:&'static str,
    pub history_enabled:bool,
    pub prefer_selection:bool,
    pub executable:String,
    pub actions:Vec<Available>,
    pub builtins:Vec<opensill_core::builtins::Item>,
    pub call_control:Option<String>,
}
#[tauri::command]
pub fn panel_context(app:AppHandle,window:WebviewWindow)->PanelContext{
    let clipboard=app.state::<ClipboardState>();
    let selected=app.state::<SelectionState>();
    let live=crate::foreground::target();
    let frozen=if live.is_none(){app.state::<KeyboardContext>().for_panel(&window)}else{None};
    let target=live.or_else(||frozen.as_ref().map(|s|s.target));
    let mut executable=target.map(crate::foreground::window_executable).unwrap_or_default();
    let prefs=app.state::<Preferences>().get();
    let prefer_selection=prefs.profile(window.label()).prefer_selection;
    let selection=if prefer_selection&&selected.enabled()&&target.is_some()&&!prefs.excludes(&executable){
        match &frozen{Some(s)if s.selection_epoch==selected.generation()=>s.selection.clone(),Some(_)=>None,None=>selected.for_target(target)}
    }else{None};
    let same=live==crate::foreground::target()&&frozen.as_ref().is_none_or(|s|crate::foreground::window_pid(s.target)==Some(s.pid));
    if !same{executable.clear();}
    let snapshot=if same{selection.unwrap_or_else(||clipboard.current())}else{clipboard.current()};
    let actions=actions::matching_actions(&app,&snapshot.text,&snapshot.files,&executable);
    let call_control=opensill_core::calls::end_control(&executable).map(|c|c.name.to_owned());
    let mut languages=vec![prefs.translation_language.clone()];languages.extend(prefs.extra_translation_languages.iter().cloned());
    let builtins=opensill_core::builtins::plan(opensill_core::builtins::Input{text:&snapshot.text,kind:snapshot.kind,files:&snapshot.files,image:snapshot.image_available,executable:&executable,languages:&languages,disabled:&prefs.disabled_builtin_groups});
    PanelContext{snapshot,clipboard_enabled:clipboard.enabled(),selection_enabled:selected.enabled(),selection_status:selected.status(),history_enabled:app.state::<crate::history::History>().enabled(),prefer_selection,executable,actions,builtins,call_control}
}
