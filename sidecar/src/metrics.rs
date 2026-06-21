use once_cell::sync::Lazy;
use prometheus::{
    register_histogram_vec, register_int_counter_vec, register_int_gauge, HistogramVec,
    IntCounterVec, IntGauge,
};

pub static ACTIVE_HTTP: Lazy<IntGauge> = Lazy::new(|| {
    register_int_gauge!(
        "sidecar_active_http_requests",
        "Currently active non-SSE HTTP requests"
    )
    .expect("register active HTTP gauge")
});

pub static ACTIVE_SSE: Lazy<IntGauge> = Lazy::new(|| {
    register_int_gauge!(
        "sidecar_active_sse_connections",
        "Currently active SSE connections"
    )
    .expect("register active SSE gauge")
});

pub static REQUESTS: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "sidecar_requests_total",
        "Completed proxied requests",
        &["kind", "status_class"]
    )
    .expect("register requests counter")
});

pub static PROXY_ERRORS: Lazy<IntCounterVec> = Lazy::new(|| {
    register_int_counter_vec!(
        "sidecar_proxy_errors_total",
        "Proxy failures",
        &["kind", "reason"]
    )
    .expect("register proxy error counter")
});

pub static REQUEST_DURATION: Lazy<HistogramVec> = Lazy::new(|| {
    register_histogram_vec!(
        "sidecar_request_duration_seconds",
        "End-to-end proxy request duration",
        &["kind"],
        vec![0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 15.0, 30.0, 120.0, 300.0]
    )
    .expect("register request duration histogram")
});

pub static DRAIN_STATE: Lazy<IntGauge> = Lazy::new(|| {
    register_int_gauge!(
        "sidecar_drain_state",
        "Drain state: 0 running, 1 draining, 2 safe, 3 terminating"
    )
    .expect("register drain gauge")
});

pub static REGISTRATION_HEALTHY: Lazy<IntGauge> = Lazy::new(|| {
    register_int_gauge!(
        "sidecar_registration_healthy",
        "Whether the most recent registry heartbeat succeeded"
    )
    .expect("register registration gauge")
});

pub fn init() {
    Lazy::force(&ACTIVE_HTTP);
    Lazy::force(&ACTIVE_SSE);
    Lazy::force(&REQUESTS);
    Lazy::force(&PROXY_ERRORS);
    Lazy::force(&REQUEST_DURATION);
    Lazy::force(&DRAIN_STATE);
    Lazy::force(&REGISTRATION_HEALTHY);
}
