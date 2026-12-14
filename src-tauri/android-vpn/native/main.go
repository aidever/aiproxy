package main

// #include "bridge.h"
import "C"

import (
	"errors"
	"io"
	"net/netip"
	"sync"
	"syscall"

	"github.com/metacubex/mihomo/component/dialer"
	M "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/hub/executor"
	L "github.com/metacubex/mihomo/listener/config"
	"github.com/metacubex/mihomo/listener/sing_tun"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/mihomo/tunnel/statistic"
	"gopkg.in/yaml.v3"
)

// TUN injection follows MetaCubeX/ClashMetaForAndroid (GPL-3.0),
// 7d82b6c core/src/main/golang/native/tun/tun.go.
var mu sync.Mutex
var tun io.Closer

func init() {
	dialer.DefaultSocketHook = func(network, address string, conn syscall.RawConn) error {
		var protected bool
		if err := conn.Control(func(fd uintptr) { protected = C.jing_protect(C.int(fd)) != 0 }); err != nil {
			return err
		}
		if !protected {
			return errors.New("Android refused to protect outbound socket")
		}
		return nil
	}
}

// Top-level allowlist: profile cannot open a controller, outbound management API,
// side listeners, external rule providers, or adjust Android-managed routes.
func profile(raw string) ([]byte, error) {
	var src map[string]any
	if err := yaml.Unmarshal([]byte(raw), &src); err != nil {
		return nil, err
	}
	if len(src) == 0 {
		return nil, errors.New("empty profile")
	}
	dst := map[string]any{
		"mode":              "rule",
		"ipv6":              true,
		"find-process-mode": "off",
		"log-level":         "silent",
		"dns":               map[string]any{"enable": true, "ipv6": true, "nameserver": []string{"1.1.1.1", "9.9.9.9"}},
	}
	for _, k := range []string{"proxies", "proxy-groups", "rules", "hosts", "sub-rules"} {
		if v, ok := src[k]; ok {
			dst[k] = v
		}
	}
	for _, kind := range []string{"proxy-providers", "rule-providers"} {
		if raw, ok := src[kind]; ok {
			providers, err := inlineProviders(kind, raw)
			if err != nil {
				return nil, err
			}
			dst[kind] = providers
		}
	}
	if len(dst) == 5 {
		return nil, errors.New("missing supported profile fields")
	}
	if userDNS, ok := src["dns"].(map[string]any); ok {
		d := dst["dns"].(map[string]any)
		for _, k := range []string{"nameserver", "default-nameserver", "proxy-server-nameserver", "direct-nameserver", "nameserver-policy", "respect-rules", "enhanced-mode", "fake-ip-range", "fake-ip-filter"} {
			if v, ok := userDNS[k]; ok {
				d[k] = v
			}
		}
	}
	return yaml.Marshal(dst)
}

//export jingStart
func jingStart(fd C.int, home, raw *C.char, n C.int) C.int {
	mu.Lock()
	defer mu.Unlock()
	if tun != nil {
		return 1
	}
	b, err := profile(C.GoStringN(raw, n))
	if err != nil {
		return 2
	}
	M.SetHomeDir(C.GoString(home))
	cfg, err := executor.ParseWithBytes(b)
	if err != nil {
		return 2
	}
	executor.ApplyConfig(cfg, true)
	baseRules, subRules, ruleProviders = cfg.Rules, cfg.SubRules, cfg.RuleProviders
	duplicated, err := syscall.Dup(int(fd))
	if err != nil {
		return 3
	}
	syscall.CloseOnExec(duplicated)
	option := L.Tun{
		Enable: true, Device: sing_tun.InterfaceName, Stack: M.TunGvisor,
		DNSHijack: []string{"any:53"}, MTU: 1500, FileDescriptor: duplicated,
		Inet4Address: []netip.Prefix{netip.MustParsePrefix("172.19.0.1/30")},
		Inet6Address: []netip.Prefix{netip.MustParsePrefix("fd26:5a22:b37f::1/126")},
	}
	tun, err = sing_tun.New(option, tunnel.Tunnel)
	if err != nil {
		return 3
	}
	return 0
}

//export jingStop
func jingStop() {
	mu.Lock()
	defer mu.Unlock()
	if tun != nil {
		_ = tun.Close()
		tun = nil
	}
	baseRules, subRules, ruleProviders = nil, nil, nil
	statistic.DefaultManager.Range(func(c statistic.Tracker) bool { _ = c.Close(); return true })
}

func main() {}
