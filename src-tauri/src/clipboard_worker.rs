//! Persistent, isolated native clipboard reader. A delayed-rendering owner can block
//! GetClipboardData; the host terminates the helper rather than abandoning a thread
//! that holds the Windows clipboard lock. No UI, history or clipboard writes here.
use crate::{clipboard::Snapshot,clipboard_formats::{Bundle,MAX_IMAGE_INPUT}};
use bincode::Options;
use serde::{Serialize,Deserialize,de::DeserializeOwned};
use std::io::{self,Read,Write};

const MAX_REQUEST:usize=32*1024;
const MAX_RESPONSE:usize=MAX_IMAGE_INPUT+1024*1024;
#[derive(Serialize,Deserialize)]
struct Request{rich:bool,image_only:bool,excluded:Vec<String>}
type Response=Result<(Snapshot,Bundle),()>;

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum ReadError{Busy,Timeout,Unavailable}
impl ReadError{
    pub fn status(self)->&'static str{match self{
        Self::Busy=>"busy",
        Self::Timeout=>"Clipboard owner timed out; reader restarted. Refresh to retry.",
        Self::Unavailable=>"Clipboard reader unavailable; refresh to retry.",
    }}
}
fn codec(limit:usize)->impl Options{
    bincode::DefaultOptions::new().with_fixint_encoding().with_limit(limit as u64).reject_trailing_bytes()
}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Invalid clipboard worker frame")}
fn write_frame<T:Serialize>(w:&mut impl Write,v:&T,limit:usize)->io::Result<()>{
    let bytes=codec(limit).serialize(v).map_err(|_|invalid())?;
    if bytes.is_empty()||bytes.len()>limit{return Err(invalid());}
    w.write_all(&(bytes.len() as u32).to_le_bytes())?;
    w.write_all(&bytes)?;w.flush()
}
fn read_frame<T:DeserializeOwned>(r:&mut impl Read,limit:usize)->io::Result<T>{
    let mut n=[0;4];r.read_exact(&mut n)?;
    let len=u32::from_le_bytes(n) as usize;
    if len==0||len>limit{return Err(invalid());}
    let mut bytes=vec![0;len];r.read_exact(&mut bytes)?;
    codec(limit).deserialize(&bytes).map_err(|_|invalid())
}
fn valid_request(r:&Request)->bool{
    !(r.rich&&r.image_only)&&r.excluded.len()<=100&&r.excluded.iter().all(|v|!v.is_empty()&&v.len()<=260&&!v.contains('\0'))
}
pub fn serve()->io::Result<()>{
    let stdin=io::stdin();let stdout=io::stdout();
    let(mut input,mut output)=(stdin.lock(),stdout.lock());
    loop{
        let r:Request=match read_frame(&mut input,MAX_REQUEST){
            Ok(r)=>r,Err(e)if e.kind()==io::ErrorKind::UnexpectedEof=>return Ok(()),Err(e)=>return Err(e),
        };
        if !valid_request(&r){return Err(invalid());}
        let result=crate::clipboard::read_bundle(r.rich,&r.excluded,r.image_only);
        write_frame(&mut output,&result,MAX_RESPONSE)?;
    }
}
#[derive(Default)]
pub struct Reader{
    #[cfg(windows)]
    session:Option<native::Session>,
}
impl Reader{
    pub fn read(&mut self,rich:bool,excluded:&[String],image_only:bool)->Result<(Snapshot,Bundle),ReadError>{
        #[cfg(windows)]{
            let request=Request{rich,image_only,excluded:excluded.to_vec()};
            if !valid_request(&request){return Err(ReadError::Unavailable);}
            if self.session.is_none(){self.session=Some(native::Session::new().map_err(|_|ReadError::Unavailable)?);}
            let result=self.session.as_mut().unwrap().request(request);
            if matches!(result,Err(ReadError::Timeout|ReadError::Unavailable)){self.session.take();}
            result
        }
        #[cfg(not(windows))]{
            crate::clipboard::read_bundle(rich,excluded,image_only).map_err(|_|ReadError::Busy)
        }
    }
}
#[cfg(windows)]
mod native{
    use super::*;
    use std::{process::{Child,Command,Stdio},sync::mpsc,time::Duration,os::windows::process::CommandExt};
    type Task=(Request,mpsc::SyncSender<io::Result<Response>>);
    pub(super) struct Session{child:Child,tx:mpsc::SyncSender<Task>,_job:crate::plugin_job::Job}
    impl Session{
        pub(super) fn new()->Result<Self,String>{
            let job=crate::plugin_job::Job::new()?;
            let exe=std::env::current_exe().map_err(|e|e.to_string())?;
            let mut child=Command::new(exe).arg("--opensill-clipboard-worker")
                .creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
                .spawn().map_err(|e|e.to_string())?;
            if let Err(e)=job.attach(&child){let _=child.kill();let _=child.wait();return Err(e);}
            let(mut input,mut output)=match(child.stdin.take(),child.stdout.take()){
                (Some(i),Some(o))=>(i,o),
                _=>{let _=child.kill();let _=child.wait();return Err("Worker pipe unavailable".into());}
            };
            let(tx,rx)=mpsc::sync_channel::<Task>(1);
            // Only this thread touches the pipes; the supervisor never blocks on pipe IO.
            let started=std::thread::Builder::new().name("clipboard-ipc".into()).spawn(move||{
                while let Ok((request,reply))=rx.recv(){
                    let result=write_frame(&mut input,&request,MAX_REQUEST)
                        .and_then(|_|read_frame(&mut output,MAX_RESPONSE));
                    let failed=result.is_err();let _=reply.send(result);
                    if failed{break;}
                }
            });
            if let Err(e)=started{let _=child.kill();let _=child.wait();return Err(e.to_string());}
            Ok(Self{child,tx,_job:job})
        }
        pub(super) fn request(&mut self,request:Request)->Result<(Snapshot,Bundle),ReadError>{
            let timeout=Duration::from_secs(if request.image_only{5}else{2});
            let(tx,rx)=mpsc::sync_channel(1);
            self.tx.try_send((request,tx)).map_err(|_|ReadError::Unavailable)?;
            match rx.recv_timeout(timeout){
                Ok(Ok(Ok(value)))=>Ok(value),
                Ok(Ok(Err(())))=>Err(ReadError::Busy),
                Err(mpsc::RecvTimeoutError::Timeout)=>Err(ReadError::Timeout),
                _=>Err(ReadError::Unavailable),
            }
        }
    }
    impl Drop for Session{
        fn drop(&mut self){
            // Terminate the process holding the native clipboard lock. Job close is
            // an extra lifetime guarantee if the main app exits unexpectedly.
            let _=self.child.kill();let _=self.child.wait();
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn frame_roundtrip(){
        let r=Request{rich:true,image_only:false,excluded:vec!["keepass.exe".into()]};
        let mut bytes=Vec::new();write_frame(&mut bytes,&r,MAX_REQUEST).unwrap();
        let value:Request=read_frame(&mut bytes.as_slice(),MAX_REQUEST).unwrap();
        assert!(value.rich);assert_eq!(value.excluded,r.excluded);assert!(valid_request(&value));
    }
    #[test]fn rejects_bad_frames_before_allocating(){
        for n in [0u32,MAX_REQUEST as u32+1,u32::MAX]{
            assert!(read_frame::<Request>(&mut n.to_le_bytes().as_slice(),MAX_REQUEST).is_err());
        }
        let mut bytes=Vec::new();write_frame(&mut bytes,&Request{rich:false,image_only:false,excluded:vec![]},MAX_REQUEST).unwrap();
        bytes.pop();assert!(read_frame::<Request>(&mut bytes.as_slice(),MAX_REQUEST).is_err());
    }
    #[test]fn invalid_modes_and_exclusions(){
        assert!(!valid_request(&Request{rich:true,image_only:true,excluded:vec![]}));
        assert!(!valid_request(&Request{rich:false,image_only:false,excluded:vec!["bad\0name".into()]}));
    }
}
