//! Bounded clipboard payloads. Raw Windows formats are retained only for opt-in history.
use serde::{Deserialize,Serialize};
use std::path::PathBuf;
pub const MAX_PAYLOAD:usize=8*1024*1024;
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
pub enum Format{Text,Files,Dib,DibV5,Html,Rtf,Png}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
pub struct Part{pub format:Format,pub bytes:Vec<u8>}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq,Default)]
pub struct Bundle{pub parts:Vec<Part>}
impl Bundle{
    pub fn validate(&self)->Result<(),String>{
        if self.parts.is_empty()||self.parts.len()>7||self.parts.iter().any(|p|p.bytes.is_empty())||self.parts.iter().map(|p|p.bytes.len()).sum::<usize>()>MAX_PAYLOAD{return Err("Invalid clipboard payload size".into());}
        for (i,p) in self.parts.iter().enumerate(){
            if self.parts[..i].iter().any(|x|x.format==p.format){return Err("Duplicate clipboard format".into());}
            if p.format==Format::Text&&(p.bytes.len()%2!=0||!p.bytes.ends_with(&[0,0])){return Err("Invalid Unicode clipboard text".into());}
            if p.format==Format::Files&&parse_drop(&p.bytes).is_empty(){return Err("Unsupported file drop format".into());}
        }Ok(())
    }
    pub fn text(s:&str)->Self{
        let bytes=s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
        Self{parts:vec![Part{format:Format::Text,bytes}]}
    }
    pub fn plain_text(&self)->Option<String>{
        let p=self.parts.iter().find(|p|p.format==Format::Text)?;
        let units:Vec<_>=p.bytes.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).take_while(|&x|x!=0).collect();
        Some(String::from_utf16_lossy(&units))
    }
    pub fn files(&self)->Vec<PathBuf>{self.parts.iter().find(|p|p.format==Format::Files).map(|p|parse_drop(&p.bytes)).unwrap_or_default()}
    pub fn preview(&self)->(String,String){
        let files=self.files();if !files.is_empty(){return ("files".into(),files.iter().map(|p|p.to_string_lossy()).collect::<Vec<_>>().join("\n").chars().take(180).collect());}
        if self.parts.iter().any(|p|matches!(p.format,Format::Dib|Format::DibV5|Format::Png)){return ("image".into(),format!("Image ({} KB)",self.parts.iter().map(|p|p.bytes.len()).sum::<usize>()/1024));}
        let rich=self.parts.iter().any(|p|matches!(p.format,Format::Html|Format::Rtf));
        (if rich{"rich text"}else{"text"}.into(),self.plain_text().unwrap_or_else(||"Formatted text".into()).chars().take(180).collect())
    }
}
pub fn parse_drop(data:&[u8])->Vec<PathBuf>{
    // DROPFILES: pFiles DWORD, POINT, fNC BOOL, fWide BOOL.
    if data.len()<22{return Vec::new();}
    let offset=u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let wide=u32::from_le_bytes(data[16..20].try_into().unwrap())!=0;
    if !wide||offset<20||offset>=data.len()||offset%2!=0{return Vec::new();}
    let units:Vec<u16>=data[offset..].chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
    let mut result=Vec::new();
    for s in units.split(|&u|u==0){
        if s.is_empty(){return result;}
        if result.len()>=100||s.len()>32767{return Vec::new();}
        let Ok(s)=String::from_utf16(s)else{return Vec::new();};
        result.push(PathBuf::from(s));
    }
    Vec::new() // missing terminating empty string
}
#[cfg(windows)]
pub fn format_id(format:&Format)->u32{
    use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
    let name=match format{Format::Text=>return 13,Format::Files=>return 15,Format::Dib=>return 8,Format::DibV5=>return 17,Format::Html=>"HTML Format",Format::Rtf=>"Rich Text Format",Format::Png=>"PNG"};
    let wide:Vec<_>=name.encode_utf16().chain(Some(0)).collect();unsafe{RegisterClipboardFormatW(wide.as_ptr())}
}
#[cfg(windows)]
pub fn restore(bundle:Bundle,owner:isize)->Result<(),String>{
    use windows_sys::Win32::{Foundation::{GlobalFree,HGLOBAL,HWND},System::{Memory::*,DataExchange::*}};
    bundle.validate()?;
    if owner==0{return Err("Clipboard owner window unavailable".into());}
    struct Allocation(HGLOBAL);
    impl Drop for Allocation{fn drop(&mut self){if !self.0.is_null(){unsafe{GlobalFree(self.0);}}}}
    struct Lock;
    impl Drop for Lock{fn drop(&mut self){unsafe{CloseClipboard();}}}
    let mut data=Vec::new();
    // Allocate/copy first, before locking the shared clipboard.
    for p in bundle.parts{
        let id=format_id(&p.format);if id==0{return Err("Clipboard format unavailable".into());}
        let h=unsafe{GlobalAlloc(GMEM_MOVEABLE,p.bytes.len())};if h.is_null(){return Err("Clipboard allocation failed".into());}
        let a=Allocation(h);
        let ptr=unsafe{GlobalLock(h)};if ptr.is_null(){return Err("Clipboard allocation lock failed".into());}
        unsafe{std::ptr::copy_nonoverlapping(p.bytes.as_ptr(),ptr.cast::<u8>(),p.bytes.len());GlobalUnlock(h);}
        data.push((id,a));
    }
    for _ in 0..3{
        if unsafe{OpenClipboard(owner as HWND)}==0{std::thread::sleep(std::time::Duration::from_millis(40));continue;}
        let _lock=Lock;
        if unsafe{EmptyClipboard()}==0{return Err("Cannot replace clipboard".into());}
        for (id,a) in &mut data{
            if unsafe{SetClipboardData(*id,a.0)}.is_null(){return Err("Clipboard restored only partially".into());}
            a.0=std::ptr::null_mut(); // ownership transferred to system
        }
        return Ok(());
    }
    Err("Clipboard busy".into())
}
#[cfg(not(windows))]
pub fn restore(_:Bundle,_:isize)->Result<(),String>{Err("Windows adapter only".into())}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn unicode_roundtrip(){let b=Bundle::text("Привет");assert_eq!(b.plain_text().as_deref(),Some("Привет"));assert!(b.validate().is_ok());}
    #[test]fn drop_files(){let mut bytes=vec![0;20];bytes[0]=20;bytes[16]=1;bytes.extend("C:\\a.png\0C:\\b.txt\0\0".encode_utf16().flat_map(u16::to_le_bytes));assert_eq!(parse_drop(&bytes).len(),2);bytes[0]=255;assert!(parse_drop(&bytes).is_empty());}
}
