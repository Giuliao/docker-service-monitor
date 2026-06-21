package registry

import (
	"testing"
	"time"
)

func TestLeaseExpires(t *testing.T) {
	now := time.Unix(100, 0)
	r := New(15 * time.Second)
	r.Upsert(Registration{InstanceID: "one", ServiceName: "chat", MetricsPort: 9090}, "10.0.0.2", now)

	if got := len(r.List(now.Add(14 * time.Second))); got != 1 {
		t.Fatalf("expected active lease, got %d instances", got)
	}
	if got := r.RemoveExpired(now.Add(15 * time.Second)); got != 1 {
		t.Fatalf("expected one removed lease, got %d", got)
	}
}

func TestUpsertRefreshesLeaseAndMetrics(t *testing.T) {
	now := time.Unix(100, 0)
	r := New(15 * time.Second)
	r.Upsert(Registration{InstanceID: "one", ActiveSSE: 1}, "10.0.0.2", now)
	r.Upsert(Registration{InstanceID: "one", ActiveSSE: 3}, "10.0.0.2", now.Add(5*time.Second))

	instance, ok := r.Get("one", now.Add(16*time.Second))
	if !ok || instance.ActiveSSE != 3 {
		t.Fatalf("expected refreshed instance, got %#v, %v", instance, ok)
	}
}
