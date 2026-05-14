import type { NextConfig } from "next";

const apiBase = process.env.GLITCH_API_URL ?? "http://127.0.0.1:8080";

const config: NextConfig = {
  reactStrictMode: true,
  // Emit a self-contained server bundle under `.next/standalone/` so the
  // production Docker image only needs node + the standalone tree to run.
  output: "standalone",
  async rewrites() {
    return [
      { source: "/api/glitch/:path*", destination: `${apiBase}/:path*` },
    ];
  },
};

export default config;
