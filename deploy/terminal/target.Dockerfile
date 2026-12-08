FROM alpine:3.23@sha256:469c9ea410b9215eaee7976ba6c0639039b444be8e5d638f7abbada189971eb2 AS build
RUN apk add --no-cache build-base linux-headers
COPY terminal-session.c /tmp/terminal-session.c
RUN cc -std=c17 -Wall -Wextra -Werror -O2 -static /tmp/terminal-session.c -o /glitch-terminal-session

FROM alpine:3.23@sha256:469c9ea410b9215eaee7976ba6c0639039b444be8e5d638f7abbada189971eb2 AS terminal-target
COPY --from=build /glitch-terminal-session /usr/local/bin/glitch-terminal-session-v3
RUN test -x /usr/local/bin/glitch-terminal-session-v3
LABEL io.glitch.terminal="allow"
USER 65534:65534
CMD ["sleep", "600"]

FROM terminal-target AS smoke-target
USER root
RUN apk add --no-cache cmd:prlimit
USER 65534:65534

FROM terminal-target
