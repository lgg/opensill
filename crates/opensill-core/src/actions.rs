//! Declarative extension format. No filesystem, process or network authority in core.
use serde::{Deserialize,Serialize};
use regex::{Regex,RegexBuilder};
pub type CompiledPattern=Regex;
use crate::ContextKind;
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="type",rename_all="snake_case")]
pub enum Trigger{Always,Kind{kind:ContextKind},TextRegex{pattern:String},Application{executable:String},FileExtension{extension:String}}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="type",rename_all="snake_case")]
pub enum Action{Url{template:String},Program{executable:String,args:Vec<String>},PowerShell{template:String},Copy{template:String},Ai{instruction:String},Http{url:String,method:HttpMethod},Shortcut{chord:String},Rpc{executable:String,args:Vec<String>,method:String}}
#[derive(Debug,Clone,Copy,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub enum HttpMethod{Get,Post}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
pub struct Rule{pub id:String,pub name:String,#[serde(default="enabled_by_default")] pub enabled:bool,pub trigger:Trigger,pub action:Action}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
pub struct Manifest{pub schema:u32,pub id:String,pub name:String,pub version:String,#[serde(default="enabled_by_default")] pub enabled:bool,pub actions:Vec<Rule>}
fn enabled_by_default()->bool{true}
pub fn compile_pattern(pattern:&str)->Result<Regex,String>{
    if pattern.len()>512{return Err("Regex too long".into());}
    RegexBuilder::new(pattern).size_limit(256*1024).dfa_size_limit(128*1024).build().map_err(|e|e.to_string())
}
pub struct Context<'a>{pub text:&'a str,pub kind:ContextKind,pub executable:&'a str}
fn valid_id(id:&str)->bool{!id.is_empty()&&id.len()<=64&&id.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_'|b'.'))}
impl Rule{
    pub fn validate(&self)->Result<(),String>{
        if !valid_id(&self.id)||self.name.trim().is_empty()||self.name.len()>80{return Err("Invalid action ID or name".into());}
        match &self.trigger{
            Trigger::TextRegex{pattern}=>{compile_pattern(pattern)?;},
            Trigger::Application{executable}=>if executable.is_empty()||executable.len()>260{return Err("Invalid application".into());},
            Trigger::FileExtension{extension}=>if extension.is_empty()||extension.len()>16||!extension.bytes().all(|b|b.is_ascii_alphanumeric()){return Err("Invalid extension (without dot)".into());},
            _=>{}
        }
        match &self.action{
            Action::Url{template}=>{if template.len()>4096{return Err("URL template too long".into());}crate::safe_http_url(&template.replace("{selection}","example"))?;},
            Action::Program{executable,args}=>{if executable.is_empty()||executable.len()>1024||executable.contains("{selection}")||args.len()>32||args.iter().any(|a|a.len()>4096){return Err("Invalid program or argument list".into());}},
            Action::PowerShell{template}=>{if template.contains("{selection}")||template.trim().is_empty()||template.len()>500{return Err("PowerShell templates must be fixed scripts of up to 500 bytes; use Program arguments for dynamic text".into());}},
            Action::Http{url,..}=>{if url.len()>4096{return Err("HTTP URL too long".into());}http_url(url)?;},
            Action::Shortcut{chord}=>{parse_chord(chord)?;},
            Action::Rpc{executable,args,method}=>{if executable.is_empty()||executable.len()>1024||args.len()>16||args.iter().any(|a|a.len()>1024)||!valid_id(method){return Err("Invalid RPC action".into());}},
            Action::Copy{template}|Action::Ai{instruction:template}=>if template.is_empty()||template.len()>4096{return Err("Invalid template".into());},
        } Ok(())
    }
    pub fn matches(&self,c:&Context<'_>)->bool{
        let compiled=match &self.trigger{Trigger::TextRegex{pattern}=>compile_pattern(pattern).ok(),_=>None};
        self.matches_compiled(c,compiled.as_ref())
    }
    pub fn matches_compiled(&self,c:&Context<'_>,compiled:Option<&Regex>)->bool{
        if !self.enabled{return false;}
        match &self.trigger{
            Trigger::Always=>true,Trigger::Kind{kind}=>*kind==c.kind,
            Trigger::TextRegex{..}=>!c.text.is_empty()&&compiled.is_some_and(|r|r.is_match(c.text)),
            Trigger::Application{executable}=>!c.executable.is_empty()&&executable.eq_ignore_ascii_case(c.executable),
            Trigger::FileExtension{extension}=>c.kind==ContextKind::Path&&crate::unquote_path(c.text).rsplit_once('.').is_some_and(|(_,ext)|ext.eq_ignore_ascii_case(extension))
        }
    }
}
impl Manifest{
    pub fn validate(&self)->Result<(),String>{
        if self.schema!=1||!valid_id(&self.id)||self.name.is_empty()||self.name.len()>100||self.version.is_empty()||self.version.len()>40||self.actions.len()>40{return Err("Unsupported manifest".into());}
        let mut ids=std::collections::HashSet::new();for r in &self.actions{r.validate()?;if !ids.insert(&r.id){return Err("Duplicate action ID".into());}}Ok(())
    }
}
pub fn render_url(template:&str,text:&str)->Result<String,String>{
    if text.len()>8000{return Err("Text too long for URL".into());}
    let encoded:String=url::form_urlencoded::byte_serialize(text.as_bytes()).collect();
    crate::safe_http_url(&template.replace("{selection}",&encoded))
}
pub fn substitute(template:&str,text:&str)->Result<String,String>{
    if text.len()>64*1024{return Err("Selection too long".into());}
    let value=template.replace("{selection}",text);
    if value.len()>128*1024||value.contains('\0'){return Err("Invalid expanded value".into());}Ok(value)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn url_escapes_injection(){let s=render_url("https://example.org/?q={selection}","a&x=2").unwrap();assert_eq!(url::Url::parse(&s).unwrap().query_pairs().count(),1);}
    #[test]fn fixed_shell_only(){let mut r=Rule{id:"r".into(),name:"test".into(),enabled:true,trigger:Trigger::Always,action:Action::PowerShell{template:"echo {selection}".into()}};assert!(r.validate().is_err());r.action=Action::PowerShell{template:"Get-Date".into()};assert!(r.validate().is_ok());}
    #[test]fn regex_match(){let r=Rule{id:"r".into(),name:"test".into(),enabled:true,trigger:Trigger::TextRegex{pattern:"^https:".into()},action:Action::Copy{template:"{selection}".into()}};assert!(r.matches(&Context{text:"https://example.org",kind:ContextKind::Url,executable:"chrome.exe"}));}
}

pub fn http_url(value:&str)->Result<url::Url,String>{
    let u=url::Url::parse(value).map_err(|e|e.to_string())?;
    let loopback=matches!(u.host_str(),Some("localhost"|"127.0.0.1"|"[::1]"|"::1"));
    if !(u.scheme()=="https"||u.scheme()=="http"&&loopback)||u.host_str().is_none()||!u.username().is_empty()||u.password().is_some()||u.fragment().is_some(){return Err("HTTP actions require HTTPS or loopback HTTP, without credentials or fragment".into());}
    Ok(u)
}
/// Win32 virtual-key codes, kept as plain numbers in the independent core.
pub fn parse_chord(chord:&str)->Result<Vec<u16>,String>{
    let parts:Vec<_>=chord.split('+').map(str::trim).collect();
    if parts.len()<2||parts.len()>5{return Err("Use a modifier plus a key, e.g. Ctrl+Alt+M".into());}
    let mut out=Vec::new();
    for (i,p) in parts.iter().enumerate(){
        let k=p.to_ascii_uppercase();
        let code=if i+1<parts.len(){match k.as_str(){"CTRL"=>0x11,"ALT"=>0x12,"SHIFT"=>0x10,"WIN"=>0x5b,_=>return Err("Unknown modifier".into())}}
        else if k.len()==1&&k.as_bytes()[0].is_ascii_alphanumeric(){u16::from(k.as_bytes()[0])}
        else if let Some(n)=k.strip_prefix('F').and_then(|v|v.parse::<u16>().ok()).filter(|v|(1..=24).contains(v)){0x70+n-1}
        else{match k.as_str(){"SPACE"=>0x20,"ENTER"=>0x0d,"ESC"=>0x1b,_=>return Err("Unsupported shortcut key".into())}};
        if out.contains(&code){return Err("Duplicate modifier".into());}out.push(code);
    }
    Ok(out)
}
#[cfg(test)]
mod extra_tests{
    use super::*;
    #[test]fn key_parser(){assert_eq!(parse_chord("Ctrl+Alt+M").unwrap(),vec![0x11,0x12,0x4d]);assert!(parse_chord("Ctrl+Ctrl+M").is_err());assert!(parse_chord("M").is_err());}
    #[test]fn http_tls(){assert!(http_url("https://example.org").is_ok());assert!(http_url("http://192.168.1.1").is_err());assert!(http_url("http://localhost:9000").is_ok());}
}

#[cfg(test)]
mod lifecycle_tests{
    use super::*;
    #[test]fn legacy_rules_enabled_by_default(){
        let r:Rule=serde_json::from_str(r#"{"id":"x","name":"X","trigger":{"type":"always"},"action":{"type":"copy","template":"{selection}"}}"#).unwrap();
        assert!(r.enabled);assert!(r.matches(&Context{text:"a",kind:ContextKind::Text,executable:""}));
        let r=Rule{enabled:false,..r};assert!(!r.matches(&Context{text:"a",kind:ContextKind::Text,executable:""}));
    }
    #[test]fn quoted_file_extensions(){
        let r=Rule{id:"x".into(),name:"X".into(),enabled:true,trigger:Trigger::FileExtension{extension:"png".into()},action:Action::Copy{template:"{selection}".into()}};
        assert!(r.matches(&Context{text:r#""C:\My File.PNG""#,kind:ContextKind::Path,executable:"explorer.exe"}));
    }
}
