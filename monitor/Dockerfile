FROM golang:1.22-bookworm AS builder
WORKDIR /src
COPY go.mod ./
COPY cmd ./cmd
COPY internal ./internal
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /out/monitor ./cmd/monitor

FROM scratch
COPY --from=builder /out/monitor /usr/local/bin/monitor
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/monitor"]
