import { Button } from "@/components/ui/button"

export function RouteTabs({ label, active, tabs, navigate }: {
  label: string
  active: string
  tabs: readonly { key: string; label: string; href: string }[]
  navigate: (href: string) => void
}) {
  return <nav aria-label={label} className="flex flex-wrap gap-1 border-b pb-2">
    {tabs.map(tab => <Button key={tab.key} variant={active === tab.key ? "secondary" : "ghost"} size="sm" asChild>
      <a href={tab.href} aria-current={active === tab.key ? "page" : undefined} onClick={event => {
        if (event.button || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return
        event.preventDefault()
        navigate(tab.href)
      }}>{tab.label}</a>
    </Button>)}
  </nav>
}
