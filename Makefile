.PHONY: fmt test build up down smoke

fmt:
	cd sidecar && cargo fmt --all
	cd monitor && gofmt -w cmd/monitor/main.go internal/registry/*.go
	cd example-app && gofmt -w main.go

test:
	cd sidecar && cargo test
	cd monitor && go test ./...
	cd example-app && go test ./...

build:
	docker compose build

up:
	docker compose up -d --build

down:
	docker compose down --remove-orphans

smoke:
	curl -fsS http://localhost:8080/healthz
	curl -fsS -H 'Content-Type: application/json' -d '{"model":"demo","stream":false}' http://localhost:3000/v1/chat/completions
	curl -fsSN -H 'Content-Type: application/json' -d '{"model":"demo","stream":true}' http://localhost:3000/v1/chat/completions

