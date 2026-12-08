FROM node:24.22.3-alpine AS dependencies
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --ignore-scripts

FROM dependencies AS broker
COPY broker.mjs docker.mjs ./
CMD ["node", "broker.mjs"]

FROM caddy:2.11-alpine AS terminal
COPY Caddyfile /etc/caddy/Caddyfile
COPY index.html terminal.js terminal.css /srv/
COPY --from=dependencies /app/node_modules/@xterm/xterm/lib/xterm.js /srv/vendor/xterm.js
COPY --from=dependencies /app/node_modules/@xterm/xterm/css/xterm.css /srv/vendor/xterm.css
