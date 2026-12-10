FROM docker.io/library/haproxy:3.2-alpine@sha256:7c37838c41c055e5105217cd118c26274a698c00d4a68c0b26271277f25c6b61
USER 0:0
RUN install -d -o 10002 -g 10001 -m 0750 /run/glitch-docker
COPY --chmod=0444 deploy/container-socket-proxy.cfg /usr/local/etc/haproxy/haproxy.cfg
USER 10002:10001
RUN haproxy -c -f /usr/local/etc/haproxy/haproxy.cfg
HEALTHCHECK --interval=10s --timeout=3s CMD test -S /run/glitch-docker/api.sock
ENTRYPOINT ["haproxy"]
CMD ["-db", "-f", "/usr/local/etc/haproxy/haproxy.cfg"]
