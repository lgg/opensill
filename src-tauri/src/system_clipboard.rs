//! Explicit Windows history access. Does not enable history or import records.
use serde::{Serialize,Deserialize};
#[derive(Serialize,Deserialize)]
pub struct Item{pub id:String,pub preview:String}
#[cfg(windows)]
pub fn list()->Result<Vec<Item>,String>{
    use windows::ApplicationModel::DataTransfer::{Clipboard,ClipboardHistoryItemsResultStatus as Status,StandardDataFormats};
    let _com=crate::winrt::Com::init()?;
    if !Clipboard::IsHistoryEnabled().map_err(|e|e.to_string())?{return Err("Windows history is disabled; OpenSill history works independently".into());}
    let result=Clipboard::GetHistoryItemsAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    if result.Status().map_err(|e|e.to_string())?!=Status::Success{return Err("Windows did not grant history access; use Win+V instead".into());}
    let items=result.Items().map_err(|e|e.to_string())?;
    let mut out=Vec::new();
    let text_format=StandardDataFormats::Text().map_err(|e|e.to_string())?;
    for i in 0..items.Size().map_err(|e|e.to_string())?.min(100){
        let item=items.GetAt(i).map_err(|e|e.to_string())?;
        let id=item.Id().map_err(|e|e.to_string())?.to_string_lossy();
        let content=item.Content().map_err(|e|e.to_string())?;
        let preview=if content.Contains(&text_format).unwrap_or(false){
            content.GetTextAsync().and_then(|v|v.join()).map(|v|v.to_string_lossy().chars().take(180).collect()).unwrap_or_else(|_|"Text unavailable".into())
        }else{"Non-text item".into()};
        out.push(Item{id,preview});
    }Ok(out)
}
#[cfg(windows)]
pub fn restore(id:&str)->Result<(),String>{
    use windows::ApplicationModel::DataTransfer::{Clipboard,ClipboardHistoryItemsResultStatus as Status,SetHistoryItemAsContentStatus};
    let _com=crate::winrt::Com::init()?;
    let result=Clipboard::GetHistoryItemsAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    if result.Status().map_err(|e|e.to_string())?!=Status::Success{return Err("Windows history unavailable".into());}
    let items=result.Items().map_err(|e|e.to_string())?;
    for i in 0..items.Size().map_err(|e|e.to_string())?.min(100){
        let item=items.GetAt(i).map_err(|e|e.to_string())?;
        if item.Id().map_err(|e|e.to_string())?.to_string_lossy()==id{
            let result=Clipboard::SetHistoryItemAsContent(&item).map_err(|e|e.to_string())?;
            return if result==SetHistoryItemAsContentStatus::Success{Ok(())}else{Err("Windows rejected the clipboard item".into())};
        }
    }Err("Item no longer in Windows history".into())
}
#[cfg(not(windows))]
pub fn list()->Result<Vec<Item>,String>{Err("Windows adapter only".into())}
#[cfg(not(windows))]
pub fn restore(_: &str)->Result<(),String>{Err("Windows adapter only".into())}
