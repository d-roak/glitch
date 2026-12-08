import { Bar, BarChart, CartesianGrid, XAxis, YAxis } from "recharts"
import { ChartContainer, ChartTooltip, ChartTooltipContent } from "@/components/ui/chart"

export default function SampleChart({ rows }: { rows: { id: string; n: number }[] }) {
  return (
    <ChartContainer className="aspect-auto h-48 w-full" config={{ n: { label: "N", color: "var(--chart-1)" } }}>
      <BarChart accessibilityLayer data={rows} aria-label="Sample counts by run">
        <CartesianGrid vertical={false} />
        <XAxis dataKey="id" tick={false} />
        <YAxis allowDecimals={false} width={36} />
        <ChartTooltip content={<ChartTooltipContent />} />
        <Bar dataKey="n" fill="var(--color-n)" isAnimationActive={false} />
      </BarChart>
    </ChartContainer>
  )
}
