# Admin container service

`glitch-host` and its HAProxy Docker gateway run as separate Linux containers. The dashboard HTTPS reverse proxy authenticates the pages and API, then sends a shared secret to the inventory container on a private bridge. HAProxy exposes a group-restricted Unix socket through a shared volume. Only HAProxy receives the Docker daemon socket.

```text
Admin browser ── HTTPS + password ── gateway
                                      ├─ dashboard bundle
                                      └─ private network + secret ── glitch-host
                                                                       │
                                                     group-only shared Unix socket
                                                                       │
                                                            HAProxy ── Docker
```

## Images and Compose interface

The unified Compose project is tracked in #541. Build both images with the repository root as the build context. These image definitions do not configure or publish host ports.

| Component | Dockerfile | Container user | Interface |
| --- | --- | --- | --- |
| Inventory | `deploy/container-inventory.Dockerfile` | `10001:10001` | HTTP on private port 38740 |
| Docker gateway | `deploy/container-socket-proxy.Dockerfile` | `10002:10001` | `/run/glitch-docker/api.sock` only |

Use a private bridge shared by the HTTPS gateway and inventory container. Set `GLITCH_HOST_BIND=0.0.0.0:38740` and use the DNS alias `glitch-host`. Keep the port unpublished and omit host networking. Run both images with a read-only root filesystem, all capabilities dropped, no-new-privileges, and resource limits. The Docker gateway can run with networking disabled. Both images include liveness probes. The inventory probe verifies that a local request without the shared header returns 401.

Mount a named volume at `/run/glitch-docker` in both containers, writable in the Docker gateway and read-only in the inventory container. The image directories use owner `10002:10001` and mode `0750` for Docker’s volume initialization. The socket uses `0660`. Preserve the ownership and mode if provisioning the volume separately. Mount the host Docker socket only into the Docker gateway at `/run/docker.sock` and grant that container the host socket’s numeric group using `group_add`. Mounting the daemon socket read-only does not restrict HTTP methods. The HAProxy configuration enforces exactly two GET paths and the expected query shape. A compromise of the Docker gateway process could still reach the raw daemon socket. The inventory container shares only the constrained socket.

Pass the following values to the inventory container through a restricted Compose environment file with mode 0600. Set the same random 32-byte hexadecimal secret in the authenticated gateway, outside the image and repository.

```ini
GLITCH_HOST_BIND=0.0.0.0:38740
GLITCH_HOST_ORIGIN=https://admin.example.net
GLITCH_HOST_DOCKER_PROXY=/run/glitch-docker/api.sock
GLITCH_HOST_SECRET=<64 hexadecimal characters>
# Optional. Omit the line to disable the terminal link.
GLITCH_HOST_TERMINAL=https://terminal.example.net/
```

## API

All requests use GET and return `Cache-Control: no-store`. Invalid proxy credentials return 401. Wrong Host, a supplied foreign Origin, or cross-origin Fetch Metadata returns 403. Clients without Origin or Fetch Metadata still require the proxy secret.

| Route | Response |
| --- | --- |
| `/api/system/containers` | Array of running and stopped containers with name, image, state, creation time as Unix seconds and ports. `since`, `restarts`, `cpu`, and `memory` are null pending dedicated data sources. |
| `/api/system/logs` | JSON page with timestamped string `lines`, a string `cursor`, `truncated`, `context_limited`, and `status`. |
| `/api/system/logs?…&follow=1` | One bounded Server-Sent Events window. Its `end` event contains the JSON page. The dashboard reconnects automatically. |
| `/api/system/terminal` | `{configured, url}`. The operator supplies the separately authenticated HTTPS origin of the [container terminal](../deploy/terminal/README.md) on another hostname. The URL must carry no credentials, query or fragment. |

The logs endpoint requires `source=container:<name>`. It resolves the exact name against a fresh inventory and requests logs by immutable container ID. `since` accepts Unix seconds and the dashboard presets `15m`, `1h`, `24h`, and `7d`. The default lookback is one hour and the ceiling is seven days. The optional cursor resumes within that range. An expired cursor is clamped and marks the result truncated. `until` applies to snapshots and defaults to the current time. Search supports up to 256 characters and runs only on redacted text.

Message bodies are withheld by default. Exact, recognized operational messages select fixed summaries such as `[ready]` or `[shutdown complete]`. Everything else appears as `[redacted]`, including free-form diagnostics. The search applies to those fixed summaries, never to the original message body. Each line retains its timestamp and stdout/stderr label.

Before a page, a separate Docker read looks back up to five minutes for prompt, PEM, and split-record boundaries. This read has its own one-second timeout and 512 KiB ceiling. Its records never reach the client, the search, or the page byte budget. Prompt protection persists across intervening lines and both output streams for the bounded read. The fixed-summary policy applies even when older context is absent. A context read that hits its cap, contains malformed records, or fails is marked with `context_limited`. The follow checkpoint tracks page records only. Out-of-order records make the page visibly truncated and invalid UTF-8 bodies are masked.

Log reads allow up to 500 records and 256 KiB incoming. Records over 8 KiB are masked if they fit within the request budget. A capped page resumes at the last consumed checkpoint, with `more` when records remain and `limit` when progress is blocked. The service accepts Docker multiplexed stdout/stderr. Raw TTY logs and unsupported drivers return an upstream error. Up to two follow requests may run concurrently. The listener accepts at most sixteen simultaneous connections and caps request headers at 8 KiB with a three-second deadline and responses with a two-second write deadline. Other containers on the same bridge can still occupy admission slots during the bounded header window.

Restrict access to operators cleared to read the underlying container logs, and configure applications to omit secrets and private message bodies at the source. The service keeps temporary request buffers in memory and writes no log bodies to disk. Disable reverse-proxy access logging for this API, since URLs may contain private search terms.

## HTTPS gateway

Use a dedicated admin virtual host. Place HTTP basic auth at server scope so the dashboard pages and API use the same credentials. Reject unmatched hosts in the default server. Configure TLS and restrict access to the intended operator network.

```nginx
# Inside the TLS server for admin.example.net
auth_basic "Glitch admin";
auth_basic_user_file /etc/nginx/glitch-admin.htpasswd;

location ^~ /api/system/ {
    access_log off;
    proxy_http_version 1.1;
    proxy_set_header Host admin.example.net;
    proxy_set_header Authorization "";
    proxy_set_header Connection close;
    proxy_pass_request_body off;
    proxy_set_header Content-Length "";
    include /etc/nginx/glitch-host-secret.conf;
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 10s;
    proxy_pass http://glitch-host:38740;
}

# In a server with root set to the built dashboard:
location = /containers {
    try_files /index.html =404;
}
location ^~ /containers/ {
    try_files /index.html =404;
}
location = /system {
    try_files /index.html =404;
}
location ^~ /system/ {
    try_files /index.html =404;
}
```

The root-owned, mode-0600 include sets `proxy_set_header X-Glitch-Host-Secret "<same 64 hexadecimal characters>";`. nginx overwrites a caller-supplied header of this name.

Before exposing the admin site, validate the deployed gateway configuration, check an unauthenticated direct request for 401 and an authenticated request with a foreign Origin for 403, then exercise list and follow on a known non-TTY container. Confirm the Docker gateway denies methods other than GET and paths outside its allowlist. Roll back by removing the API location and stopping these two containers.
