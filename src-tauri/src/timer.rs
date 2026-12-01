use std::{sync::Mutex,time::{Duration,Instant}};
#[derive(Default)]
pub struct CallTimer(Mutex<CallState>);
#[derive(Default)]
struct CallState{started:Option<Instant>,revision:u64}
#[derive(Clone,serde::Serialize)]
pub struct CallStatus{pub elapsed:Option<u64>,pub token:String}
impl CallState{
    fn status(&self)->CallStatus{CallStatus{elapsed:self.started.map(|at|at.elapsed().as_secs()),token:self.revision.to_string()}}
    fn set(&mut self,running:bool,expected:&str)->Result<CallStatus,String>{
        // A stale Stop must never terminate a newer timer, and repeated
        // Start requests must not reset an already running call.
        if self.revision.to_string()!=expected{return Err("Call timer changed on another panel; refresh and retry".into());}
        if self.started.is_some()!=running{
            self.started=running.then(Instant::now);
            self.revision=self.revision.wrapping_add(1);
        }
        Ok(self.status())
    }
}
impl CallTimer{
    pub fn status(&self)->CallStatus{self.0.lock().unwrap_or_else(|e|e.into_inner()).status()}
    pub fn set(&self,running:bool,expected:&str)->Result<CallStatus,String>{
        self.0.lock().map_err(|_|"Call timer unavailable")?.set(running,expected)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn call_timer_rejects_stale_starts_and_stops_across_panels(){
        let timer=CallTimer::default();
        let initial=timer.status();assert!(initial.elapsed.is_none());
        let started=timer.set(true,&initial.token).unwrap();assert_eq!(started.elapsed,Some(0));
        assert!(timer.set(true,&initial.token).is_err());
        assert_eq!(timer.set(true,&started.token).unwrap().token,started.token);
        let stopped=timer.set(false,&started.token).unwrap();assert!(stopped.elapsed.is_none());
        let next=timer.set(true,&stopped.token).unwrap();
        assert!(timer.set(false,&started.token).is_err());
        assert_eq!(timer.status().token,next.token);
        assert!(timer.status().elapsed.is_some());
    }
}

/// Countdown lives in Rust, not in a utility window. The deadline uses wall time so sleep
/// and resume do not restart the countdown; notification delivery is once per generation.
use std::time::SystemTime;
#[derive(Default)]
pub struct Countdown(Mutex<CountdownInner>);
#[derive(Default)]
struct CountdownInner{deadline:Option<SystemTime>,expired:bool,generation:u64}
#[derive(Clone,serde::Serialize)]
pub struct CountdownStatus{pub remaining:Option<u64>,pub expired:bool}
impl Countdown{
    pub fn start(&self,minutes:u32)->Result<(),String>{
        if !(1..=1440).contains(&minutes){return Err("Choose 1–1440 minutes".into());}
        let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());
        state.generation=state.generation.wrapping_add(1);
        state.deadline=Some(SystemTime::now()+Duration::from_secs(u64::from(minutes)*60));state.expired=false;Ok(())
    }
    pub fn stop(&self){let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());let generation=state.generation.wrapping_add(1);*state=CountdownInner{generation,..Default::default()};}
    pub fn status(&self)->CountdownStatus{
        let s=self.0.lock().unwrap_or_else(|e|e.into_inner());
        CountdownStatus{remaining:s.deadline.map(|d|d.duration_since(SystemTime::now()).map(|t|t.as_secs()+u64::from(t.subsec_nanos()>0)).unwrap_or(0)),expired:s.expired}
    }
    fn expire(&self)->Option<u64>{
        let mut s=self.0.lock().unwrap_or_else(|e|e.into_inner());
        if s.deadline.is_some_and(|d|d<=SystemTime::now()){
            s.deadline=None;s.expired=true;Some(s.generation)
        }else{None}
    }
    fn current_expiration(&self,generation:u64)->bool{
        let state=self.0.lock().unwrap_or_else(|e|e.into_inner());
        state.expired&&state.generation==generation
    }
    pub fn worker(app:tauri::AppHandle){
        use tauri::Manager;
        use tauri_plugin_dialog::DialogExt;
        std::thread::spawn(move||loop{
            std::thread::sleep(Duration::from_millis(500));
            if let Some(generation)=app.state::<Countdown>().expire(){
                // A restart/stop between expiry and queued delivery invalidates
                // the old alert. Already displayed native alerts remain dismissible.
                let handle=app.clone();
                let _=app.run_on_main_thread(move||{
                    if handle.state::<Countdown>().current_expiration(generation)&&!handle.state::<crate::Lifecycle>().quitting.load(std::sync::atomic::Ordering::Acquire){
                        handle.dialog().message("Time is up!").title("OpenSill — reminder").show(|_|{});
                    }
                });
            }
        });
    }
}
#[cfg(test)]
mod countdown_tests{
    use super::*;
    #[test]fn validation_and_stop(){let t=Countdown::default();assert!(t.start(0).is_err());t.start(1).unwrap();assert!(t.status().remaining.unwrap()>0);t.stop();assert!(t.status().remaining.is_none());}
    #[test]fn expires_once(){let t=Countdown::default();t.0.lock().unwrap().deadline=Some(SystemTime::now()-Duration::from_secs(1));assert!(t.expire().is_some());assert!(t.expire().is_none());assert!(t.status().expired);}
    #[test]fn stop_or_restart_invalidates_queued_expiry(){
        let t=Countdown::default();t.start(1).unwrap();
        t.0.lock().unwrap().deadline=Some(SystemTime::now()-Duration::from_secs(1));
        let generation=t.expire().unwrap();assert!(t.current_expiration(generation));
        t.stop();assert!(!t.current_expiration(generation));
        t.start(1).unwrap();assert!(!t.current_expiration(generation));
    }
}
