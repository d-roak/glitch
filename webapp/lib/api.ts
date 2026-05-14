import type { components } from "./api-types";

export type Strategy = components["schemas"]["Strategy"];
export type Portfolio = components["schemas"]["Portfolio"];
export type Position = components["schemas"]["Position"];
export type Venue = components["schemas"]["Venue"];
export type Health = components["schemas"]["Health"];
export type WaitlistSubmission = components["schemas"]["WaitlistSubmission"];
export type WaitlistAck = components["schemas"]["WaitlistAck"];
export type WaitlistVerification = components["schemas"]["WaitlistVerification"];
export type WaitlistLeaderboard = components["schemas"]["WaitlistLeaderboard"];
export type WaitlistLeaderboardEntry = components["schemas"]["WaitlistLeaderboardEntry"];

const SERVER_BASE = process.env.GLITCH_API_URL ?? "http://127.0.0.1:8080";
const BROWSER_BASE = "/api/glitch";

function base() {
  return typeof window === "undefined" ? SERVER_BASE : BROWSER_BASE;
}

async function get<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${base()}${path}`, {
    ...init,
    headers: { accept: "application/json", ...(init?.headers ?? {}) },
    cache: "no-store",
  });
  if (!res.ok) {
    throw new Error(`GET ${path} → ${res.status}`);
  }
  return res.json() as Promise<T>;
}

export const api = {
  health: () => get<Health>("/health"),
  strategies: {
    list: () => get<Strategy[]>("/v1/strategies"),
    get: (id: string) => get<Strategy>(`/v1/strategies/${id}`),
  },
  portfolio: () => get<Portfolio>("/v1/portfolio"),
  venues: () => get<Venue[]>("/v1/venues"),
};
