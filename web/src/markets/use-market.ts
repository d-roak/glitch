import { useEffect, useState } from "react"

type Result<T> = { data: T | null; error: string | null }

export function useMarket<T>(
  path: string | null, read: (path: string, signal: AbortSignal) => Promise<T>, interval = 5000,
): Result<T> {
  const [result, setResult] = useState<{ path: string; value: Result<T> }>()
  useEffect(() => {
    if (!path) return
    const requestPath = path
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout>
    async function poll() {
      try {
        const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(10000)])
        const data = await read(requestPath, signal)
        if (!controller.signal.aborted) setResult({ path: requestPath, value: { data, error: null } })
      } catch (error) {
        if (!controller.signal.aborted) setResult({
          path: requestPath, value: { data: null, error: error instanceof Error ? error.message : "Market data request failed." },
        })
      } finally {
        if (!controller.signal.aborted) timer = setTimeout(poll, interval)
      }
    }
    void poll()
    return () => { controller.abort(); clearTimeout(timer) }
  }, [path, read, interval])
  return path && result?.path === path ? result.value : { data: null, error: null }
}
