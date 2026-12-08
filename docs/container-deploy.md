# Feeds dashboard in Compose

This deployment covers the Rust feeds service and its bundled dashboard. Lab,
container inventory and its socket proxy, and the isolated strategy runner still
need their own container deployment. The dashboard can accept drafts and queue
trials. Its worker records a failed trial when no strategy runner is available.

## Deploy through a private HTTPS proxy

Connect an existing reverse proxy to a Docker network dedicated to trusted
services. Replace both example values before running from the checkout.

```sh
export GLITCH_PROXY_NETWORK=private-proxy
export GLITCH_FEEDS_HOST=glitch.example.net
export GLITCH_FEEDS_MODE=mock
docker compose -f compose.yaml -f deploy/proxy.compose.yaml up --build -d --wait
```

Set the HTTPS upstream to `http://glitch-feeds:8080`. Preserve the original Host
header without a port and forward Origin unchanged. Apply private access controls
at the proxy, including for the JSON API. The service validates Host and Origin
and accepts browser mutations for the configured HTTPS origin. It has no user
authentication. The base Compose file publishes zero host ports and can be
started on its own for local container checks.

`GLITCH_FEEDS_MODE` defaults to `mock`, selects synthetic data, and stores its
archive and jobs under the volume's `mock/` directory. Set it to `real` explicitly
for the public feed workers and the separate `real/` directory. Both directories
belong to UID/GID 10001. A fresh named volume is initialized by Docker. Existing
data stays in place when you recreate containers or run `docker compose down`.
Back up and restore the data volume separately. The deployment does not
automatically import or migrate host state.

## Isolation and rollback

The image runs as UID/GID 10001 with a read-only root filesystem, all Linux
capabilities dropped, no-new-privileges, and CPU, memory and process limits.
The feeds service uses a bridge network with outbound access for public feeds.
The only writable application mount is its named data volume. Compose injects
only the mode and expected proxy host. No Docker socket or host evidence
directory is mounted. The runtime includes system Python for the existing mock
Binance ZIP generator. It carries no installed Glitch Python strategy package,
and the entrypoint clears the legacy interpreter setting.

A feeds compromise could expose or modify the feeds data volume and use its
network access, including reaching peers on a shared proxy network. The stack
assumes a trusted proxy, Docker daemon and host kernel. A kernel-level escape
could reach host files, devices, credentials, the Docker daemon and other
workloads as permitted by the escaped context. A dedicated host or VM limits
what a host compromise can reach. The deployment supplies no boundary for
running untrusted strategies.

To roll back, run `docker compose stop feeds` with the same project and overlay,
then start the previous reviewed image or deployment. Preserve the named volume.
Use a settled backup if the earlier deployment needs the prior volume contents.

CI builds the image and checks the mock dashboard, Host and Origin enforcement,
runtime restrictions, and draft-to-failed-trial behavior. Successful strategy
execution and runner isolation are outside this deployment.
