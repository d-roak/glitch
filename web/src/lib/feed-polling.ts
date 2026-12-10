const POLL_DELAY_MS = 3_000

export function pollFeedRequests(
  load: (signal: AbortSignal) => Promise<boolean>,
  reportError: (error: unknown) => void,
) {
  const controller = new AbortController()
  let timer: ReturnType<typeof setTimeout> | undefined

  async function poll() {
    let shouldContinue = true
    try {
      shouldContinue = await load(controller.signal)
    } catch (error) {
      if (!controller.signal.aborted) reportError(error)
    }
    if (!controller.signal.aborted && shouldContinue) timer = setTimeout(poll, POLL_DELAY_MS)
  }

  void poll()
  return () => {
    controller.abort()
    clearTimeout(timer)
  }
}
