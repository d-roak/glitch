---
title: Proxy request path
description: Follow a private dashboard request through client authentication and upstream checks.
order: 6
---

```text
Browser -> private HTTPS proxy -> private HTTP upstream -> dashboard or API
           authenticate client    set upstream token      verify token and Host
                                  preserve Host/Origin   feeds checks Origin
```

1. The proxy authenticates and authorizes clients for both dashboard pages and API routes. It removes any client-supplied `X-Glitch-Proxy-Token` and inserts the upstream-specific token.
2. The proxy keeps the original Host without a port, and passes Origin through unchanged. It routes the feeds hostname to `glitch-feeds:8080` and the Lab hostname to `glitch-lab:8080` on the trusted network.
3. Each upstream verifies its own token and Host. Feeds checks a supplied Origin and requires the expected Origin for protected writes. Lab serves GET requests.

For example, the deployed feeds listener returns HTTP 403 to a direct request with matching Host and Origin but no proxy token. The upstream token travels over private HTTP, so the proxy network is a trust boundary. The terminal uses its [own HTTPS and broker path](../../../deploy/terminal/README.md). See the [deployment configuration](../../container-deploy.md).
