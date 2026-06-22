use crate::config::Config;
use crate::request_ctx::RequestContext;
use crate::state::{DrainState, RuntimeState};
use async_trait::async_trait;
use bytes::Bytes;
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use pingora::http::ResponseHeader;
use pingora::prelude::*;
use pingora::proxy::{ProxyHttp, Session};
use std::sync::Arc;
use std::time::Duration;

const RETRY_AFTER_DRAINING_SECONDS: u32 = 30;
const RETRY_AFTER_CAPACITY_SECONDS: u32 = 1;

pub struct SidecarProxy {
    config: Config,
    state: Arc<RuntimeState>,
}

impl SidecarProxy {
    pub fn new(config: Config, state: Arc<RuntimeState>) -> Self {
        Self { config, state }
    }
}

#[async_trait]
impl ProxyHttp for SidecarProxy {
    type CTX = RequestContext;

    fn new_ctx(&self) -> Self::CTX {
        RequestContext::new(self.state.clone())
    }

    async fn request_filter(&self, session: &mut Session, ctx: &mut Self::CTX) -> Result<bool> {
        if ctx.start() {
            return Ok(false);
        }

        let (body, retry_after) = match self.state.drain_state() {
            DrainState::Running => (
                Bytes::from_static(b"sidecar capacity exceeded\n"),
                RETRY_AFTER_CAPACITY_SECONDS,
            ),
            DrainState::Draining => (
                Bytes::from_static(b"sidecar is draining\n"),
                RETRY_AFTER_DRAINING_SECONDS,
            ),
            DrainState::Safe | DrainState::Terminating => (
                Bytes::from_static(b"sidecar is not accepting traffic\n"),
                RETRY_AFTER_DRAINING_SECONDS,
            ),
        };
        let mut response = ResponseHeader::build(503, Some(2))?;
        response.insert_header(RETRY_AFTER, retry_after.to_string())?;
        response.insert_header(CONTENT_TYPE, "text/plain; charset=utf-8")?;
        response.insert_header(http::header::CONTENT_LENGTH, body.len().to_string())?;
        session
            .write_response_header(Box::new(response), false)
            .await?;
        session.write_response_body(Some(body), true).await?;
        Ok(true)
    }

    async fn upstream_peer(
        &self,
        _session: &mut Session,
        _ctx: &mut Self::CTX,
    ) -> Result<Box<HttpPeer>> {
        let mut peer = HttpPeer::new(self.config.upstream_addr, false, String::new());
        peer.options.connection_timeout = Some(self.config.connect_timeout);
        peer.options.total_connection_timeout = Some(self.config.connect_timeout);
        peer.options.read_timeout = Some(self.config.upstream_read_timeout);
        peer.options.idle_timeout = Some(self.config.upstream_idle_timeout);
        Ok(Box::new(peer))
    }

    async fn upstream_response_filter(
        &self,
        _session: &mut Session,
        upstream_response: &mut ResponseHeader,
        ctx: &mut Self::CTX,
    ) -> Result<()> {
        ctx.set_status(upstream_response.status.as_u16());
        let is_sse = upstream_response
            .headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.to_ascii_lowercase().starts_with("text/event-stream"))
            .unwrap_or(false);
        if is_sse {
            ctx.mark_sse();
        }
        Ok(())
    }

    fn upstream_response_body_filter(
        &self,
        _session: &mut Session,
        body: &mut Option<Bytes>,
        _end_of_stream: bool,
        ctx: &mut Self::CTX,
    ) -> Result<Option<Duration>> {
        if let Some(chunk) = body.as_ref() {
            ctx.observe_response_chunk(chunk);
        }
        Ok(None)
    }

    async fn logging(&self, _session: &mut Session, error: Option<&Error>, ctx: &mut Self::CTX) {
        ctx.finish(error.is_some());
    }
}
