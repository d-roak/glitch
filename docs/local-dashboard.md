# Run the dashboard locally

`pnpm dev` serves the frontend only. Its `/api` requests return the HTML page, so every panel reports a failed request. Build the bundle and let the feeds server serve it with mock data on loopback:

```sh
pnpm --dir ../glitch-web run build
cargo build -p glitch-feeds
mkdir -p state/local-mock/mock
./target/debug/glitch-feeds serve config/data-feeds.toml state/local-mock/mock \
  state/local-mock/mock/jobs.sqlite3 127.0.0.1:8080 --mock --web-dir ../glitch-web/dist
```

Open `http://127.0.0.1:8080`. The server checks Host and Origin, so `localhost:8080` returns HTTP 403. Lab pages use the feeds server's mock research records. **Containers** needs the separate admin gateway. Rebuild the bundle to see frontend changes.
