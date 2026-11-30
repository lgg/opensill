//! Windows Job Object is process lifetime containment, not a security sandbox.
#[cfg(windows)]
pub struct Job(windows_sys::Win32::Foundation::HANDLE);
// An owned kernel handle can be transferred to another thread. No borrowed pointers.
#[cfg(windows)]
unsafe impl Send for Job {}
#[cfg(windows)]
impl Job{
    pub fn new()->Result<Self,String>{
        use windows_sys::Win32::System::JobObjects::*;
        let handle=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
        if handle.is_null(){return Err(format!("Create plugin job: {}",std::io::Error::last_os_error()));}
        let job=Self(handle);
        let mut info:JOBOBJECT_EXTENDED_LIMIT_INFORMATION=unsafe{std::mem::zeroed()};
        info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE|JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        info.BasicLimitInformation.ActiveProcessLimit=8;
        if unsafe{SetInformationJobObject(handle,JobObjectExtendedLimitInformation,(&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),std::mem::size_of_val(&info) as u32)}==0{
            return Err(format!("Set plugin job limits: {}",std::io::Error::last_os_error()));
        }
        Ok(job)
    }
    pub fn terminate(&self){unsafe{windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0,1);}}
    pub fn attach(&self,child:&std::process::Child)->Result<(),String>{
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        if unsafe{AssignProcessToJobObject(self.0,child.as_raw_handle())}==0{
            return Err(format!("Attach plugin process: {}",std::io::Error::last_os_error()));
        }
        Ok(())
    }
}
#[cfg(windows)]
impl Drop for Job{fn drop(&mut self){unsafe{windows_sys::Win32::Foundation::CloseHandle(self.0);}}}
#[cfg(not(windows))]
pub struct Job;
#[cfg(not(windows))]
impl Job{
    pub fn new()->Result<Self,String>{Err("External plugin process containment is not available on this platform".into())}
    pub fn terminate(&self){}
    pub fn attach(&self,_:&std::process::Child)->Result<(),String>{Err("Unsupported platform".into())}
}

/// Bound cleanup even if a native process does not signal its exit promptly.
/// Dropping the associated job also requests termination of remaining descendants.
pub fn stop_child(child:&mut std::process::Child,job:Option<&Job>){
    if let Some(job)=job{job.terminate();}
    let _=child.kill();
    let deadline=std::time::Instant::now()+std::time::Duration::from_millis(350);
    while std::time::Instant::now()<deadline{
        match child.try_wait(){Ok(None)=>std::thread::sleep(std::time::Duration::from_millis(10)),_=>break}
    }
}
