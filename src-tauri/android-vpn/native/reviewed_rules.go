package main

// #include "bridge.h"
import "C"

import (
	"encoding/json"
	"strings"

	M "github.com/metacubex/mihomo/constant"
	P "github.com/metacubex/mihomo/constant/provider"
	"github.com/metacubex/mihomo/rules"
	"github.com/metacubex/mihomo/tunnel"
)

var baseRules []M.Rule
var subRules map[string][]M.Rule
var ruleProviders map[string]P.RuleProvider

//export jingReplaceReviewedRules
func jingReplaceReviewedRules(raw *C.char, size C.int) C.int {
	mu.Lock()
	defer mu.Unlock()
	if tun == nil || size < 1 || size > 65536 {
		return 1
	}
	var lines []string
	if json.Unmarshal([]byte(C.GoStringN(raw, size)), &lines) != nil || len(lines) > 128 {
		return 1
	}
	proxies := tunnel.Proxies()
	prefix := make([]M.Rule, 0, len(lines)+len(baseRules))
	for _, line := range lines {
		parts := strings.Split(line, ",")
		if len(parts) != 3 || proxies[parts[2]] == nil {
			return 1
		}
		switch parts[0] {
		case "DOMAIN", "DOMAIN-SUFFIX", "IP-CIDR", "IP-CIDR6", "DST-PORT":
		default:
			return 1
		}
		candidate, err := rules.ParseRule(parts[0], parts[1], parts[2], nil, subRules)
		if err != nil {
			return 1
		}
		prefix = append(prefix, candidate)
	}
	// Keep the existing TUN, nodes, DNS resolver and provider handles.
	tunnel.UpdateRules(append(prefix, baseRules...), subRules, ruleProviders)
	return 0
}
