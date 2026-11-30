use std::{sync::Mutex, time::{Duration,Instant}};
#[derive(Default)]
pub struct CallTimer(Mutex<Option<Instant>>);
impl CallTimer {
    pub fn elapsed(&self) -> Option<u64> {
        self.0.lock().unwrap_or_else(|e|e.into_inner()).map(|i|i.elapsed().as_secs())
    }
    pub fn toggle(&self) -> Option<u64> {
        let mut guard=self.0.lock().unwrap_or_else(|e|e.into_inner());
        if guard.is_some() { *guard=None; None } else { *guard=Some(Instant::now()); Some(Duration::ZERO.as_secs()) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn shared_timer_toggle() {
        let timer=CallTimer::default();
        assert_eq!(timer.elapsed(),None);
        assert_eq!(timer.toggle(),Some(0));
        assert!(timer.elapsed().is_some());
        assert_eq!(timer.toggle(),None);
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
