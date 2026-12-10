FROM node:24.22.3-alpine@sha256:116b800c3754b440ee0aa3ed2f20f5bf3d99a554bfd9adeea09ea8017f6e85f5 AS dependencies
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --ignore-scripts

FROM dependencies AS broker
COPY broker.mjs docker.mjs ./
CMD ["node", "broker.mjs"]

FROM caddy:2.11-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 AS terminal
COPY Caddyfile /etc/caddy/Caddyfile
COPY index.html terminal.js terminal.css /srv/
COPY --from=dependencies /app/node_modules/@xterm/xterm/lib/xterm.js /srv/vendor/xterm.js
COPY --from=dependencies /app/node_modules/@xterm/xterm/css/xterm.css /srv/vendor/xterm.css
