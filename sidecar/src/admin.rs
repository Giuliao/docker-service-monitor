use crate::state::{DrainState, RuntimeState};
use async_trait::async_trait;
use http::{Method, Response, StatusCode};
use pingora::apps::http_app::ServeHttp;
use pingora::protocols::http::ServerSession;
use prometheus::{Encoder, TextEncoder};
use serde_json::json;
use std::sync::Arc;

pub struct AdminApp {
    state: Arc<RuntimeState>,
}

impl AdminApp {
    pub fn new(state: Arc<RuntimeState>) -> Self {
        Self { state }
    }
}

#[async_trait]
impl ServeHttp for AdminApp {
    async fn response(&self, session: &mut ServerSession) -> Response<Vec<u8>> {
        let path = session.req_header().uri.path();
        let method = &session.req_header().method;

        match (method, path) {
            (&Method::GET, "/metrics") => {
                // Force a drain-state refresh so the gauge reflects any pending
                // DRAINING -> SAFE transition by the time Prometheus scrapes us.
                let _ = self.state.drain_state();
                metrics_response()
            }
            (&Method::GET, "/healthz") => text_response(StatusCode::OK, "ok\n"),
            (&Method::GET, "/readyz") => {
                if self.state.drain_state() == DrainState::Running {
                    text_response(StatusCode::OK, "ready\n")
                } else {
                    text_response(StatusCode::SERVICE_UNAVAILABLE, "not ready\n")
                }
            }
            (&Method::POST, "/drain") => {
                let state = self.state.begin_drain();
                json_response(StatusCode::ACCEPTED, &json!({"state": state.as_str()}))
            }
            (&Method::GET, "/drain/status") | (&Method::GET, "/status") => {
                json_response(StatusCode::OK, &self.state.snapshot())
            }
            _ => text_response(StatusCode::NOT_FOUND, "not found\n"),
        }
    }
}

fn metrics_response() -> Response<Vec<u8>> {
    let encoder = TextEncoder::new();
    let families = prometheus::gather();
    let mut body = Vec::with_capacity(4096);
    encoder
        .encode(&families, &mut body)
        .expect("encode metrics");
    response(StatusCode::OK, encoder.format_type(), body)
}

fn json_response<T: serde::Serialize>(status: StatusCode, value: &T) -> Response<Vec<u8>> {
    response(
        status,
        "application/json",
        serde_json::to_vec(value).expect("serialize admin response"),
    )
}

fn text_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    response(
        status,
        "text/plain; charset=utf-8",
        body.as_bytes().to_vec(),
    )
}

fn response(status: StatusCode, content_type: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, content_type)
        .header(http::header::CONTENT_LENGTH, body.len())
        .body(body)
        .expect("build admin response")
}
