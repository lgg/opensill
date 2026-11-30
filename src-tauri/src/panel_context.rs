//! One IPC round trip for a consistent panel context; never returns selection from a different target.
use serde::Serialize;
use tauri::{AppHandle,Manager};
use crate::{actions::{self,Available},clipboard::{ClipboardState,Snapshot},selection::SelectionState,settings::Preferences};
#[derive(Serialize)]
pub struct PanelContext{
    pub snapshot:Snapshot,
    pub clipboard_enabled:bool,
    pub selection_enabled:bool,
    pub history_enabled:bool,
    pub executable:String,
    pub actions:Vec<Available>,
    pub call_control:Option<String>,
}
#[tauri::command]
pub fn panel_context(app:AppHandle,prefer_selection:bool)->PanelContext{
    let clipboard=app.state::<ClipboardState>();
    let selected=app.state::<SelectionState>();
    let target=crate::foreground::target();
    let mut executable=target.map(crate::foreground::window_executable).unwrap_or_default();
    let prefs=app.state::<Preferences>().get();
    let selection=if prefer_selection&&target.is_some()&&!prefs.excludes(&executable){selected.for_target(target)}else{None};
    // A window switch during process lookup invalidates both selection and app-specific actions.
    let same=target==crate::foreground::target();
    if !same{executable.clear();}
    let snapshot=if same{selection.unwrap_or_else(||clipboard.current())}else{clipboard.current()};
    let actions=actions::matching_actions(&app,&snapshot.text,&snapshot.files,&executable);
    let call_control=opensill_core::calls::end_control(&executable).map(|c|c.name.to_owned());
    PanelContext{snapshot,clipboard_enabled:clipboard.enabled(),selection_enabled:selected.enabled(),history_enabled:app.state::<crate::history::History>().enabled(),executable,actions,call_control}
}
