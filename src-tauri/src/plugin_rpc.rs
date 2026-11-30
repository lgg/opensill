//! One-shot JSON-RPC process transport. Not a sandbox: executable trust is explicit.
use serde_json::{json,Value};
use std::{io::{Read,Write},process::{Command,Stdio},time::{Duration,Instant}};
const LIMIT:u64=256*1024;
pub fn execute(executable:&str,args:&[String],method:&str,text:&str,app:&str,files:&[String])->Result<String,String>{
    let path=std::path::Path::new(executable);
    if !crate::local_path::existing(path)||!path.is_file()||!path.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe")){return Err("Plugin must be an existing absolute .exe".into());}
    if text.len()>64*1024||app.len()>260||files.len()>100||files.iter().map(|p|p.len()).sum::<usize>()>64*1024{return Err("Plugin input too large".into());}
    let payload=serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"selection":text,"application":app,"files":files}})).map_err(|e|e.to_string())?;
    if payload.len()>LIMIT as usize{return Err("Encoded plugin input exceeds limit".into());}
    let mut command=Command::new(path);if let Some(parent)=path.parent(){command.current_dir(parent);}command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]{use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let job=crate::plugin_job::Job::new()?;
    let mut child=command.spawn().map_err(|e|e.to_string())?;
    if let Err(e)=job.attach(&child){crate::plugin_job::stop_child(&mut child,None);return Err(e);}
    let (mut input,mut output)=match(child.stdin.take(),child.stdout.take()){
        (Some(input),Some(output))=>(input,output),_=>{crate::plugin_job::stop_child(&mut child,Some(&job));return Err("Plugin pipes unavailable".into());}
    };
    // No deadlock if the plugin writes output before reading stdin.
    let writer=std::thread::spawn(move||{input.write_all(&payload)?;input.write_all(b"\n")});
    let reader=std::thread::spawn(move||{let mut data=Vec::new();output.by_ref().take(LIMIT+1).read_to_end(&mut data).map(|_|data)});
    let start=Instant::now();
    let status=loop{
        match child.try_wait(){Ok(Some(s))=>break s,Ok(None)=>{},Err(e)=>{crate::plugin_job::stop_child(&mut child,Some(&job));return Err(e.to_string());}}
        if start.elapsed()>Duration::from_secs(10){crate::plugin_job::stop_child(&mut child,Some(&job));return Err("Plugin timed out".into());}
        std::thread::sleep(Duration::from_millis(25));
    };
    // Close the job after the root process exits, terminating descendants holding pipes.
    drop(job);
    // Never block the caller indefinitely on reader join.
    while (!reader.is_finished()||!writer.is_finished())&&start.elapsed()<Duration::from_secs(10){std::thread::sleep(Duration::from_millis(20));}
    if !reader.is_finished()||!writer.is_finished(){return Err("Plugin pipe timed out".into());}
    writer.join().map_err(|_|"Plugin input thread failed")?.map_err(|e|e.to_string())?;
    let bytes=reader.join().map_err(|_|"Plugin output thread failed")?.map_err(|e|e.to_string())?;
    if !status.success()||bytes.len() as u64>LIMIT{return Err("Plugin exited with an error or oversized output".into());}
    parse_response(&bytes)
}
fn parse_response(bytes:&[u8])->Result<String,String>{
    let v:Value=serde_json::from_slice(bytes).map_err(|_|"Invalid plugin JSON-RPC response")?;
    if v.get("jsonrpc").and_then(Value::as_str)!=Some("2.0")||v.get("id").and_then(Value::as_i64)!=Some(1){return Err("Mismatched plugin response".into());}
    if v.get("error").is_some(){return Err("Plugin reported an error".into());}
    v.pointer("/result/text").and_then(Value::as_str).filter(|s|s.len()<=LIMIT as usize).map(str::to_owned).ok_or("Plugin result must contain text".into())
}
#[cfg(test)]
mod tests{use super::*;#[test]fn validates_response(){assert_eq!(parse_response(br#"{"jsonrpc":"2.0","id":1,"result":{"text":"ok"}}"#).unwrap(),"ok");assert!(parse_response(br#"{"jsonrpc":"2.0","id":2,"result":{"text":"ok"}}"#).is_err());}}
