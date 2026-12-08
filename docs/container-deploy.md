# Feeds dashboard in Compose

This deployment covers the Rust feeds service and its bundled dashboard. Lab,
container inventory and its socket proxy, and the isolated strategy runner still
need their own container deployment. The dashboard can accept drafts and queue
trials. Its worker records a failed trial when no strategy runner is available.

## Deploy through a private HTTPS proxy

Connect an existing reverse proxy to a Docker network dedicated to trusted
services. Replace the example values before running from the checkout. Provision a
shared token containing 64 lowercase hexadecimal characters from a secure random
source. Store it outside the build context in a directory restricted to the
operator. The Compose file secret is bind-mounted, so the file itself must be
readable by container UID 10001. A mode 0444 file inside an operator-only mode
0700 directory allows that without exposing it through the host directory.

```sh
export GLITCH_PROXY_NETWORK=private-proxy
export GLITCH_FEEDS_HOST=glitch.example.net
export GLITCH_FEEDS_MODE=mock
export GLITCH_FEEDS_PROXY_TOKEN_FILE=/absolute/private-directory/feeds-proxy-token
docker compose -f compose.yaml -f deploy/proxy.compose.yaml up --build -d --wait
```

Set the HTTPS upstream to `http://glitch-feeds:8080`. Preserve the original Host
header without a port and forward Origin unchanged. Authenticate and authorize
clients at the proxy, including for the JSON API. Strip any client-supplied
`X-Glitch-Proxy-Token` header and set it to the shared token on upstream
requests only. Keep the token out of logs, responses, and source control. The
feeds listener requires it on every request and separately validates Host and
Origin. Direct requests that forge Host and Origin but omit the token receive
HTTP 403. Update both sides when rotating the token and recreate feeds. The base
Compose file publishes zero host ports and can run on its own for local checks.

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
the mode and expected proxy host as environment variables and mounts the
proxy token as a file secret. No Docker socket or host evidence directory is
mounted. The runtime includes system Python for mock Binance ZIP generation
and unzip for archive validation. It carries no installed Glitch Python strategy package,
and the entrypoint clears the legacy interpreter setting.

A feeds compromise could expose the upstream token, modify the data volume, and
reach network peers. The token traverses the private upstream bridge in cleartext.
Keep workloads that can capture bridge traffic off that network. The stack
assumes a trusted proxy, Docker daemon and host kernel. A kernel-level escape
could reach host files, devices, credentials, the Docker daemon and other
workloads as permitted by the escaped context. A dedicated host or VM limits
what a host compromise can reach. The deployment supplies no boundary for
running untrusted strategies.

To roll back, run `docker compose stop feeds` with the same project and overlay,
then start the previous reviewed image or deployment. Preserve the named volume.
Use a settled backup if the earlier deployment needs the prior volume contents.

CI builds the image and checks the mock dashboard, proxy-token and Host/Origin
enforcement, runtime restrictions, mock Binance sync, and draft-to-failed-trial
behavior. Successful strategy execution and runner isolation are outside this
deployment.
