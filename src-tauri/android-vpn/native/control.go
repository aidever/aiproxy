package main

// #include "bridge.h"
import "C"

import (
	"encoding/json"
	"sort"

	"github.com/metacubex/mihomo/adapter/outboundgroup"
	M "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/tunnel"
)

type liveRule struct {
	Type    string `json:"type"`
	Payload string `json:"payload"`
	Proxy   string `json:"proxy"`
	Size    int    `json:"size"`
}

type liveGroup struct {
	Name       string   `json:"name"`
	Type       string   `json:"type"`
	Now        string   `json:"now"`
	Selectable bool     `json:"selectable"`
	Members    []string `json:"members"`
}

//export jingSnapshot
func jingSnapshot(kind C.int) *C.char {
	mu.Lock()
	defer mu.Unlock()
	if tun == nil {
		return nil
	}
	var data any
	switch kind {
	case 1:
		rules := tunnel.Rules()
		if len(rules) > 50000 {
			return nil
		}
		entries := make([]liveRule, 0, len(rules))
		for _, rule := range rules {
			typ := rule.RuleType()
			size := -1
			if group, ok := rule.(M.RuleGroup); ok && (typ == M.GEOIP || typ == M.GEOSITE) {
				size = group.GetRecodeSize()
			}
			entries = append(entries, liveRule{Type: typ.String(), Payload: rule.Payload(), Proxy: rule.Adapter(), Size: size})
		}
		data = map[string]any{"rules": entries}
	case 2:
		proxies := tunnel.Proxies()
		groups := make([]liveGroup, 0)
		for _, proxy := range proxies {
			adapter, ok := proxy.Adapter().(outboundgroup.ProxyGroup)
			if !ok {
				continue
			}
			_, selectable := adapter.(outboundgroup.SelectAble)
			entries := adapter.Proxies()
			members := make([]string, 0, len(entries))
			for _, entry := range entries {
				members = append(members, entry.Name())
			}
			groups = append(groups, liveGroup{Name: proxy.Name(), Type: proxy.Type().String(), Now: adapter.Now(), Selectable: selectable, Members: members})
		}
		sort.Slice(groups, func(i, j int) bool { return groups[i].Name < groups[j].Name })
		data = map[string]any{"groups": groups}
	default:
		return nil
	}
	buf, err := json.Marshal(data)
	if err != nil || len(buf) > 4*1024*1024 {
		return nil
	}
	return C.CString(string(buf))
}

//export jingSelect
func jingSelect(raw *C.char, n C.int) C.int {
	mu.Lock()
	defer mu.Unlock()
	if tun == nil || n < 1 || n > 8192 {
		return 1
	}
	var request struct {
		Group  string `json:"group"`
		Member string `json:"member"`
	}
	if json.Unmarshal([]byte(C.GoStringN(raw, n)), &request) != nil {
		return 1
	}
	proxy := tunnel.Proxies()[request.Group]
	if proxy == nil {
		return 1
	}
	selector, ok := proxy.Adapter().(outboundgroup.SelectAble)
	if !ok || selector.Set(request.Member) != nil {
		return 1
	}
	return 0
}
