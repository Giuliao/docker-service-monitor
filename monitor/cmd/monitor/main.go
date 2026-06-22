package main

import (
	"context"
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"strconv"
	"syscall"
	"time"

	"github.com/example/docker-service-monitor/monitor/internal/registry"
)

//go:embed web/*
var webFiles embed.FS

type server struct {
	registry *registry.Registry
	client   *http.Client
}

type targetGroup struct {
	Targets []string          `json:"targets"`
	Labels  map[string]string `json:"labels"`
}

func main() {
	listenAddr := env("LISTEN_ADDR", ":8080")
	ttl := durationEnv("LEASE_TTL", 15*time.Second)
	s := &server{
		registry: registry.New(ttl),
		client:   &http.Client{Timeout: 3 * time.Second},
	}

	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte("ok\n"))
	})
	mux.HandleFunc("POST /api/v1/instances/register", s.register)
	mux.HandleFunc("GET /api/v1/instances", s.instances)
	mux.HandleFunc("POST /api/v1/instances/{id}/drain", s.drain)
	mux.HandleFunc("GET /api/v1/events", s.events)
	mux.HandleFunc("GET /prometheus/http-sd", s.httpSD)

	webRoot, err := fs.Sub(webFiles, "web")
	if err != nil {
		log.Fatal(err)
	}
	mux.Handle("/", http.FileServer(http.FS(webRoot)))

	httpServer := &http.Server{
		Addr:              listenAddr,
		Handler:           logging(mux),
		ReadHeaderTimeout: 5 * time.Second,
		IdleTimeout:       60 * time.Second,
	}

	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stop()
	go s.reap(ctx)
	go func() {
		log.Printf("monitor listening on %s", listenAddr)
		if err := httpServer.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
			log.Fatalf("monitor failed: %v", err)
		}
	}()

	<-ctx.Done()
	shutdownCtx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	_ = httpServer.Shutdown(shutdownCtx)
}

func (s *server) register(w http.ResponseWriter, r *http.Request) {
	defer r.Body.Close()
	var registration registry.Registration
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 64<<10))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&registration); err != nil {
		writeError(w, http.StatusBadRequest, "invalid registration: "+err.Error())
		return
	}
	if registration.InstanceID == "" || registration.ServiceName == "" {
		writeError(w, http.StatusBadRequest, "instance_id and service_name are required")
		return
	}
	host, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		writeError(w, http.StatusBadRequest, "invalid remote address")
		return
	}
	instance := s.registry.Upsert(registration, host, time.Now())
	writeJSON(w, http.StatusOK, instance)
}

func (s *server) instances(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"instances": s.registry.List(time.Now()),
		"version":   s.registry.Version(),
	})
}

func (s *server) httpSD(w http.ResponseWriter, _ *http.Request) {
	instances := s.registry.List(time.Now())
	groups := make([]targetGroup, 0, len(instances))
	for _, instance := range instances {
		groups = append(groups, targetGroup{
			Targets: []string{instance.AdminAddr},
			Labels: map[string]string{
				"service":     instance.ServiceName,
				"instance_id": instance.InstanceID,
				"environment": instance.Environment,
				"version":     instance.Version,
			},
		})
	}
	writeJSON(w, http.StatusOK, groups)
}

func (s *server) drain(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	instance, ok := s.registry.Get(id, time.Now())
	if !ok {
		writeError(w, http.StatusNotFound, "instance not found")
		return
	}
	request, err := http.NewRequestWithContext(r.Context(), http.MethodPost, "http://"+instance.AdminAddr+"/drain", nil)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err.Error())
		return
	}
	response, err := s.client.Do(request)
	if err != nil {
		writeError(w, http.StatusBadGateway, "sidecar drain failed: "+err.Error())
		return
	}
	defer response.Body.Close()
	if response.StatusCode/100 != 2 {
		writeError(w, http.StatusBadGateway, "sidecar rejected drain")
		return
	}
	// Forward the sidecar's actual state so the UI and any caller see the real
	// drain state instead of an unconditional "DRAINING".
	var sidecarPayload map[string]any
	if err := json.NewDecoder(io.LimitReader(response.Body, 8<<10)).Decode(&sidecarPayload); err != nil || sidecarPayload["state"] == nil {
		sidecarPayload = map[string]any{"state": "DRAINING"}
	}
	writeJSON(w, http.StatusAccepted, sidecarPayload)
}

func (s *server) events(w http.ResponseWriter, r *http.Request) {
	flusher, ok := w.(http.Flusher)
	if !ok {
		writeError(w, http.StatusInternalServerError, "streaming unavailable")
		return
	}
	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	w.Header().Set("Connection", "keep-alive")

	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		payload, _ := json.Marshal(map[string]any{
			"instances": s.registry.List(time.Now()),
			"version":   s.registry.Version(),
		})
		_, _ = fmt.Fprintf(w, "data: %s\n\n", payload)
		flusher.Flush()
		select {
		case <-r.Context().Done():
			return
		case <-ticker.C:
		}
	}
}

func (s *server) reap(ctx context.Context) {
	ticker := time.NewTicker(5 * time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case now := <-ticker.C:
			if removed := s.registry.RemoveExpired(now); removed > 0 {
				log.Printf("removed %d expired instance leases", removed)
			}
		}
	}
}

func writeJSON(w http.ResponseWriter, status int, value any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(value)
}

func writeError(w http.ResponseWriter, status int, message string) {
	writeJSON(w, status, map[string]string{"error": message})
}

func logging(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		started := time.Now()
		next.ServeHTTP(w, r)
		if r.URL.Path != "/api/v1/events" {
			log.Printf("%s %s %s", r.Method, r.URL.Path, time.Since(started).Round(time.Millisecond))
		}
	})
}

func env(name, fallback string) string {
	if value := os.Getenv(name); value != "" {
		return value
	}
	return fallback
}

func durationEnv(name string, fallback time.Duration) time.Duration {
	value := os.Getenv(name)
	if value == "" {
		return fallback
	}
	if parsed, err := time.ParseDuration(value); err == nil {
		return parsed
	}
	if seconds, err := strconv.Atoi(value); err == nil {
		return time.Duration(seconds) * time.Second
	}
	log.Fatalf("invalid %s: %s", name, value)
	return fallback
}
