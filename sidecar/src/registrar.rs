use crate::config::Config;
use crate::metrics;
use crate::state::RuntimeState;
use async_trait::async_trait;
use log::{info, warn};
use pingora::server::ShutdownWatch;
use pingora::services::background::BackgroundService;
use serde::Serialize;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub struct Registrar {
    config: Config,
    state: Arc<RuntimeState>,
}

#[derive(Serialize)]
struct Registration<'a> {
    instance_id: &'a str,
    service_name: &'a str,
    environment: &'a str,
    version: &'a str,
    metrics_port: u16,
    active_http: u64,
    active_sse: u64,
    drain_state: &'a str,
    started_at: u64,
    last_request_at: u64,
}

impl Registrar {
    pub fn new(config: Config, state: Arc<RuntimeState>) -> Self {
        Self { config, state }
    }

    async fn heartbeat(&self) -> Result<(), String> {
        let snapshot = self.state.snapshot();
        let payload = Registration {
            instance_id: &self.config.instance_id,
            service_name: &self.config.service_name,
            environment: &self.config.environment,
            version: &self.config.version,
            metrics_port: self.config.metrics_port,
            active_http: snapshot.active_http,
            active_sse: snapshot.active_sse,
            drain_state: snapshot.drain_state,
            started_at: snapshot.started_at,
            last_request_at: snapshot.last_request_at,
        };
        let (authority, base_path) = parse_http_base(&self.config.monitor_url)?;
        let body = serde_json::to_vec(&payload).map_err(|error| error.to_string())?;
        let path = format!("{base_path}/api/v1/instances/register");
        let request = format!(
            "POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );

        let mut stream = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            TcpStream::connect(authority),
        )
        .await
        .map_err(|_| "registry connect timeout".to_string())?
        .map_err(|error| error.to_string())?;
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
        stream
            .write_all(&body)
            .await
            .map_err(|error| error.to_string())?;

        let mut response = [0_u8; 256];
        let read = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            stream.read(&mut response),
        )
        .await
        .map_err(|_| "registry response timeout".to_string())?
        .map_err(|error| error.to_string())?;
        let status_line = std::str::from_utf8(&response[..read])
            .map_err(|error| error.to_string())?
            .lines()
            .next()
            .unwrap_or_default();
        if !is_success_status(status_line) {
            return Err(format!("registry returned {status_line}"));
        }
        Ok(())
    }
}

fn is_success_status(status_line: &str) -> bool {
    // Expected form: "HTTP/1.1 200 OK" — split out the numeric token and verify it is 2xx.
    let mut parts = status_line.split_whitespace();
    let _version = parts.next();
    parts
        .next()
        .and_then(|code| code.parse::<u16>().ok())
        .is_some_and(|code| (200..300).contains(&code))
}

fn parse_http_base(url: &str) -> Result<(&str, String), String> {
    let remainder = url
        .strip_prefix("http://")
        .ok_or_else(|| "MONITOR_URL must use http://".to_string())?;
    let (authority, path) = remainder.split_once('/').map_or_else(
        || (remainder, String::new()),
        |(authority, path)| {
            let path = path.trim_matches('/');
            let base = if path.is_empty() {
                String::new()
            } else {
                format!("/{path}")
            };
            (authority, base)
        },
    );
    if authority.is_empty() || !authority.contains(':') {
        return Err("MONITOR_URL must include host and port".to_string());
    }
    Ok((authority, path))
}

#[async_trait]
impl BackgroundService for Registrar {
    async fn start(&self, mut shutdown: ShutdownWatch) {
        let mut interval = tokio::time::interval(self.config.heartbeat_interval);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    match self.heartbeat().await {
                        Ok(()) => metrics::REGISTRATION_HEALTHY.set(1),
                        Err(error) => {
                            metrics::REGISTRATION_HEALTHY.set(0);
                            warn!("registry heartbeat failed: {error}");
                        }
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_ok() {
                        info!("registrar received shutdown");
                    }
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_success_status, parse_http_base};

    #[test]
    fn parses_monitor_base_url() {
        assert_eq!(
            parse_http_base("http://monitor:8080").unwrap(),
            ("monitor:8080", String::new())
        );
        assert_eq!(
            parse_http_base("http://monitor:8080/base/").unwrap(),
            ("monitor:8080", "/base".to_string())
        );
    }

    #[test]
    fn status_line_classification() {
        assert!(is_success_status("HTTP/1.1 200 OK"));
        assert!(is_success_status("HTTP/1.1 204"));
        assert!(!is_success_status("HTTP/1.1 502 Bad Gateway"));
        assert!(!is_success_status("HTTP/1.1 500 Internal Server Error"));
        assert!(!is_success_status(""));
    }
}
