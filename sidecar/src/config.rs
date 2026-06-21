use std::env;
use std::net::SocketAddr;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Config {
    pub listen_addr: String,
    pub admin_addr: String,
    pub upstream_addr: SocketAddr,
    pub monitor_url: String,
    pub service_name: String,
    pub instance_id: String,
    pub environment: String,
    pub version: String,
    pub metrics_port: u16,
    pub heartbeat_interval: Duration,
    pub quiet_window: Duration,
    pub connect_timeout: Duration,
    pub upstream_read_timeout: Duration,
    pub upstream_idle_timeout: Duration,
    pub workers: usize,
    pub max_active_requests: u64,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let upstream_addr = value("UPSTREAM_ADDR", "127.0.0.1:3001")
            .parse()
            .map_err(|e| format!("invalid UPSTREAM_ADDR: {e}"))?;
        let metrics_port = parse("METRICS_PORT", 9090_u16)?;

        Ok(Self {
            listen_addr: value("LISTEN_ADDR", "0.0.0.0:3000"),
            admin_addr: value("ADMIN_ADDR", "0.0.0.0:9090"),
            upstream_addr,
            monitor_url: value("MONITOR_URL", "http://monitor:8080"),
            service_name: value("SERVICE_NAME", "unknown-service"),
            instance_id: env::var("INSTANCE_ID")
                .or_else(|_| env::var("HOSTNAME"))
                .unwrap_or_else(|_| "unknown-instance".to_string()),
            environment: value("ENVIRONMENT", "local"),
            version: value("SERVICE_VERSION", "dev"),
            metrics_port,
            heartbeat_interval: Duration::from_secs(parse("HEARTBEAT_INTERVAL_SECONDS", 5_u64)?),
            quiet_window: Duration::from_secs(parse("DRAIN_QUIET_WINDOW_SECONDS", 30_u64)?),
            connect_timeout: Duration::from_millis(parse("CONNECT_TIMEOUT_MS", 500_u64)?),
            upstream_read_timeout: Duration::from_secs(parse(
                "UPSTREAM_READ_TIMEOUT_SECONDS",
                300_u64,
            )?),
            upstream_idle_timeout: Duration::from_secs(parse(
                "UPSTREAM_IDLE_TIMEOUT_SECONDS",
                60_u64,
            )?),
            workers: parse("WORKERS", 1_usize)?,
            max_active_requests: parse("MAX_ACTIVE_REQUESTS", 10_000_u64)?,
        })
    }
}

fn value(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

fn parse<T>(name: &str, default: T) -> Result<T, String>
where
    T: std::str::FromStr + ToString,
    T::Err: std::fmt::Display,
{
    env::var(name)
        .unwrap_or_else(|_| default.to_string())
        .parse()
        .map_err(|e| format!("invalid {name}: {e}"))
}
