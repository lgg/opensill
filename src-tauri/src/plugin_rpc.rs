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
    let writer=match std::thread::Builder::new().name("plugin-input".into()).spawn(move||{input.write_all(&payload)?;input.write_all(b"\n")}){
        Ok(thread)=>thread,Err(e)=>{crate::plugin_job::stop_child(&mut child,Some(&job));return Err(e.to_string());}
    };
    let reader=match std::thread::Builder::new().name("plugin-output".into()).spawn(move||read_output(&mut output)){
        Ok(thread)=>thread,Err(e)=>{crate::plugin_job::stop_child(&mut child,Some(&job));return Err(e.to_string());}
    };
    let mut reader=Some(reader);
    let mut writer=Some(writer);
    let mut completed_output=None;
    let start=Instant::now();
    let status=loop{
        if start.elapsed()>=Duration::from_secs(10){crate::plugin_job::stop_child(&mut child,Some(&job));return Err("Plugin timed out".into());}
        if writer.as_ref().is_some_and(|thread|thread.is_finished()){
            if let Err(e)=finish_input(writer.take().unwrap()){
                crate::plugin_job::stop_child(&mut child,Some(&job));return Err(e);
            }
        }
        // An oversized or broken output pipe is terminal even if the plugin
        // keeps running. Do not retain the child until the full timeout.
        if reader.as_ref().is_some_and(|thread|thread.is_finished()){
            match finish_output(reader.take().unwrap()){
                Ok(bytes)=>completed_output=Some(bytes),
                Err(e)=>{crate::plugin_job::stop_child(&mut child,Some(&job));return Err(e);}
            }
        }
        match child.try_wait(){Ok(Some(s))=>break s,Ok(None)=>{},Err(e)=>{crate::plugin_job::stop_child(&mut child,Some(&job));return Err(e.to_string());}}
        std::thread::sleep(Duration::from_millis(25));
    };
    // Close the job after the root process exits, terminating descendants holding pipes.
    drop(job);
    // Never block the caller indefinitely on reader join.
    while (reader.as_ref().is_some_and(|thread|!thread.is_finished())||writer.as_ref().is_some_and(|thread|!thread.is_finished()))&&start.elapsed()<Duration::from_secs(10){std::thread::sleep(Duration::from_millis(20));}
    if start.elapsed()>=Duration::from_secs(10)||reader.as_ref().is_some_and(|thread|!thread.is_finished())||writer.as_ref().is_some_and(|thread|!thread.is_finished()){return Err("Plugin pipe timed out".into());}
    let bytes=match reader{Some(thread)=>finish_output(thread)?,None=>completed_output.ok_or("Plugin output unavailable")?};
    if let Some(thread)=writer{finish_input(thread)?;}
    if !status.success(){return Err("Plugin exited with an error".into());}
    parse_response(&bytes)
}
fn read_output(output:&mut impl Read)->Result<Vec<u8>,String>{
    let mut data=Vec::new();
    output.take(LIMIT+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len() as u64>LIMIT{return Err("Plugin output exceeds 256 KB".into());}
    Ok(data)
}
fn finish_input(thread:std::thread::JoinHandle<std::io::Result<()>>)->Result<(),String>{
    thread.join().map_err(|_|"Plugin input thread failed".to_owned())?.map_err(|e|e.to_string())
}
fn finish_output(thread:std::thread::JoinHandle<Result<Vec<u8>,String>>)->Result<Vec<u8>,String>{
    thread.join().map_err(|_|"Plugin output thread failed".to_owned())?
}
fn parse_response(bytes:&[u8])->Result<String,String>{
    let v:Value=serde_json::from_slice(bytes).map_err(|_|"Invalid plugin JSON-RPC response")?;
    if v.get("jsonrpc").and_then(Value::as_str)!=Some("2.0")||v.get("id").and_then(Value::as_i64)!=Some(1){return Err("Mismatched plugin response".into());}
    if v.get("error").is_some(){return Err("Plugin reported an error".into());}
    v.pointer("/result/text").and_then(Value::as_str).filter(|s|s.len()<=LIMIT as usize&&!s.contains('\0')).map(str::to_owned).ok_or("Plugin result must contain text".into())
}
#[cfg(test)]
mod tests{use super::*;#[test]fn validates_response(){assert_eq!(parse_response(br#"{"jsonrpc":"2.0","id":1,"result":{"text":"ok"}}"#).unwrap(),"ok");assert!(parse_response(br#"{"jsonrpc":"2.0","id":2,"result":{"text":"ok"}}"#).is_err());}}

#[cfg(test)]
mod output_tests{
    use super::*;
    #[test]fn rejects_oversized_output_without_waiting_for_eof(){
        let mut infinite=std::io::repeat(b'x');
        assert!(read_output(&mut infinite).unwrap_err().contains("exceeds"));
        let bytes=vec![b'x';LIMIT as usize];
        assert_eq!(read_output(&mut bytes.as_slice()).unwrap().len(),LIMIT as usize);
    }
}

#[cfg(test)]
mod input_and_result_tests{
    use super::*;
    #[test]fn input_pipe_errors_are_not_success(){
        assert!(finish_input(std::thread::spawn(||Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe,"closed")))).is_err());
        assert!(finish_input(std::thread::spawn(||Ok(()))).is_ok());
    }
    #[test]fn rejects_nul_in_plugin_text(){
        assert!(parse_response(br#"{"jsonrpc":"2.0","id":1,"result":{"text":"a\u0000b"}}"#).is_err());
    }
}
