use pingora::apps::http_app::HttpServer;
use pingora::prelude::*;
use pingora::server::configuration::ServerConf;
use pingora::services::listening::Service;
use service_monitor_sidecar::admin::AdminApp;
use service_monitor_sidecar::config::Config;
use service_monitor_sidecar::proxy::SidecarProxy;
use service_monitor_sidecar::registrar::Registrar;
use service_monitor_sidecar::state::RuntimeState;
use std::sync::Arc;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let config = Config::from_env().unwrap_or_else(|error| {
        eprintln!("configuration error: {error}");
        std::process::exit(2);
    });
    service_monitor_sidecar::metrics::init();

    let state = Arc::new(RuntimeState::new(
        config.quiet_window,
        config.max_active_requests,
    ));

    let server_conf = ServerConf {
        threads: config.workers,
        upstream_keepalive_pool_size: 128,
        grace_period_seconds: Some(config.quiet_window.as_secs()),
        graceful_shutdown_timeout_seconds: Some(300),
        // Pingora counts the initial upstream attempt in max_retries.
        max_retries: 1,
        ..ServerConf::default()
    };

    let mut server = Server::new_with_opt_and_conf(None, server_conf);
    server.bootstrap();

    let proxy = SidecarProxy::new(config.clone(), state.clone());
    let mut proxy_service = pingora::proxy::http_proxy_service(&server.configuration, proxy);
    proxy_service.add_tcp(&config.listen_addr);

    let admin = HttpServer::new_app(AdminApp::new(state.clone()));
    let mut admin_service = Service::new("sidecar admin".to_string(), admin);
    admin_service.add_tcp(&config.admin_addr);

    let registrar = background_service("registry heartbeat", Registrar::new(config, state));

    server.add_service(proxy_service);
    server.add_service(admin_service);
    server.add_service(registrar);
    server.run_forever();
}
