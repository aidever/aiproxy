package main

import "fmt"

func inlineProviders(kind string, raw any) (map[string]any, error) {
	providers, ok := raw.(map[string]any)
	if !ok || len(providers) > 64 {
		return nil, fmt.Errorf("invalid %s mapping", kind)
	}
	normalized := make(map[string]any, len(providers))
	for name, rawProvider := range providers {
		provider, ok := rawProvider.(map[string]any)
		if !ok || provider["type"] != "inline" {
			return nil, fmt.Errorf("%s must use inline providers on Android", kind)
		}
		if _, exists := provider["url"]; exists {
			return nil, fmt.Errorf("%s inline providers cannot specify URLs", kind)
		}
		if _, exists := provider["path"]; exists {
			return nil, fmt.Errorf("%s inline providers cannot specify file paths", kind)
		}
		payload, ok := provider["payload"].([]any)
		if !ok || len(payload) == 0 || len(payload) > 50000 {
			return nil, fmt.Errorf("%s must include a bounded inline payload", kind)
		}
		result := map[string]any{"type": "inline", "payload": payload}
		if kind == "rule-providers" {
			switch provider["behavior"] {
			case "domain", "ipcidr", "classical":
				result["behavior"] = provider["behavior"]
			default:
				return nil, fmt.Errorf("invalid inline rule provider behavior")
			}
			for _, rule := range payload {
				if _, ok := rule.(string); !ok {
					return nil, fmt.Errorf("invalid inline rule provider entry")
				}
			}
		} else {
			for _, proxy := range payload {
				if _, ok := proxy.(map[string]any); !ok {
					return nil, fmt.Errorf("invalid inline proxy provider entry")
				}
			}
		}
		normalized[name] = result
	}
	return normalized, nil
}
