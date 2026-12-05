//! Deterministic timer domain. The adapter supplies a monotonic millisecond
//! clock that includes suspend time when the platform supports it.
use serde::Serialize;

#[derive(Default)]
pub struct CallState {
    started: Option<u64>,
    revision: u64,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CallStatus {
    pub elapsed: Option<u64>,
    pub token: String,
}
impl CallState {
    pub fn status(&self, now: u64) -> CallStatus {
        CallStatus {
            elapsed: self.started.map(|at| now.saturating_sub(at) / 1000),
            token: self.revision.to_string(),
        }
    }
    pub fn set(&mut self, running: bool, expected: &str, now: u64) -> Result<CallStatus, String> {
        if self.revision.to_string() != expected {
            return Err("Call timer changed on another panel; refresh and retry".into());
        }
        if self.started.is_some() != running {
            self.started = running.then_some(now);
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(self.status(now))
    }
}
#[derive(Default)]
pub struct CountdownState {
    deadline: Option<u64>,
    paused: Option<u64>,
    expired: bool,
    generation: u64,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CountdownStatus {
    pub remaining: Option<u64>,
    pub expired: bool,
    pub paused: bool,
    pub token: String,
}
impl CountdownState {
    pub fn status(&self, now: u64) -> CountdownStatus {
        let remaining = self
            .paused
            .or_else(|| self.deadline.map(|d| d.saturating_sub(now)));
        CountdownStatus {
            remaining: remaining.map(|ms| ms / 1000 + u64::from(ms % 1000 != 0)),
            expired: self.expired,
            paused: self.paused.is_some(),
            token: self.generation.to_string(),
        }
    }
    fn check(&self, expected: &str) -> Result<(), String> {
        if self.generation.to_string() != expected {
            return Err("Countdown changed; refresh and retry".into());
        }
        Ok(())
    }
    pub fn start(
        &mut self,
        minutes: u32,
        expected: &str,
        now: u64,
    ) -> Result<CountdownStatus, String> {
        if !(1..=1440).contains(&minutes) {
            return Err("Choose 1–1440 minutes".into());
        }
        self.check(expected)?;
        let deadline = now
            .checked_add(u64::from(minutes) * 60_000)
            .ok_or("Countdown deadline unavailable")?;
        self.generation = self.generation.wrapping_add(1);
        self.deadline = Some(deadline);
        self.paused = None;
        self.expired = false;
        Ok(self.status(now))
    }
    pub fn stop(&mut self, expected: &str, now: u64) -> Result<CountdownStatus, String> {
        self.check(expected)?;
        let generation = self.generation.wrapping_add(1);
        *self = Self {
            generation,
            ..Default::default()
        };
        Ok(self.status(now))
    }
    pub fn set_paused(
        &mut self,
        paused: bool,
        expected: &str,
        now: u64,
    ) -> Result<CountdownStatus, String> {
        self.check(expected)?;
        if paused {
            if self.paused.is_some() {
                return Ok(self.status(now));
            }
            let remaining = self
                .deadline
                .and_then(|d| d.checked_sub(now))
                .filter(|&ms| ms > 0)
                .ok_or("Countdown is no longer running")?;
            self.deadline = None;
            self.paused = Some(remaining);
        } else {
            let remaining = self.paused.ok_or("Countdown is not paused")?;
            self.deadline = Some(
                now.checked_add(remaining)
                    .ok_or("Countdown deadline unavailable")?,
            );
            self.paused = None;
        }
        self.generation = self.generation.wrapping_add(1);
        Ok(self.status(now))
    }
    /// Return the alert generation once. A stop/restart invalidates a
    /// queued alert even if the native UI has not yet handled it.
    pub fn expire(&mut self, now: u64) -> Option<u64> {
        if self.deadline.is_some_and(|d| d <= now) {
            self.deadline = None;
            self.expired = true;
            Some(self.generation)
        } else {
            None
        }
    }
    pub fn current_expiration(&self, generation: u64) -> bool {
        self.expired && self.generation == generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn call_state_uses_elapsed_time_and_never_resets_on_repeat() {
        let mut s = CallState::default();
        let a = s.set(true, "0", 1000).unwrap();
        assert_eq!(a.elapsed, Some(0));
        assert_eq!(s.status(3999).elapsed, Some(2));
        assert_eq!(s.set(true, &a.token, 5000).unwrap().elapsed, Some(4));
        assert!(s.set(false, "0", 5000).is_err());
        let b = s.set(false, &a.token, 5000).unwrap();
        assert_eq!(b.elapsed, None);
        assert!(s.set(true, &a.token, 6000).is_err());
        assert_eq!(s.set(true, &b.token, 6000).unwrap().elapsed, Some(0));
    }
    #[test]
    fn countdown_rounds_up_and_expires_once_after_large_clock_advance() {
        let mut s = CountdownState::default();
        let a = s.start(1, "0", 2000).unwrap();
        assert_eq!(a.remaining, Some(60));
        assert_eq!(s.status(61_999).remaining, Some(1));
        assert_eq!(s.status(62_000).remaining, Some(0));
        assert!(s.expire(61_999).is_none());
        let alert = s.expire(100_000).unwrap();
        assert!(s.current_expiration(alert));
        assert_eq!(s.status(100_000).remaining, None);
        assert!(s.status(100_000).expired);
        assert!(s.expire(200_000).is_none());
        s.stop(&a.token, 200_000).unwrap();
        assert!(!s.current_expiration(alert));
    }
    #[test]
    fn paused_duration_is_exact_and_stale_mutations_are_rejected() {
        let mut s = CountdownState::default();
        let a = s.start(1, "0", 0).unwrap();
        let b = s.set_paused(true, &a.token, 12_345).unwrap();
        assert_eq!(b.remaining, Some(48));
        assert_eq!(s.status(1_000_000), b);
        assert!(s.expire(1_000_000).is_none());
        assert!(s.stop(&a.token, 1_000_000).is_err());
        assert_eq!(s.set_paused(true, &b.token, 1_000_000).unwrap(), b);
        let c = s.set_paused(false, &b.token, 1_000_000).unwrap();
        assert!(!c.paused);
        assert!(s.expire(1_047_654).is_none());
        assert!(s.expire(1_047_655).is_some());
        assert!(s.set_paused(true, &c.token, 1_047_655).is_err());
    }
    #[test]
    fn invalid_duration_and_overflow_do_not_mutate_reviewed_state() {
        let mut s = CountdownState::default();
        let initial = s.status(0);
        for duration in [0, 1441, u32::MAX] {
            assert!(s.start(duration, "0", 0).is_err());
        }
        assert!(s.start(1, "0", u64::MAX).is_err());
        assert_eq!(s.status(0), initial);
        let a = s.start(1440, "0", 0).unwrap();
        assert_eq!(a.remaining, Some(86400));
        let b = s.set_paused(true, &a.token, 1).unwrap();
        assert!(s.set_paused(false, &b.token, u64::MAX).is_err());
        assert_eq!(s.status(u64::MAX), b);
    }
    #[test]
    fn elapsed_but_not_yet_notified_cannot_be_paused_or_revived() {
        let mut s = CountdownState::default();
        let a = s.start(1, "0", 0).unwrap();
        assert!(s.set_paused(true, &a.token, 60_000).is_err());
        let b = s.start(2, &a.token, 60_000).unwrap();
        assert!(s.expire(60_000).is_none());
        assert!(s.stop(&a.token, 60_000).is_err());
        let alert = s.expire(180_000).unwrap();
        assert!(s.current_expiration(alert));
        s.start(1, &b.token, 180_000).unwrap();
        assert!(!s.current_expiration(alert));
    }
}
