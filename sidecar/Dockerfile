FROM rust:1.85-bookworm AS builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake clang \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock* rust-toolchain.toml ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
COPY --from=builder /src/target/release/service-monitor-sidecar /usr/local/bin/service-monitor-sidecar
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/service-monitor-sidecar"]
