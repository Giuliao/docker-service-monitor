package registry

import (
	"sort"
	"sync"
	"time"
)

type Registration struct {
	InstanceID    string `json:"instance_id"`
	ServiceName   string `json:"service_name"`
	Environment   string `json:"environment"`
	Version       string `json:"version"`
	MetricsPort   int    `json:"metrics_port"`
	ActiveHTTP    uint64 `json:"active_http"`
	ActiveSSE     uint64 `json:"active_sse"`
	DrainState    string `json:"drain_state"`
	StartedAt     uint64 `json:"started_at"`
	LastRequestAt uint64 `json:"last_request_at"`
}

type Instance struct {
	Registration
	Address   string    `json:"address"`
	AdminAddr string    `json:"admin_addr"`
	LastSeen  time.Time `json:"last_seen"`
	ExpiresAt time.Time `json:"expires_at"`
}

type Registry struct {
	mu      sync.RWMutex
	items   map[string]Instance
	ttl     time.Duration
	version uint64
}

func New(ttl time.Duration) *Registry {
	return &Registry{items: make(map[string]Instance), ttl: ttl}
}

func (r *Registry) Upsert(reg Registration, remoteHost string, now time.Time) Instance {
	r.mu.Lock()
	defer r.mu.Unlock()

	instance := Instance{
		Registration: reg,
		Address:      remoteHost,
		AdminAddr:    joinHostPort(remoteHost, reg.MetricsPort),
		LastSeen:     now.UTC(),
		ExpiresAt:    now.Add(r.ttl).UTC(),
	}
	r.items[reg.InstanceID] = instance
	r.version++
	return instance
}

func (r *Registry) List(now time.Time) []Instance {
	r.mu.RLock()
	defer r.mu.RUnlock()

	instances := make([]Instance, 0, len(r.items))
	for _, instance := range r.items {
		if now.Before(instance.ExpiresAt) {
			instances = append(instances, instance)
		}
	}
	sort.Slice(instances, func(i, j int) bool {
		if instances[i].ServiceName == instances[j].ServiceName {
			return instances[i].InstanceID < instances[j].InstanceID
		}
		return instances[i].ServiceName < instances[j].ServiceName
	})
	return instances
}

func (r *Registry) Get(id string, now time.Time) (Instance, bool) {
	r.mu.RLock()
	defer r.mu.RUnlock()
	instance, ok := r.items[id]
	return instance, ok && now.Before(instance.ExpiresAt)
}

func (r *Registry) RemoveExpired(now time.Time) int {
	r.mu.Lock()
	defer r.mu.Unlock()
	removed := 0
	for id, instance := range r.items {
		if !now.Before(instance.ExpiresAt) {
			delete(r.items, id)
			removed++
		}
	}
	if removed > 0 {
		r.version++
	}
	return removed
}

func (r *Registry) Version() uint64 {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.version
}

func joinHostPort(host string, port int) string {
	if port <= 0 {
		port = 9090
	}
	if len(host) > 0 && host[0] == '[' {
		return host + ":" + itoa(port)
	}
	for _, ch := range host {
		if ch == ':' {
			return "[" + host + "]:" + itoa(port)
		}
	}
	return host + ":" + itoa(port)
}

func itoa(value int) string {
	if value == 0 {
		return "0"
	}
	buf := [20]byte{}
	i := len(buf)
	for value > 0 {
		i--
		buf[i] = byte('0' + value%10)
		value /= 10
	}
	return string(buf[i:])
}
