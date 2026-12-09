import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { isAssetClass, type AssetClassSelection } from "@/lib/asset-class"

export function AssetClassFilter({ value, onChange }: {
  value: AssetClassSelection; onChange: (selection: AssetClassSelection) => void
}) {
  return <Select value={value} onValueChange={value => {
    if (value === "all" || isAssetClass(value)) onChange(value)
  }}>
    <SelectTrigger aria-label="Asset class" className="w-fit"><SelectValue /></SelectTrigger>
    <SelectContent>
      <SelectItem value="all">All asset classes</SelectItem>
      <SelectItem value="crypto">Crypto</SelectItem>
      <SelectItem value="rwa">RWA</SelectItem>
    </SelectContent>
  </Select>
}
