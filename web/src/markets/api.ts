export type VenueKind = "clob" | "amm" | "pamm"
export type Interval = "5m" | "15m" | "1h" | "4h"

export interface Venue {
  id: string
  name: string
  kind: VenueKind
}

export interface Pair {
  id: string
  label: string
  base: string
  quote: string
  venues: Venue[]
}

export interface Catalog {
  mock: boolean
  pairs: Pair[]
}

type Unavailable = {
  status: "missing" | "not_supported"
  source_time_ms: number | null
  data: null
}

type Available<T> = {
  status: "ok" | "stale"
  source_time_ms: number
  data: T
}

export type MarketData<T> = { mock: boolean } & (Unavailable | Available<T>)

export type Level = { price: number; size: number }
export type Book = { bids: Level[]; asks: Level[] }
export type Trade = Level & { source_time_ms: number; side: "buy" | "sell" }
export type Candle = { source_time_ms: number; open_time_ms: number; open: number; high: number; low: number; close: number; volume: number | null }
type Stat = { value: number; source_time_ms: number } | null
export type Stats = { mark: Stat; oracle: Stat; volume_24h: Stat; open_interest: Stat; funding_rate: Stat; next_funding_ms: Stat }
export type Quote = {
  source_time_ms: number
  status: "ok" | "stale" | "missing" | "not_supported"
  bid: number | null
  ask: number | null
  bid_bps: number | null
  ask_bps: number | null
}
export type Quotes = {
  venue: string
  fee_label: string
  samples: Quote[]
}[]
export type DepthPoint = { offset_bps: number; cumulative_size: number }
export type Depth = {
  reference_mid: number
  reference_venue: string
  reference_time_ms: number
  venues: {
    venue: string
    source_time_ms: number | null
    status: Quote["status"]
    bids: DepthPoint[]
    asks: DepthPoint[]
  }[]
}
export type Ladder = { size: number; bid: number | null; ask: number | null; source_time_ms: number }[]

export const marketSegment = /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/

export function marketPath(pair?: string, venue?: string) {
  return ["/data/markets", pair, venue].filter(Boolean).join("/")
}

export function marketRoute(path: string) {
  if (path === marketPath()) return {}
  const match = /^\/data\/markets\/([^/]+)(?:\/([^/]+))?$/.exec(path)
  if (match && marketSegment.test(match[1]) && (!match[2] || marketSegment.test(match[2]))) {
    return { pair: match[1], venue: match[2] }
  }
}

export function marketEndpoint(pair: string, venue?: string) {
  return `/api/markets/${encodeURIComponent(pair)}${venue ? `/venues/${encodeURIComponent(venue)}` : ""}`
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value)
}

function validId(value: unknown): value is string {
  return typeof value === "string" && marketSegment.test(value)
}

function validVenue(value: unknown): value is Venue {
  return isRecord(value) && validId(value.id) && typeof value.name === "string"
    && (value.kind === "clob" || value.kind === "amm" || value.kind === "pamm")
}

function validPair(value: unknown): value is Pair {
  return isRecord(value) && validId(value.id) && typeof value.label === "string"
    && typeof value.base === "string" && typeof value.quote === "string"
    && Array.isArray(value.venues) && value.venues.every(validVenue)
}

async function get(path: string, signal: AbortSignal): Promise<unknown> {
  const response = await fetch(path, { signal, headers: { Accept: "application/json" } })
  if (response.status === 404) throw new Error("Market data endpoint unavailable (404).")
  if (!response.ok) throw new Error(`Market data request failed (HTTP ${response.status}).`)
  if (!response.headers.get("content-type")?.includes("application/json")) {
    throw new Error("Market data endpoint returned a non-JSON response.")
  }
  return response.json()
}

export async function getCatalog(path: string, signal: AbortSignal): Promise<Catalog> {
  const value = await get(path, signal)
  if (!isRecord(value) || typeof value.mock !== "boolean" || !Array.isArray(value.pairs) || !value.pairs.every(validPair)) {
    throw new Error("Invalid market catalog.")
  }
  return { mock: value.mock, pairs: value.pairs }
}

export function validTime(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 && value <= 8.64e15
}

export async function getMarketData<T>(
  path: string, signal: AbortSignal, validData: (data: unknown) => data is T,
): Promise<MarketData<T>> {
  const value = await get(path, signal)
  if (isRecord(value) && typeof value.mock === "boolean") {
    const { mock, status, source_time_ms, data } = value
    if ((status === "missing" || status === "not_supported") && data === null
      && (source_time_ms === null || validTime(source_time_ms))) return { mock, status, source_time_ms, data }
    if ((status === "ok" || status === "stale") && validTime(source_time_ms) && validData(data)) {
      return { mock, status, source_time_ms, data }
    }
  }
  throw new Error("Invalid market data response.")
}

function numeric(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value)
}

function positive(value: unknown): value is number {
  return numeric(value) && value > 0
}

function nonnegative(value: unknown): value is number {
  return numeric(value) && value >= 0
}

function list<T>(validate: (value: unknown) => value is T) {
  return (value: unknown): value is T[] => Array.isArray(value) && value.every(validate)
}

export const validCandles = list((value): value is Candle => isRecord(value)
  && validTime(value.source_time_ms) && validTime(value.open_time_ms)
  && positive(value.open) && positive(value.close) && positive(value.low) && positive(value.high)
  && value.low <= Math.min(value.open, value.close) && value.high >= Math.max(value.open, value.close)
  && (value.volume === null || nonnegative(value.volume)))

function level(value: unknown): value is Level {
  return isRecord(value) && positive(value.price) && positive(value.size)
}

export const validBook = (value: unknown): value is Book => isRecord(value)
  && list(level)(value.bids) && list(level)(value.asks)

export const validTrades = list((value): value is Trade => isRecord(value)
  && validTime(value.source_time_ms) && (value.side === "buy" || value.side === "sell") && level(value))

function stat(value: unknown, validValue = numeric) {
  return value === null || (isRecord(value) && validValue(value.value) && validTime(value.source_time_ms))
}

export const validStats = (value: unknown): value is Stats => isRecord(value)
  && stat(value.mark, positive) && stat(value.oracle, positive)
  && stat(value.volume_24h, nonnegative) && stat(value.open_interest, nonnegative)
  && stat(value.funding_rate) && stat(value.next_funding_ms, validTime)

function status(value: unknown): value is Quote["status"] {
  return value === "ok" || value === "stale" || value === "missing" || value === "not_supported"
}

const validSamples = list((value): value is Quote => isRecord(value)
  && validTime(value.source_time_ms) && status(value.status)
  && (value.bid === null || positive(value.bid)) && (value.ask === null || positive(value.ask))
  && (value.bid_bps === null || numeric(value.bid_bps)) && (value.ask_bps === null || numeric(value.ask_bps)))

export const validQuotes = list((value): value is Quotes[number] => isRecord(value)
  && validId(value.venue) && typeof value.fee_label === "string" && validSamples(value.samples))

const validDepthPoints = list((value): value is DepthPoint => isRecord(value)
  && numeric(value.offset_bps) && positive(value.cumulative_size))

export const validDepth = (value: unknown): value is Depth => isRecord(value)
  && positive(value.reference_mid) && validId(value.reference_venue) && validTime(value.reference_time_ms)
  && list((venue): venue is Depth["venues"][number] => isRecord(venue) && validId(venue.venue)
    && status(venue.status) && (venue.status === "ok" || venue.status === "stale"
      ? validTime(venue.source_time_ms) : venue.source_time_ms === null || validTime(venue.source_time_ms))
    && validDepthPoints(venue.bids) && validDepthPoints(venue.asks))(value.venues)

export const validLadder = list((value): value is Ladder[number] => isRecord(value)
  && positive(value.size) && validTime(value.source_time_ms)
  && (value.bid === null || positive(value.bid)) && (value.ask === null || positive(value.ask)))

export function reader<T>(validate: (value: unknown) => value is T) {
  return (path: string, signal: AbortSignal) => getMarketData(path, signal, validate)
}

export const readDepth = reader(validDepth)
