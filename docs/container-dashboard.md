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

All requests use GET and return `Cache-Control: no-store`. Missing or invalid proxy credentials return 401. Wrong Host or a supplied foreign Origin returns 403. The same-origin GET requests some browsers send without an Origin header are accepted after proxy authentication.

| Route | Response |
| --- | --- |
| `/api/system/containers` | Array of running and stopped containers with name, image, state, available health status, creation time as Unix seconds and ports. `since`, `restarts`, `cpu`, and `memory` are null pending dedicated data sources. |
| `/api/system/logs` | JSON object with timestamped `lines` as strings, `truncated`, and a Unix-second string `cursor`. |
| `/api/system/logs?…&follow=1` | Server-sent events. Each event contains a JSON page with string `lines` and a string `cursor`. The final `end` event has empty lines and a `status` of `complete`, `limit`, or `unavailable`. |
| `/api/system/terminal` | `{configured, url}`. The operator supplies a separately authenticated HTTPS ttyd URL on another hostname. |

The logs endpoint requires `source=container:<name>`. It resolves the exact name against a fresh inventory and requests logs by the daemon's immutable container ID. `since` accepts Unix seconds and the dashboard presets `15m`, `1h`, `24h`, and `7d`. The default lookback is one hour and the ceiling is seven days. The optional Unix-second `cursor` takes precedence within the selected range. Unix-second `until` applies to snapshots and defaults to the current second. The snapshot cursor marks its upper time boundary, even when the tail window omits older lines. During follow the cursor advances at clean EOF. If paused before that or stopped by a cap, resuming may replay lines from the preceding cursor. Search `q` is a case-insensitive substring on the redacted window. `limit` defaults to 100 and permits 1–500 input records.

The log reader accepts Docker's multiplexed stdout/stderr with timestamps and complete UTF-8 lines. It stops at 256 KiB incoming, 8 KiB per record, or the requested line limit. Raw TTY logs and unsupported drivers return an upstream error. After a snapshot, use its cursor to start follow near the current time. Follow requests run for up to ten seconds on Docker, with a bounded transport timeout, and share two slots. The listener accepts at most sixteen simultaneous connections and caps request headers at 8 KiB with a three-second deadline.

The service masks whole lines matching credential patterns and URLs before search or serialization. Pattern-based redaction has gaps for unlabeled or application-specific secrets. Restrict access to operators cleared to read the underlying container logs, and configure applications to omit secrets and private message bodies at the source. The service keeps temporary request buffers in memory and writes no log bodies to disk. Disable reverse-proxy access logging for this API, since URLs may contain private search terms.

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

Use a maintained HAProxy release with the following dedicated frontend and backend. Create `/run/glitch-docker` at boot (for example via systemd-tmpfiles) as `root:glitch-host` mode 0750. HAProxy must own the socket lifecycle and have access to Docker's raw socket. Adjust the HAProxy service's group or runtime directory permissions for your distribution. The Rust service only reads through the group-restricted frontend. Preserve the method and path allowlist even when sharing an existing HAProxy instance.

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
    http-request deny unless container_list or container_logs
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
