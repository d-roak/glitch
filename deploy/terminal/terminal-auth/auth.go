package terminalauth

import (
	"encoding/json"
	"net"
	"net/http"
	"net/netip"
	"sync"
	"time"

	"github.com/caddyserver/caddy/v2"
	"github.com/caddyserver/caddy/v2/caddyconfig/httpcaddyfile"
	"github.com/caddyserver/caddy/v2/modules/caddyhttp"
	"github.com/caddyserver/caddy/v2/modules/caddyhttp/caddyauth"
)

const (
	attemptLimit        = 5
	attemptWindow       = 30 * time.Second
	maxSources          = 4096
	maxConcurrentChecks = 16
)

func init() {
	caddy.RegisterModule(&terminalAuth{})
	httpcaddyfile.RegisterHandlerDirective("terminal_auth", parse)
}

type attempts struct {
	failures int
	pending  int
	expires  time.Time
}

type terminalAuth struct {
	Auth caddyauth.Authentication `json:"auth"`

	mu      sync.Mutex
	sources map[netip.Addr]*attempts
	pending int
	sweepAt time.Time
}

func (*terminalAuth) CaddyModule() caddy.ModuleInfo {
	return caddy.ModuleInfo{
		ID:  "http.handlers.terminal_auth",
		New: func() caddy.Module { return new(terminalAuth) },
	}
}

func parse(h httpcaddyfile.Helper) (caddyhttp.MiddlewareHandler, error) {
	var hash string
	if !h.Next() || !h.AllArgs(&hash) || h.NextBlock(0) {
		return nil, h.ArgErr()
	}
	basic, err := json.Marshal(caddyauth.HTTPBasicAuth{
		AccountList: []caddyauth.Account{{Username: "operator", Password: hash}},
		HashCache:   &caddyauth.Cache{},
	})
	if err != nil {
		return nil, err
	}
	return &terminalAuth{Auth: caddyauth.Authentication{
		ProvidersRaw: caddy.ModuleMap{"http_basic": basic},
	}}, nil
}

func (a *terminalAuth) Provision(ctx caddy.Context) error {
	a.sources = make(map[netip.Addr]*attempts)
	return a.Auth.Provision(ctx)
}

func (a *terminalAuth) reserve(source netip.Addr, now time.Time) bool {
	a.mu.Lock()
	defer a.mu.Unlock()

	if a.pending >= maxConcurrentChecks {
		return false
	}
	if !now.Before(a.sweepAt) {
		for ip, entry := range a.sources {
			if entry.pending == 0 && !now.Before(entry.expires) {
				delete(a.sources, ip)
			}
		}
		a.sweepAt = now.Add(attemptWindow)
	}

	entry := a.sources[source]
	if entry == nil {
		if len(a.sources) >= maxSources {
			return false
		}
		entry = new(attempts)
		a.sources[source] = entry
	}
	if !now.Before(entry.expires) {
		entry.failures = 0
	}
	if entry.failures+entry.pending >= attemptLimit {
		return false
	}
	entry.pending++
	a.pending++
	return true
}

func (a *terminalAuth) finish(source netip.Addr, failed bool, now time.Time) {
	a.mu.Lock()
	defer a.mu.Unlock()

	entry := a.sources[source]
	entry.pending--
	a.pending--
	if failed {
		if !now.Before(entry.expires) {
			entry.failures = 0
			entry.expires = now.Add(attemptWindow)
		}
		entry.failures++
	}
	if entry.pending == 0 && (entry.failures == 0 || !now.Before(entry.expires)) {
		delete(a.sources, source)
	}
}

func (a *terminalAuth) ServeHTTP(w http.ResponseWriter, r *http.Request, next caddyhttp.Handler) error {
	if _, _, ok := r.BasicAuth(); !ok {
		return a.Auth.ServeHTTP(w, r, next)
	}

	host, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		return caddyhttp.Error(http.StatusBadRequest, err)
	}
	ip, err := netip.ParseAddr(host)
	if err != nil {
		return caddyhttp.Error(http.StatusBadRequest, err)
	}
	ip = ip.Unmap()
	if !a.reserve(ip, time.Now()) {
		w.Header().Set("Retry-After", "30")
		http.Error(w, http.StatusText(http.StatusTooManyRequests), http.StatusTooManyRequests)
		return nil
	}

	err = a.Auth.ServeHTTP(w, r, caddyhttp.HandlerFunc(func(http.ResponseWriter, *http.Request) error {
		return nil
	}))
	a.finish(ip, err != nil, time.Now())
	if err != nil {
		return err
	}
	return next.ServeHTTP(w, r)
}
