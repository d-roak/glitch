export type AssetClass = "crypto" | "rwa"
export type AssetClassSelection = "all" | AssetClass

export function isAssetClass(value: unknown): value is AssetClass {
  return value === "crypto" || value === "rwa"
}

export function matchesAssetClass(value: AssetClass | undefined, selection: AssetClassSelection) {
  return selection === "all" || (value ?? "crypto") === selection
}
