import { useState, type MouseEvent } from "react"
import { BookOpen, ChartCandlestick, ChevronRight, Container, Database, FileCode } from "lucide-react"
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu, SidebarMenuButton,
  SidebarMenuItem, SidebarMenuSub, SidebarMenuSubButton, SidebarMenuSubItem, useSidebar,
} from "@/components/ui/sidebar"
import { dataPages } from "@/lib/dashboard-routes"

const data = dataPages.map(([id, label]) => ({ label, href: `/data/${id}` }))
const markets = [
  { label: "Markets", href: "/markets" },
  { label: "News", href: "/markets/news" },
  { label: "Companies", href: "/markets/companies" },
]

type Group = "Data" | "Markets"

export function DashboardSidebar({ active, navigate }: {
  active: string; navigate: (href: string) => void
}) {
  const { setOpenMobile } = useSidebar()
  const [expanded, setExpanded] = useState<Record<Group, boolean>>(() => ({
    Data: window.localStorage.getItem("glitch.nav.Data") !== "closed",
    Markets: window.localStorage.getItem("glitch.nav.Markets") !== "closed",
  }))

  function follow(event: MouseEvent<HTMLAnchorElement>, href: string) {
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || event.button !== 0) return
    event.preventDefault()
    navigate(href)
    setOpenMobile(false)
  }

  function link(href: string) {
    return {
      href, "aria-current": active === href ? "page" as const : undefined,
      onClick: (event: MouseEvent<HTMLAnchorElement>) => follow(event, href),
    }
  }

  function group(title: Group, Icon: typeof Database, entries: readonly { label: string; href: string }[]) {
    const open = expanded[title]
    const id = `sidebar-${title.toLowerCase()}`
    return <SidebarMenuItem>
      <SidebarMenuButton type="button" aria-expanded={open} aria-controls={id} onClick={() => {
        window.localStorage.setItem(`glitch.nav.${title}`, open ? "closed" : "open")
        setExpanded({ ...expanded, [title]: !open })
      }}>
        <Icon /><span>{title}</span><ChevronRight className={open ? "ml-auto rotate-90" : "ml-auto"} />
      </SidebarMenuButton>
      <SidebarMenuSub id={id} className={open ? undefined : "hidden"}>
        {entries.map(({ label, href }) => <SidebarMenuSubItem key={href}>
          <SidebarMenuSubButton asChild isActive={active === href}>
            <a {...link(href)}>{label}</a>
          </SidebarMenuSubButton>
        </SidebarMenuSubItem>)}
      </SidebarMenuSub>
    </SidebarMenuItem>
  }

  return <Sidebar>
    <SidebarHeader className="flex-row items-center gap-2 px-4 py-4 text-sm tracking-wider">
      <a className="glitch font-medium text-foreground" href="/">glitch</a>
      <span className="text-muted-foreground" aria-hidden="true">·</span>
      <span className="text-xs uppercase text-muted-foreground">v0.1.0</span>
    </SidebarHeader>
    <SidebarContent>
      <SidebarGroup>
        <SidebarMenu>
          <SidebarMenuItem><SidebarMenuButton asChild isActive={active === "/strategies"}>
            <a {...link("/strategies")}><FileCode /><span>Strategies</span></a>
          </SidebarMenuButton></SidebarMenuItem>
          {group("Data", Database, data)}
          {group("Markets", ChartCandlestick, markets)}
          <SidebarMenuItem><SidebarMenuButton asChild isActive={active === "/containers"}>
            <a {...link("/containers")}><Container /><span>Containers</span></a>
          </SidebarMenuButton></SidebarMenuItem>
        </SidebarMenu>
      </SidebarGroup>
    </SidebarContent>
    <SidebarFooter>
      <SidebarMenu>
        <SidebarMenuItem><SidebarMenuButton asChild>
          <a href="/docs/"><BookOpen /><span>Docs</span></a>
        </SidebarMenuButton></SidebarMenuItem>
      </SidebarMenu>
    </SidebarFooter>
  </Sidebar>
}
