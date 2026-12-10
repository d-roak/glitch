import { Badge } from "@/components/ui/badge"

export function Evidence({ value }: { value: string }) {
  const accent = value.startsWith("EXPLORATORY") ? "text-caution" : value.startsWith("PROSPECTIVE") ? "text-info" : undefined
  return <Badge className={accent} variant={value.startsWith("STALE") || value === "QUARANTINED" || value.startsWith("CONTAMINATED") ? "destructive" : "outline"}>{value}</Badge>
}

export function JsonBlock({ text }: { text: string }) {
  return <pre className="overflow-auto whitespace-pre-wrap break-all rounded-md border p-3 text-xs">{text}</pre>
}

export function RawDetails({ title, text }: { title: string; text: string }) {
  return <details className="grid gap-2 text-sm"><summary className="cursor-pointer py-2">{title}</summary><JsonBlock text={text} /></details>
}
