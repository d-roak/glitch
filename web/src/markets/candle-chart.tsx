import { useEffect, useMemo, useRef, useState } from "react"
import {
  CandlestickSeries, ColorType, createChart, HistogramSeries, LineSeries,
  type IChartApi, type ISeriesApi, type MouseEventParams, type Time, type UTCTimestamp,
} from "lightweight-charts"
import type { Candle, Interval } from "./api"
import { number, rollingAverage, time } from "./model"

const intervalMs: Record<Interval, number> = { "5m": 300000, "15m": 900000, "1h": 3600000, "4h": 14400000 }
const chartTime = (ms: number) => Math.floor(ms / 1000) as UTCTimestamp

export default function CandleChart({ candles, interval, averages }: {
  candles: Candle[]; interval: Interval; averages: boolean
}) {
  const container = useRef<HTMLDivElement>(null)
  const chartRef = useRef<{
    chart: IChartApi; price: ISeriesApi<"Candlestick">; volume: ISeriesApi<"Histogram">;
    averages: ISeriesApi<"Line">[]; fitted: boolean; up: string; down: string
  }>(null)
  const [picked, setPicked] = useState<number>()
  const sorted = useMemo(() => [...new Map(candles.map(item => [chartTime(item.open_time_ms), item])).values()]
    .sort((a, b) => a.open_time_ms - b.open_time_ms).slice(-2000), [candles])
  const displayed = sorted.find(candle => chartTime(candle.open_time_ms) === picked) ?? sorted.at(-1)

  useEffect(() => {
    if (!container.current) return
    const palette = getComputedStyle(container.current)
    const color = (token: string) => palette.getPropertyValue(token).trim()
    const up = color("--primary")
    const down = color("--destructive")
    const border = color("--border")
    const chart = createChart(container.current, {
      autoSize: true,
      layout: { background: { type: ColorType.Solid, color: color("--card") }, textColor: color("--muted-foreground"), fontFamily: palette.fontFamily, attributionLogo: true },
      grid: { vertLines: { color: border }, horzLines: { color: border } },
      timeScale: { timeVisible: true, secondsVisible: false, borderColor: border },
      rightPriceScale: { borderColor: border, scaleMargins: { top: 0.1, bottom: 0.27 } },
    })
    const price = chart.addSeries(CandlestickSeries, {
      upColor: up, downColor: down, borderVisible: false, wickUpColor: up, wickDownColor: down,
    })
    const volume = chart.addSeries(HistogramSeries, {
      priceScaleId: "", priceFormat: { type: "volume" }, lastValueVisible: false, priceLineVisible: false,
    })
    volume.priceScale().applyOptions({ scaleMargins: { top: 0.77, bottom: 0 } })
    const averages = ["--chart-2", "--chart-3"].map(token =>
      chart.addSeries(LineSeries, { color: color(token), lineWidth: 1, lastValueVisible: false, priceLineVisible: false }))
    chart.subscribeCrosshairMove((event: MouseEventParams<Time>) =>
      setPicked(typeof event.time === "number" ? event.time : undefined))
    chartRef.current = { chart, price, volume, averages, fitted: false, up, down }
    return () => { chartRef.current = null; chart.remove() }
  }, [])

  useEffect(() => {
    const state = chartRef.current
    if (!state) return
    state.price.setData(sorted.map(candle => ({ time: chartTime(candle.open_time_ms), ...candle })))
    state.volume.setData(sorted.map(candle => ({
      time: chartTime(candle.open_time_ms),
      ...(candle.volume === null ? {} : { value: candle.volume, color: candle.close >= candle.open ? state.up : state.down }),
    })))
    state.averages.forEach((series, index) => {
      series.applyOptions({ visible: averages })
      if (!averages) return
      const values = rollingAverage(sorted, index === 0 ? 10 : 30, intervalMs[interval])
      series.setData(sorted.map((candle, i) => ({
        time: chartTime(candle.open_time_ms), ...(values[i] === null ? {} : { value: values[i] }),
      })))
    })
    if (!state.fitted && sorted.length) { state.chart.timeScale().fitContent(); state.fitted = true }
  }, [sorted, interval, averages])

  return <>
    {displayed && <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs tabular-nums text-muted-foreground">
      <span>{time(displayed.open_time_ms)}</span>
      <span>O {number(displayed.open)}</span><span>H {number(displayed.high)}</span>
      <span>L {number(displayed.low)}</span><span>C {number(displayed.close)}</span>
      <span>Volume {number(displayed.volume)}</span><span>Source {time(displayed.source_time_ms)}</span>
    </div>}
    <div className="h-[335px] w-full sm:h-[480px]" ref={container} aria-label="Candlestick and volume chart" />
    {averages && <p className="text-xs text-muted-foreground"><span className="text-chart-2">SMA 10</span> · <span className="text-chart-3">SMA 30</span></p>}
    <p className="text-xs text-muted-foreground">
      TradingView Lightweight Charts™ · Copyright © 2025 <a className="underline underline-offset-2" href="https://www.tradingview.com/" target="_blank" rel="noreferrer">TradingView, Inc.</a> · <a className="underline underline-offset-2" href="/tradingview-license.txt">Apache-2.0</a>
    </p>
  </>
}
