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
struct CountdownInner{deadline:Option<SystemTime>,paused:Option<Duration>,expired:bool,generation:u64}
#[derive(Clone,serde::Serialize)]
pub struct CountdownStatus{pub remaining:Option<u64>,pub expired:bool,pub paused:bool,pub token:String}
impl CountdownInner{
    fn status(&self)->CountdownStatus{
        let remaining=self.paused.or_else(||self.deadline.map(|d|d.duration_since(SystemTime::now()).unwrap_or_default()));
        CountdownStatus{remaining:remaining.map(|t|t.as_secs()+u64::from(t.subsec_nanos()>0)),expired:self.expired,paused:self.paused.is_some(),token:self.generation.to_string()}
    }
    fn check(&self,expected:&str)->Result<(),String>{
        if self.generation.to_string()!=expected{return Err("Countdown changed; refresh and retry".into());}Ok(())
    }
}
impl Countdown{
    pub fn start(&self,minutes:u32,expected:&str)->Result<CountdownStatus,String>{
        if !(1..=1440).contains(&minutes){return Err("Choose 1–1440 minutes".into());}
        let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());
        state.check(expected)?;
        state.generation=state.generation.wrapping_add(1);
        state.deadline=Some(SystemTime::now()+Duration::from_secs(u64::from(minutes)*60));state.paused=None;state.expired=false;Ok(state.status())
    }
    pub fn stop(&self,expected:&str)->Result<CountdownStatus,String>{
        let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());
        state.check(expected)?;
        let generation=state.generation.wrapping_add(1);*state=CountdownInner{generation,..Default::default()};Ok(state.status())
    }
    pub fn set_paused(&self,paused:bool,expected:&str)->Result<CountdownStatus,String>{
        let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());state.check(expected)?;
        let now=SystemTime::now();
        if paused{
            if state.paused.is_some(){return Ok(state.status());}
            let remaining=state.deadline.and_then(|d|d.duration_since(now).ok()).filter(|t|!t.is_zero()).ok_or("Countdown is no longer running")?;
            state.deadline=None;state.paused=Some(remaining);
        }else{
            let Some(remaining)=state.paused else{return Err("Countdown is not paused".into());};
            state.deadline=Some(now.checked_add(remaining).ok_or("Countdown deadline unavailable")?);state.paused=None;
        }
        state.generation=state.generation.wrapping_add(1);Ok(state.status())
    }
    pub fn status(&self)->CountdownStatus{self.0.lock().unwrap_or_else(|e|e.into_inner()).status()}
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
            if crate::ensure_running(&app).is_err(){break;}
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
    #[test]fn validation_and_stop(){let t=Countdown::default();assert!(t.start(0,"0").is_err());let started=t.start(1,"0").unwrap();assert!(t.status().remaining.unwrap()>0);t.stop(&started.token).unwrap();assert!(t.status().remaining.is_none());}
    #[test]fn stale_countdown_mutations_cannot_stop_or_restart_new_timer(){
        let t=Countdown::default();let first=t.start(1,"0").unwrap();
        assert!(t.start(2,"0").is_err());assert!(t.stop("0").is_err());
        let next=t.start(5,&first.token).unwrap();
        assert!(t.stop(&first.token).is_err());assert_eq!(t.status().token,next.token);
        assert!(t.status().remaining.unwrap()>0);
        let stopped=t.stop(&next.token).unwrap();assert!(stopped.remaining.is_none());
        assert!(t.start(1,&next.token).is_err());
    }
    #[test]fn pause_freezes_remaining_and_resume_revokes_old_generation(){
        let t=Countdown::default();let running=t.start(5,"0").unwrap();
        let paused=t.set_paused(true,&running.token).unwrap();
        assert!(paused.paused&&paused.remaining.unwrap()>0&&!paused.expired);
        assert!(t.0.lock().unwrap().deadline.is_none());
        assert_eq!(t.status().remaining,paused.remaining);assert!(t.expire().is_none());
        assert!(t.set_paused(false,&running.token).is_err());
        let resumed=t.set_paused(false,&paused.token).unwrap();assert!(!resumed.paused&&resumed.remaining.unwrap()>0);
        assert_ne!(resumed.token,paused.token);assert!(t.stop(&paused.token).is_err());
        let paused_again=t.set_paused(true,&resumed.token).unwrap();
        let restarted=t.start(2,&paused_again.token).unwrap();assert!(!restarted.paused);
        assert!(t.set_paused(false,&paused_again.token).is_err());
    }
    #[test]fn cannot_pause_elapsed_or_resume_stopped_timer(){
        let t=Countdown::default();assert!(t.set_paused(true,"0").is_err());assert!(t.set_paused(false,"0").is_err());
        let running=t.start(1,"0").unwrap();
        t.0.lock().unwrap().deadline=Some(SystemTime::now()-Duration::from_secs(1));
        assert!(t.set_paused(true,&running.token).is_err());
        assert!(t.expire().is_some());assert!(t.status().expired&&!t.status().paused);
    }
    #[test]fn expires_once(){let t=Countdown::default();t.0.lock().unwrap().deadline=Some(SystemTime::now()-Duration::from_secs(1));assert!(t.expire().is_some());assert!(t.expire().is_none());assert!(t.status().expired);}
    #[test]fn stop_or_restart_invalidates_queued_expiry(){
        let t=Countdown::default();t.start(1,"0").unwrap();
        t.0.lock().unwrap().deadline=Some(SystemTime::now()-Duration::from_secs(1));
        let generation=t.expire().unwrap();assert!(t.current_expiration(generation));
        let stopped=t.stop(&t.status().token).unwrap();assert!(!t.current_expiration(generation));
        t.start(1,&stopped.token).unwrap();assert!(!t.current_expiration(generation));
    }
}
