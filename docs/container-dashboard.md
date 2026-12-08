# Admin container service

`glitch-host` is a separate Linux binary for the Containers, Logs and Terminal pages. Run it on the Docker host. The dashboard reverse proxy authenticates the pages and API, then sends a shared secret to the loopback API. A separate local HAProxy listener enforces the Docker method and path allowlist.

```text
Admin browser ── HTTPS + password ── nginx
                                     ├─ dashboard bundle
                                     └─ loopback + secret ── glitch-host
                                                              │
                                              group-only Unix socket
                                                              │
                                                   HAProxy ── Docker
```

## API

All requests use GET and return `Cache-Control: no-store`. Invalid proxy credentials return 401. Wrong Host, a supplied foreign Origin, or cross-origin Fetch Metadata returns 403. Clients without Origin or Fetch Metadata still require the proxy secret.

| Route | Response |
| --- | --- |
| `/api/system/containers` | Array of running and stopped containers with name, image, state, creation time as Unix seconds and ports. `since`, `restarts`, `cpu`, and `memory` are null pending dedicated data sources. |
| `/api/system/logs` | JSON page with timestamped string `lines`, a string `cursor`, `truncated`, and `status`. |
| `/api/system/logs?…&follow=1` | One bounded Server-Sent Events window. Its `end` event contains the JSON page. The dashboard reconnects automatically. |
| `/api/system/terminal` | `{configured, url}`. The operator supplies a separately authenticated HTTPS ttyd URL on another hostname. |

The logs endpoint requires `source=container:<name>`. It resolves the exact name against a fresh inventory and requests logs by immutable container ID. `since` accepts Unix seconds and the dashboard presets `15m`, `1h`, `24h`, and `7d`. The default lookback is one hour and the ceiling is seven days. The optional cursor resumes within that range. An expired cursor is clamped to the selected range and marks the result truncated. `until` applies to snapshots and defaults to the current time. Search supports up to 256 characters and runs only on redacted text.

The initial snapshot asks Docker for a tail with one extra context record. When Docker's tail or the byte ceiling limits the view, the page reports truncation. Append requests read from the previous checkpoint and count records sharing its nanosecond timestamp. Every capped page retains the last consumed checkpoint. A `more` status signals unread records and a `limit` status signals the cap prevented progress. A quiet window completes at its upper time boundary. This avoids holding open a Docker follow connection during idle periods.

Log reads allow up to 500 records and 256 KiB incoming. Records over 8 KiB are masked if they fit within the request budget. The service accepts Docker multiplexed stdout/stderr. Raw TTY logs and unsupported drivers return an upstream error. Up to two follow requests may run concurrently. The listener accepts at most sixteen simultaneous connections and caps request headers at 8 KiB with a three-second deadline and responses with a two-second write deadline. Local connections can still exhaust the admission slots during the header window, so keep the bind on loopback and protect local access according to the host's trust model.

The service masks whole lines matching credential patterns and URLs before search or serialization. It also masks ambiguous continuation lines, possible PEM body lines at a tail boundary, and split records, while stripping standard ANSI colour codes from ordinary text. Pattern-based redaction has gaps for unlabeled or application-specific secrets. Restrict access to operators cleared to read the underlying container logs, and configure applications to omit secrets and private message bodies at the source. The service keeps temporary request buffers in memory and writes no log bodies to disk. Disable reverse-proxy access logging for this API, since URLs may contain private search terms.

## Service account and environment

Build with `cargo build --locked --release -p glitch-host`. Install the binary as root-owned `/usr/local/bin/glitch-host`. Create a dedicated `glitch-host` system account and group. Give this account access to the HAProxy frontend socket only. Keep it outside Docker and journal groups.

Create a root-owned regular file at `/etc/glitch-host.env` with mode 0600. Set the following values. Generate a unique 32-byte random hexadecimal secret and configure the identical value in the restricted nginx include.

```ini
GLITCH_HOST_BIND=127.0.0.1:38740
GLITCH_HOST_ORIGIN=https://admin.example.net
GLITCH_HOST_DOCKER_PROXY=/run/glitch-docker/api.sock
GLITCH_HOST_SECRET=<64 hexadecimal characters>
# Optional. Omit the line to disable the terminal link.
GLITCH_HOST_TERMINAL=https://terminal.example.net/
```

Example systemd unit:

```ini
[Unit]
Description=Glitch read-only container API
After=haproxy.service
Requires=haproxy.service

[Service]
User=glitch-host
Group=glitch-host
EnvironmentFile=/etc/glitch-host.env
ExecStart=/usr/local/bin/glitch-host
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
InaccessiblePaths=-/run/docker.sock
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
CapabilityBoundingSet=
LimitCORE=0
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

## Docker socket proxy

Use a maintained HAProxy release with the following dedicated frontend and backend. Create `/run/glitch-docker` at boot (for example via systemd-tmpfiles) as `root:glitch-host` mode 0750. HAProxy must own the socket lifecycle and have access to Docker's raw socket. Adjust the HAProxy service's group or runtime directory permissions for your distribution. If it uses a chroot, make the Docker socket reachable at the backend path inside the jail and validate from that service's namespace. The Rust service only reads through the group-restricted frontend. Preserve the method and path allowlist even when sharing an existing HAProxy instance.

```haproxy
frontend glitch_docker_read
    mode http
    bind /run/glitch-docker/api.sock mode 660 user root group glitch-host
    timeout client 15s
    timeout http-request 3s
    http-request deny unless { method GET }
    http-request deny if { req.hdr(upgrade) -m found }
    http-request deny if { req.hdr(transfer-encoding) -m found }
    http-request deny if { req.hdr(content-length) -m found } !{ req.hdr(content-length) -m str 0 }
    acl container_list path -m str /v1.44/containers/json
    acl container_logs path_reg ^/v1[.]44/containers/[0-9a-f]{64}/logs$
    acl list_query query -m str all=1
    acl logs_query query -m reg ^stdout=true&stderr=true&timestamps=true&tail=(all|[1-9][0-9]{0,2})&since=[0-9]{1,20}[.][0-9]{9}&until=[0-9]{1,20}[.][0-9]{9}&follow=false$
    http-request deny unless container_list list_query or container_logs logs_query
    default_backend glitch_docker_daemon

backend glitch_docker_daemon
    mode http
    timeout connect 2s
    timeout server 15s
    server docker unix@/run/docker.sock
```

Docker API v1.44 supplies the versioned container list and multiplexed log response. [Docker Engine API v1.44](https://docs.docker.com/reference/api/engine/version/v1.44/)

## HTTPS reverse proxy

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
    proxy_read_timeout 16s;
    proxy_pass http://127.0.0.1:38740;
}

# In a server with root set to the built dashboard:
location = /system {
    try_files /index.html =404;
}
location ^~ /system/ {
    try_files /index.html =404;
}
```

Put only the following directive in the root-owned, mode-0600 nginx include. nginx overwrites any caller-supplied header of this name.

```nginx
proxy_set_header X-Glitch-Host-Secret "<same 64 hexadecimal characters>";
```

Before exposing the admin site, validate the HAProxy and nginx configuration, verify a direct headerless request gets 401, verify the HTTPS API requires a password, and verify an authenticated request with a foreign Origin gets 403. Check list and log follow on a known non-TTY container. Confirm the Docker proxy rejects Docker methods other than GET and paths outside its allowlist. Roll back by removing the nginx API location and stopping the service and its dedicated socket proxy.
