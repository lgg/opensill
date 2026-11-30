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
