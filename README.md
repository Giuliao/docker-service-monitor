# Docker Service Monitor

基于 Sidecar 数据面的 Docker HTTP/SSE 服务监控器：

- Rust + Pingora sidecar 位于业务请求链路中，精确统计活跃 HTTP 和 SSE。
- Go 控制面维护租约注册、Web UI、Prometheus HTTP SD 和 drain 操作。
- Prometheus 直接拉取每个 sidecar 的 `/metrics`。
- 示例服务提供 OpenAI Chat Completions 风格的 JSON 与 SSE 响应。

## 架构

```text
client :3000 -> Rust sidecar -> 127.0.0.1:3001 app
                       |-> heartbeat -> Go monitor :8080
Prometheus -> monitor HTTP SD -> sidecar :9090/metrics
```

`app` 与 `sidecar` 使用 `network_mode: service:app` 共享网络命名空间。业务进程只监听 loopback 的 `3001`，因此外部流量无法绕过 sidecar。

## 启动

要求：Docker 24+、Docker Compose v2。

```bash
docker compose up -d --build
```

访问：

- 监控页面：http://localhost:8080
- 示例业务：http://localhost:3000
- Prometheus：http://localhost:9091

## 验证 JSON 与 SSE

```bash
curl -sS \
  -H 'Content-Type: application/json' \
  -d '{"model":"demo","stream":false}' \
  http://localhost:3000/v1/chat/completions

curl -sSN \
  -H 'Content-Type: application/json' \
  -d '{"model":"demo","stream":true}' \
  http://localhost:3000/v1/chat/completions
```

SSE 请求进行期间，页面和 `/metrics` 中的 `sidecar_active_sse_connections` 应为 `1`，结束后回到 `0`。

## Drain

可以在页面点击 `Drain`，或调用控制面：

```bash
INSTANCE_ID=$(curl -s http://localhost:8080/api/v1/instances | sed -n 's/.*"instance_id":"\([^"]*\)".*/\1/p')
curl -X POST "http://localhost:8080/api/v1/instances/${INSTANCE_ID}/drain"
```

进入 drain 后：

1. sidecar 立即对新请求返回 `503`。
2. 已有 HTTP/SSE 继续运行。
3. 活跃连接归零并满足静默窗口后，状态变为 `SAFE`。
4. 实际停止或重启仍由 Compose/CI/CD 执行。

恢复 `RUNNING` 需要重启 sidecar，这是刻意设计，避免误操作重新接流量：

```bash
docker compose restart sidecar
```

## 接入真实业务服务

1. 让业务进程监听 `127.0.0.1:3001`。
2. 让 sidecar 使用 `network_mode: service:<业务 service>`。
3. 只发布共享网络命名空间的 `3000`，不要发布业务 `3001`。
4. 设置 `SERVICE_NAME`、`INSTANCE_ID`、`SERVICE_VERSION` 和 `MONITOR_URL`。
5. 根据真实模型首字节和流空闲分布调整超时。

关键 sidecar 配置：

| 变量 | 默认值 | 说明 |
|---|---:|---|
| `LISTEN_ADDR` | `0.0.0.0:3000` | 业务入口 |
| `ADMIN_ADDR` | `0.0.0.0:9090` | 指标与管理端口 |
| `UPSTREAM_ADDR` | `127.0.0.1:3001` | 固定上游，不能由请求指定 |
| `MAX_ACTIVE_REQUESTS` | `10000` | 容量保护 |
| `UPSTREAM_READ_TIMEOUT_SECONDS` | `300` | 上游连续无数据超时 |
| `DRAIN_QUIET_WINDOW_SECONDS` | `30` | 归零后的静默窗口 |
| `WORKERS` | `1` | 每个 Pingora service 的线程数 |

## 开发测试

```bash
make test
docker compose config
docker compose build
make smoke
```

本机编译 Pingora 需要 CMake；Dockerfile 已安装所需构建工具。

## 安全边界

- 不挂载 Docker socket。
- sidecar 只能访问静态配置的 localhost upstream，避免 SSRF。
- 不记录 Authorization、请求体或 SSE 内容。
- `/drain` 当前依赖 Docker network 隔离；跨主机或对外暴露时应增加 mTLS 或签名认证。
- Prometheus labels 不包含请求 ID、用户 ID或任意 URL。
