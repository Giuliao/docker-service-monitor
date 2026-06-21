FROM golang:1.22-bookworm AS builder
WORKDIR /src
COPY go.mod main.go ./
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /out/example-app .

FROM scratch
COPY --from=builder /out/example-app /usr/local/bin/example-app
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/example-app"]
