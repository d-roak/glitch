function draftKey(id: string, version: string) {
  return `glitch:strategy-draft:${id}:${version}`
}

export function readStrategyDraft(storage: Pick<Storage, "getItem">, id: string, version: string) {
  return storage.getItem(draftKey(id, version))
}

export function writeStrategyDraft(
  storage: Pick<Storage, "setItem" | "removeItem">,
  id: string,
  version: string,
  source: string,
  savedSource: string,
) {
  const key = draftKey(id, version)
  if (source === savedSource) storage.removeItem(key)
  else storage.setItem(key, source)
}
