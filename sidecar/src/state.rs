use crate::metrics;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum DrainState {
    Running = 0,
    Draining = 1,
    Safe = 2,
    Terminating = 3,
}

impl DrainState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "RUNNING",
            Self::Draining => "DRAINING",
            Self::Safe => "SAFE",
            Self::Terminating => "TERMINATING",
        }
    }
}

impl From<u8> for DrainState {
    fn from(value: u8) -> Self {
        match value {
            1 => Self::Draining,
            2 => Self::Safe,
            3 => Self::Terminating,
            _ => Self::Running,
        }
    }
}

#[derive(Debug)]
pub struct RuntimeState {
    active_total: AtomicU64,
    active_http: AtomicU64,
    active_sse: AtomicU64,
    drain_state: AtomicU8,
    last_request_unix: AtomicU64,
    zero_since_unix_ms: AtomicU64,
    quiet_window: Duration,
    max_active: u64,
    started_at_unix: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub active_http: u64,
    pub active_sse: u64,
    pub drain_state: &'static str,
    pub last_request_at: u64,
    pub started_at: u64,
}

impl RuntimeState {
    pub fn new(quiet_window: Duration, max_active: u64) -> Self {
        Self {
            active_total: AtomicU64::new(0),
            active_http: AtomicU64::new(0),
            active_sse: AtomicU64::new(0),
            drain_state: AtomicU8::new(DrainState::Running as u8),
            last_request_unix: AtomicU64::new(0),
            zero_since_unix_ms: AtomicU64::new(0),
            quiet_window,
            max_active,
            started_at_unix: unix_seconds(),
        }
    }

    pub fn try_begin_http(&self) -> bool {
        if self.drain_state() != DrainState::Running {
            return false;
        }
        if self
            .active_total
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < self.max_active).then_some(active + 1)
            })
            .is_err()
        {
            return false;
        }
        self.active_http.fetch_add(1, Ordering::AcqRel);
        metrics::ACTIVE_HTTP.inc();
        self.last_request_unix
            .store(unix_seconds(), Ordering::Release);
        self.zero_since_unix_ms.store(0, Ordering::Release);
        true
    }

    pub fn move_http_to_sse(&self) {
        self.active_http.fetch_sub(1, Ordering::AcqRel);
        self.active_sse.fetch_add(1, Ordering::AcqRel);
        metrics::ACTIVE_HTTP.dec();
        metrics::ACTIVE_SSE.inc();
    }

    pub fn end_http(&self) {
        self.active_http.fetch_sub(1, Ordering::AcqRel);
        self.active_total.fetch_sub(1, Ordering::AcqRel);
        metrics::ACTIVE_HTTP.dec();
        self.note_zero_if_draining();
    }

    pub fn end_sse(&self) {
        self.active_sse.fetch_sub(1, Ordering::AcqRel);
        self.active_total.fetch_sub(1, Ordering::AcqRel);
        metrics::ACTIVE_SSE.dec();
        self.note_zero_if_draining();
    }

    pub fn begin_drain(&self) -> DrainState {
        let _ = self.drain_state.compare_exchange(
            DrainState::Running as u8,
            DrainState::Draining as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        metrics::DRAIN_STATE.set(self.drain_state.load(Ordering::Acquire) as i64);
        self.note_zero_if_draining();
        self.refresh_drain_state()
    }

    pub fn drain_state(&self) -> DrainState {
        self.refresh_drain_state()
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            active_http: self.active_http.load(Ordering::Acquire),
            active_sse: self.active_sse.load(Ordering::Acquire),
            drain_state: self.drain_state().as_str(),
            last_request_at: self.last_request_unix.load(Ordering::Acquire),
            started_at: self.started_at_unix,
        }
    }

    fn refresh_drain_state(&self) -> DrainState {
        let state = DrainState::from(self.drain_state.load(Ordering::Acquire));
        if state != DrainState::Draining || self.active_total() != 0 {
            return state;
        }

        let zero_since = self.zero_since_unix_ms.load(Ordering::Acquire);
        if zero_since != 0
            && unix_millis().saturating_sub(zero_since) >= self.quiet_window.as_millis() as u64
            && self
                .drain_state
                .compare_exchange(
                    DrainState::Draining as u8,
                    DrainState::Safe as u8,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
        {
            metrics::DRAIN_STATE.set(DrainState::Safe as i64);
            return DrainState::Safe;
        }
        DrainState::from(self.drain_state.load(Ordering::Acquire))
    }

    fn note_zero_if_draining(&self) {
        if DrainState::from(self.drain_state.load(Ordering::Acquire)) == DrainState::Draining
            && self.active_total() == 0
        {
            let _ = self.zero_since_unix_ms.compare_exchange(
                0,
                unix_millis(),
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    fn active_total(&self) -> u64 {
        self.active_total.load(Ordering::Acquire)
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_waits_for_quiet_window() {
        metrics::init();
        let state = RuntimeState::new(Duration::from_millis(5), 10);
        assert!(state.try_begin_http());
        assert_eq!(state.begin_drain(), DrainState::Draining);
        state.end_http();
        assert_eq!(state.drain_state(), DrainState::Draining);
        std::thread::sleep(Duration::from_millis(8));
        assert_eq!(state.drain_state(), DrainState::Safe);
    }

    #[test]
    fn capacity_reservation_is_exact() {
        metrics::init();
        let state = RuntimeState::new(Duration::from_secs(1), 1);
        assert!(state.try_begin_http());
        assert!(!state.try_begin_http());
        state.end_http();
        assert!(state.try_begin_http());
        state.end_http();
    }
}
