use crate::metrics;
use crate::sse::DoneDetector;
use crate::state::RuntimeState;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestKind {
    Http,
    Sse,
}

impl RequestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Sse => "sse",
        }
    }
}

pub struct RequestContext {
    state: Arc<RuntimeState>,
    started_at: Instant,
    kind: RequestKind,
    active: bool,
    finished: bool,
    status: Option<u16>,
    detector: DoneDetector,
}

impl RequestContext {
    pub fn new(state: Arc<RuntimeState>) -> Self {
        Self {
            state,
            started_at: Instant::now(),
            kind: RequestKind::Http,
            active: false,
            finished: false,
            status: None,
            detector: DoneDetector::default(),
        }
    }

    pub fn start(&mut self) -> bool {
        if self.state.try_begin_http() {
            self.active = true;
            true
        } else {
            false
        }
    }

    pub fn mark_sse(&mut self) {
        if self.active && self.kind == RequestKind::Http {
            self.state.move_http_to_sse();
            self.kind = RequestKind::Sse;
        }
    }

    pub fn set_status(&mut self, status: u16) {
        self.status = Some(status);
    }

    pub fn observe_response_chunk(&mut self, chunk: &[u8]) {
        if self.kind == RequestKind::Sse {
            self.detector.observe(chunk);
        }
    }

    pub fn finish(&mut self, proxy_error: bool) {
        if self.finished || !self.active {
            return;
        }

        let kind = self.kind.as_str();
        let status = self.status.unwrap_or(if proxy_error { 502 } else { 200 });
        let status_class = match status {
            100..=199 => "1xx",
            200..=299 => "2xx",
            300..=399 => "3xx",
            400..=499 => "4xx",
            _ => "5xx",
        };
        metrics::REQUESTS
            .with_label_values(&[kind, status_class])
            .inc();
        metrics::REQUEST_DURATION
            .with_label_values(&[kind])
            .observe(self.started_at.elapsed().as_secs_f64());
        if proxy_error {
            metrics::PROXY_ERRORS
                .with_label_values(&[kind, "proxy"])
                .inc();
        } else if self.kind == RequestKind::Sse && !self.detector.seen() {
            metrics::PROXY_ERRORS
                .with_label_values(&[kind, "ended_without_done"])
                .inc();
        }

        self.release();
        self.finished = true;
    }

    fn release(&mut self) {
        if !self.active {
            return;
        }
        match self.kind {
            RequestKind::Http => self.state.end_http(),
            RequestKind::Sse => self.state.end_sse(),
        }
        self.active = false;
    }
}

impl Drop for RequestContext {
    fn drop(&mut self) {
        self.release();
    }
}
