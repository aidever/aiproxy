package main

import (
	"reflect"
	"testing"
)

func TestInlineProviderCannotEnableRemoteOrDiskEffects(t *testing.T) {
	rule := map[string]any{"type": "inline", "behavior": "domain", "payload": []any{"example.test"}}
	got, err := inlineProviders("rule-providers", map[string]any{"fixture": rule})
	if err != nil || !reflect.DeepEqual(got["fixture"], rule) {
		t.Fatalf("valid offline provider did not round-trip: %#v, %v", got, err)
	}
	for _, bad := range []map[string]any{
		{"type": "http", "url": "https://example.test/rules"},
		{"type": "file", "path": "elsewhere.yaml"},
		{"type": "inline", "path": "elsewhere.yaml", "payload": []any{"example.test"}},
		{"type": "inline", "url": "https://example.test/rules", "payload": []any{"example.test"}},
	} {
		if _, err := inlineProviders("rule-providers", map[string]any{"fixture": bad}); err == nil {
			t.Fatalf("unsafe provider was accepted: %#v", bad)
		}
	}
	got, err = inlineProviders("proxy-providers", map[string]any{
		"fixture": map[string]any{"type": "inline", "health-check": map[string]any{"enable": true},
			"payload": []any{map[string]any{"type": "direct", "name": "A"}}},
	})
	if err != nil {
		t.Fatal(err)
	}
	if _, exists := got["fixture"].(map[string]any)["health-check"]; exists {
		t.Fatal("offline provider must not retain scheduled health checks")
	}
}
