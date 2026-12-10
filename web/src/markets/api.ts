import { isAssetClass, type AssetClass } from "../lib/asset-class.ts"
import { marketSection } from "../lib/dashboard-routes.ts"
export type VenueKind = "clob" | "amm" | "pamm"
export type Interval = "5m" | "15m" | "1h" | "4h"

export interface Venue {
  id: string
  name: string
  kind: VenueKind
  symbol: string
  instrument: string
  nativeQuote: string
  archives?: string[]
}

export interface Pair {
  id: string
  label: string
  class: AssetClass
  base: string
  quote: string
  venues: Venue[]
}

export interface Catalog {
  mock: boolean
  disabled: boolean
  comparison: string | null
  pairs: Pair[]
}

type Status = "ok" | "stale" | "missing" | "not_supported"
export type QuoteStatus = Status | "insufficient_depth"
export type MarketData<T> = { mock: boolean; status: Status; source_time_ms: number | null; data: T | null }

export type Level = { price: number; size: number }
export type Book = { bids: Level[]; asks: Level[]; mid: number; imbalance: number }
export type Trade = Level & { id: string; source_time_ms: number; side: "buy" | "sell" }
export type Candle = { source_time_ms: number; open_time_ms: number; open: number; high: number; low: number; close: number; volume: number | null }
type Stat = { status: Status; value: number | null; unit: string | null; source_time_ms: number | null }
export type Stats = { mark: Stat; oracle: Stat; volume_24h: Stat; open_interest: Stat; funding: Stat; funding_countdown: Stat }
type QuoteSide = { status: QuoteStatus; price: number | null }
export type Quote = { sample_time_ms: number; source_time_ms: number | null; bid: QuoteSide; ask: QuoteSide }
type VenueQuotes = { venue: string; fee_label: string; status: Status | null; samples: Quote[] }
type Ranking = { venue: string; source_time_ms: number; bid_bps: number; ask_bps: number; spread_bps: number }
type Reference = { price: number; venue: string; source_time_ms: number; status: Status }
export type Quotes = { captured: boolean; reference: Reference; venues: VenueQuotes[]; ranking: Ranking[] }
export type DepthPoint = { offset_bps: number; cumulative_size: number }
export type Depth = {
  captured: boolean
  reference: Reference
  venues: {
    venue: string
    source_time_ms: number | null
    status: Status
    bids: DepthPoint[]
    asks: DepthPoint[]
  }[]
}
export type Ladder = {
  block: string | null
  feeLabel: string | null
  reserves: { base: number; quote: number } | null
  quotes: { size: string; bid: QuoteSide; ask: QuoteSide; source_time_ms: number; gasUnits: string | null }[]
  failures: { tokenIn: string; amountInAtomic: string; source_time_ms: number; reason: string }[]
}

export const marketSegment = /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/

export function marketPath(pair?: string, venue?: string) {
  return ["/markets", pair, venue].filter(Boolean).join("/")
}

export function marketRoute(path: string) {
  if (path === marketPath()) return {}
  if (marketSection(path)) return undefined
  const match = /^\/markets\/([^/]+)(?:\/([^/]+))?$/.exec(path)
  if (match && marketSegment.test(match[1]) && (!match[2] || marketSegment.test(match[2]))) {
    return { pair: match[1], venue: match[2] }
  }
}

export function marketEndpoint(pair: string, venue?: string) {
  return `/api/markets/${encodeURIComponent(pair)}${venue ? `/venues/${encodeURIComponent(venue)}` : ""}`
}

function invalid(): never {
  throw new Error("Invalid market data response.")
}

function object(value: unknown): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) invalid()
  return value as Record<string, unknown>
}

function text(value: unknown): string {
  return typeof value === "string" && value.length ? value : invalid()
}

function id(value: unknown): string {
  const name = text(value)
  return marketSegment.test(name) ? name : invalid()
}

function decimal(value: unknown): number {
  if (typeof value !== "string" || !/^-?\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?$/.test(value)) invalid()
  const number = Number(value)
  return Number.isFinite(number) ? number : invalid()
}

function positive(value: unknown): number {
  const number = decimal(value)
  return number > 0 ? number : invalid()
}

function timestamp(value: unknown): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 && value <= 8.64e15
    ? value : invalid()
}

function sourceTime(value: unknown): number | null {
  return value == null ? null : timestamp(value)
}

function status(value: unknown): Status {
  return value === "ok" || value === "stale" || value === "missing" || value === "not_supported" ? value : invalid()
}

function list<T>(value: unknown, parse: (row: Record<string, unknown>) => T): T[] {
  return Array.isArray(value) ? value.map(row => parse(object(row))) : invalid()
}

async function get(path: string, signal: AbortSignal) {
  const response = await fetch(path, { signal, headers: { Accept: "application/json" } })
  if (response.status === 404) throw new Error("Market data endpoint unavailable (404).")
  if (!response.ok) throw new Error(`Market data request failed (HTTP ${response.status}).`)
  if (!response.headers.get("content-type")?.includes("application/json")) {
    throw new Error("Market data endpoint returned a non-JSON response.")
  }
  const value = object(await response.json())
  if (typeof value.mock !== "boolean") invalid()
  return { value, mock: value.mock }
}

export async function getCatalog(path: string, signal: AbortSignal): Promise<Catalog> {
  const { value, mock } = await get(path, signal)
  const displayNames = new Map([["hyperliquid", "Hyperliquid"], ["binance", "Binance"], ["coinbase", "Coinbase"]])
  const pairs = list(value.markets, row => {
    const base = text(row.base), quote = text(row.quote)
    const assetClass = row.class === undefined ? "crypto" : row.class
    if (!isAssetClass(assetClass)) invalid()
    return {
      id: id(row.pair), base, quote, class: assetClass, label: `${base}/${quote}`,
      venues: list<Venue>(row.venues, venue => {
        const { kind } = venue
        if (kind !== "clob" && kind !== "amm" && kind !== "pamm") invalid()
        const venueId = id(venue.id)
        const archives = venue.archives
        if (archives !== undefined && (!Array.isArray(archives) || !archives.length
          || !archives.every(item => typeof item === "string" && /^[a-z0-9-]{1,80}$/.test(item)))) invalid()
        return { id: venueId, kind, ...(archives !== undefined && { archives }), name: typeof venue.name === "string" ? venue.name : displayNames.get(venueId) ?? venueId,
          symbol: text(venue.symbol), instrument: text(venue.instrument), nativeQuote: text(venue.native_quote_currency) }
      }),
    }
  })
  return { mock, pairs, disabled: value.status === "not_supported", comparison: value.comparison == null ? null : text(value.comparison) }
}

function reader<T>(parse: (value: Record<string, unknown>) => T) {
  return async (path: string, signal: AbortSignal): Promise<MarketData<T>> => {
    const { value, mock } = await get(path, signal)
    const freshness = value.status === undefined ? "ok" : status(value.status)
    return { mock, status: freshness, source_time_ms: sourceTime(value.source_time_ms),
      data: freshness === "missing" || freshness === "not_supported" ? null : parse(value) }
  }
}

export function parseCandles(value: Record<string, unknown>): Candle[] {
  return list(value.candles, row => row).flatMap(row => {
    if (status(row.status) !== "ok") return []
    const open = positive(row.open), high = positive(row.high), low = positive(row.low), close = positive(row.close)
    const volume = row.volume === null ? null : decimal(row.volume)
    if (low > Math.min(open, close) || high < Math.max(open, close) || (volume !== null && volume < 0)) invalid()
    return [{ open_time_ms: timestamp(row.start_ms), source_time_ms: timestamp(row.source_time_ms), open, high, low, close, volume }]
  })
}

export const readCandles = reader(parseCandles)

function level(row: Record<string, unknown>): Level {
  return { price: positive(row.price), size: positive(row.size) }
}

export const readBook = reader<Book>(value => {
  const imbalance = decimal(value.imbalance)
  if (Math.abs(imbalance) > 1) invalid()
  return { bids: list(value.bids, level), asks: list(value.asks, level), mid: positive(value.mid), imbalance }
})

export const readTrades = reader<Trade[]>(value => list(value.trades, row => {
  const side = row.side
  if (side !== "buy" && side !== "sell") invalid()
  return { ...level(row), side, id: text(row.id), source_time_ms: timestamp(row.source_time_ms) }
}))

function stat(row: Record<string, unknown>, countdown = false): Stat {
  const freshness = status(row.status)
  const time = sourceTime(row.source_time_ms)
  if (freshness === "missing" || freshness === "not_supported") return { status: freshness, value: null, unit: null, source_time_ms: time }
  if (time === null) invalid()
  return {
    status: freshness, source_time_ms: time, unit: text(row.unit),
    value: countdown ? timestamp(row.next_funding_time_ms) : decimal(row.value),
  }
}

export const readStats = reader<Stats>(value => ({
  mark: stat(object(value.mark)), oracle: stat(object(value.oracle)), funding: stat(object(value.funding)),
  volume_24h: stat(object(value.volume_24h)), open_interest: stat(object(value.open_interest)),
  funding_countdown: stat(object(value.funding_countdown), true),
}))

function reference(value: unknown): Reference {
  const row = object(value)
  return { price: positive(row.price), venue: id(row.venue), source_time_ms: timestamp(row.source_time_ms), status: status(row.status) }
}

function quoteSide(value: unknown): QuoteSide {
  const row = object(value)
  const freshness = row.status === "insufficient_depth" ? row.status : status(row.status)
  return { status: freshness, price: freshness === "ok" ? positive(row.price) : null }
}

export const readQuotes = reader<Quotes>(value => ({
  captured: value.captured === true,
  reference: reference(value.reference_mid),
  venues: list(value.venues, row => {
    const fee = object(row.fee)
    const label = text(fee.label)
    const feeLabel = fee.kind === "assumed_quote_currency_taker_fee"
      ? `${label} · ${decimal(fee.bps)} bps taker` : label
    return { venue: id(row.venue), fee_label: feeLabel, status: row.status == null ? null : status(row.status),
      samples: list(row.points, point => ({
        sample_time_ms: timestamp(point.sample_time_ms), source_time_ms: sourceTime(point.source_time_ms),
        bid: quoteSide(point.bid), ask: quoteSide(point.ask),
      })) }
  }),
  ranking: list(value.ranking, row => ({
    venue: id(row.venue), source_time_ms: timestamp(row.source_time_ms),
    bid_bps: decimal(row.bid_bps), ask_bps: decimal(row.ask_bps), spread_bps: decimal(row.spread_bps),
  })),
}))

function depthPoint(row: Record<string, unknown>): DepthPoint {
  return { offset_bps: decimal(row.offset_bps), cumulative_size: positive(row.cumulative_size) }
}

export const readDepth = reader<Depth>(value => ({
  captured: value.captured === true,
  reference: reference(value.reference_mid),
  venues: list(value.venues, row => ({
    venue: id(row.venue), status: status(row.status), source_time_ms: sourceTime(row.source_time_ms),
    bids: list(row.bids, depthPoint), asks: list(row.asks, depthPoint),
  })),
}))

function hexQuantity(value: unknown): string {
  const quantity = text(value)
  if (!/^0x(?:0|[1-9a-f][0-9a-f]*)$/.test(quantity)) invalid()
  return quantity
}

export const readLadder = reader<Ladder>(value => ({
  block: value.block === undefined ? null : hexQuantity(value.block),
  feeLabel: value.fee === undefined ? null : text(object(value.fee).label),
  reserves: value.curve === "constant_product"
    ? { base: positive(value.base_reserve), quote: positive(value.quote_reserve) }
    : null,
  quotes: list(value.quotes, row => {
    const size = text(row.size)
    positive(size)
    return {
      size, source_time_ms: timestamp(row.source_time_ms), bid: quoteSide(row.bid), ask: quoteSide(row.ask),
      gasUnits: row.quoter_gas_units === undefined ? null : BigInt(hexQuantity(row.quoter_gas_units)).toString(),
    }
  }),
  failures: value.failures === undefined ? [] : list(value.failures, row => ({
    tokenIn: text(row.token_in), amountInAtomic: text(row.amount_in_atomic),
    source_time_ms: timestamp(row.source_time_ms), reason: text(row.reason),
  })),
}))
