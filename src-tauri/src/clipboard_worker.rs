//! Persistent native clipboard worker: terminate on delayed rendering rather than
//! abandoning a thread that might hold the Windows clipboard lock.
use crate::{clipboard::{Snapshot,CaptureStatus,NativeCaptureError,CaptureBaseline},clipboard_formats::{Bundle,MAX_IMAGE_INPUT},worker_ipc};
use serde::{Serialize,Deserialize};
use std::io;
const MAX_REQUEST:usize=32*1024;
const MAX_RESPONSE:usize=MAX_IMAGE_INPUT+1024*1024;
#[derive(Serialize,Deserialize)]
struct Request{baseline:CaptureBaseline,rich:bool,image_only:bool,excluded:Vec<String>}
type Response=Result<(Snapshot,Bundle),NativeCaptureError>;
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum ReadError{Busy,Timeout,Unavailable,Cancelled}
impl From<NativeCaptureError> for ReadError {
    fn from(error: NativeCaptureError) -> Self {
        match error {
            NativeCaptureError::Busy => Self::Busy,
            NativeCaptureError::Unavailable => Self::Unavailable,
        }
    }
}
impl ReadError{
    pub fn capture_status(self) -> CaptureStatus {
        match self {
            Self::Busy => CaptureStatus::Busy,
            Self::Cancelled => CaptureStatus::Cancelled,
            Self::Timeout => CaptureStatus::Timeout,
            Self::Unavailable => CaptureStatus::Unavailable,
        }
    }
    pub fn status(self) -> &'static str { self.capture_status().label() }
}
fn valid_request(r:&Request)->bool{
    r.baseline.valid()&&!(r.rich&&r.image_only)&&r.excluded.len()<=100&&r.excluded.iter().all(|v|!v.trim().is_empty()&&v.trim()==v.as_str()&&v.len()<=260&&!v.contains(['\\','/'])&&!v.chars().any(char::is_control))
}
pub fn serve()->io::Result<()>{
    worker_ipc::serve(MAX_REQUEST,MAX_RESPONSE,|r:Request|{
        if !valid_request(&r){return Err(worker_ipc::invalid());}
        Ok(crate::clipboard::read_bundle(r.baseline,r.rich,&r.excluded,r.image_only))
    })
}
#[derive(Default)]
pub struct Reader{
    #[cfg(windows)]
    client:worker_ipc::Client<Request,Response>,
}
impl Reader{
    pub(crate) fn reset(&mut self){#[cfg(windows)]self.client.reset();}
    pub fn read(&mut self,baseline:CaptureBaseline,rich:bool,excluded:&[String],image_only:bool,cancel:impl Fn()->bool)->Result<(Snapshot,Bundle),ReadError>{
        if cancel(){return Err(ReadError::Cancelled);}
        #[cfg(windows)]{
            let request=Request{baseline,rich,image_only,excluded:excluded.to_vec()};
            if !valid_request(&request){return Err(ReadError::Unavailable);}
            self.client.request_cancellable("--opensill-clipboard-worker",request,MAX_REQUEST,MAX_RESPONSE,
                std::time::Duration::from_millis(if image_only{5000}else{2000}),cancel)
                .map_err(|e|match e{worker_ipc::TransportError::Timeout=>ReadError::Timeout,worker_ipc::TransportError::Cancelled=>ReadError::Cancelled,_=>ReadError::Unavailable})?
                .map_err(ReadError::from)
        }
        #[cfg(not(windows))]{
            crate::clipboard::read_bundle(baseline,rich,excluded,image_only).map_err(ReadError::from)
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn native_read_failures_are_distinct_from_clipboard_contention() {
        for (error, expected) in [
            (NativeCaptureError::Busy, ReadError::Busy),
            (NativeCaptureError::Unavailable, ReadError::Unavailable),
        ] {
            let frame = bincode::serialize(&error).unwrap();
            let decoded: NativeCaptureError = bincode::deserialize(&frame).unwrap();
            assert_eq!(ReadError::from(decoded), expected);
        }
    }
    #[test]fn invalid_modes_and_exclusions(){
        let baseline = CaptureBaseline::test_baseline(42);
        assert!(!valid_request(&Request{baseline,rich:true,image_only:true,excluded:vec![]}));
        assert!(!valid_request(&Request{baseline,rich:false,image_only:false,excluded:vec!["bad\0name".into()]}));
        assert!(valid_request(&Request{baseline,rich:true,image_only:false,excluded:vec!["keepass.exe".into()]}));
        assert!(!valid_request(&Request{baseline:CaptureBaseline::test_baseline(0),rich:false,image_only:false,excluded:vec![]}));
    }
}
