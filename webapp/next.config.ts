import type { NextConfig } from "next";

const apiBase = process.env.GLITCH_API_URL ?? "http://127.0.0.1:8080";

const config: NextConfig = {
  reactStrictMode: true,
  async rewrites() {
    return [
      { source: "/api/glitch/:path*", destination: `${apiBase}/:path*` },
    ];
  },
};

export default config;
