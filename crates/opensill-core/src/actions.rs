//! Declarative extension format. No filesystem, process or network authority in core.
use serde::{Deserialize,Serialize};
use regex::Regex;
use crate::ContextKind;
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="type",rename_all="snake_case")]
pub enum Trigger{Always,Kind{kind:ContextKind},TextRegex{pattern:String},Application{executable:String},FileExtension{extension:String}}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="type",rename_all="snake_case")]
pub enum Action{Url{template:String},Program{executable:String,args:Vec<String>},PowerShell{template:String},Copy{template:String},Ai{instruction:String}}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
pub struct Rule{pub id:String,pub name:String,pub trigger:Trigger,pub action:Action}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
pub struct Manifest{pub schema:u32,pub id:String,pub name:String,pub version:String,pub actions:Vec<Rule>}
pub struct Context<'a>{pub text:&'a str,pub kind:ContextKind,pub executable:&'a str}
fn valid_id(id:&str)->bool{!id.is_empty()&&id.len()<=64&&id.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_'|b'.'))}
impl Rule{
    pub fn validate(&self)->Result<(),String>{
        if !valid_id(&self.id)||self.name.trim().is_empty()||self.name.len()>80{return Err("Invalid action ID or name".into());}
        match &self.trigger{
            Trigger::TextRegex{pattern}=>{if pattern.len()>512{return Err("Regex too long".into());}Regex::new(pattern).map_err(|e|e.to_string())?;},
            Trigger::Application{executable}=>if executable.is_empty()||executable.len()>260{return Err("Invalid application".into());},
            Trigger::FileExtension{extension}=>if extension.is_empty()||extension.len()>16||!extension.bytes().all(|b|b.is_ascii_alphanumeric()){return Err("Invalid extension (without dot)".into());},
            _=>{}
        }
        match &self.action{
            Action::Url{template}=>{if template.len()>4096{return Err("URL template too long".into());}crate::safe_http_url(&template.replace("{selection}","example"))?;},
            Action::Program{executable,args}=>{if executable.is_empty()||executable.len()>1024||executable.contains("{selection}")||args.len()>32||args.iter().any(|a|a.len()>4096){return Err("Invalid program or argument list".into());}},
            Action::PowerShell{template}=>{if template.contains("{selection}")||template.trim().is_empty()||template.len()>500{return Err("PowerShell templates must be fixed scripts of up to 500 bytes; use Program arguments for dynamic text".into());}},
            Action::Copy{template}|Action::Ai{instruction:template}=>if template.is_empty()||template.len()>4096{return Err("Invalid template".into());},
        } Ok(())
    }
    pub fn matches(&self,c:&Context<'_>)->bool{
        match &self.trigger{
            Trigger::Always=>true,Trigger::Kind{kind}=>*kind==c.kind,
            Trigger::TextRegex{pattern}=>!c.text.is_empty()&&Regex::new(pattern).is_ok_and(|r|r.is_match(c.text)),
            Trigger::Application{executable}=>!c.executable.is_empty()&&executable.eq_ignore_ascii_case(c.executable),
            Trigger::FileExtension{extension}=>c.kind==ContextKind::Path&&c.text.trim().rsplit_once('.').is_some_and(|(_,ext)|ext.eq_ignore_ascii_case(extension))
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
    #[test]fn fixed_shell_only(){let mut r=Rule{id:"r".into(),name:"test".into(),trigger:Trigger::Always,action:Action::PowerShell{template:"echo {selection}".into()}};assert!(r.validate().is_err());r.action=Action::PowerShell{template:"Get-Date".into()};assert!(r.validate().is_ok());}
    #[test]fn regex_match(){let r=Rule{id:"r".into(),name:"test".into(),trigger:Trigger::TextRegex{pattern:"^https:".into()},action:Action::Copy{template:"{selection}".into()}};assert!(r.matches(&Context{text:"https://example.org",kind:ContextKind::Url,executable:"chrome.exe"}));}
}
