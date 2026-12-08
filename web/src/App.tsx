import { DatabaseIcon, ListChecksIcon, FlaskConicalIcon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import {
  Sidebar,
  SidebarContent,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarInset,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarTrigger,
} from "@/components/ui/sidebar"
import { TooltipProvider } from "@/components/ui/tooltip"

const nav = [
  { title: "Feeds", icon: DatabaseIcon, href: "/", active: true },
  { title: "Jobs", icon: ListChecksIcon, href: "/jobs", active: false },
  { title: "Studies", icon: FlaskConicalIcon, href: "/studies/", active: false },
]

export default function App() {
  return (
    <TooltipProvider>
      <SidebarProvider>
        <Sidebar>
          <SidebarHeader className="px-4 py-3 text-sm font-semibold">Glitch</SidebarHeader>
          <SidebarContent>
            <SidebarGroup>
              <SidebarGroupLabel>Research</SidebarGroupLabel>
              <SidebarGroupContent>
                <SidebarMenu>
                  {nav.map((item) => (
                    <SidebarMenuItem key={item.title}>
                      <SidebarMenuButton asChild isActive={item.active}>
                        <a href={item.href}>
                          <item.icon />
                          <span>{item.title}</span>
                        </a>
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  ))}
                </SidebarMenu>
              </SidebarGroupContent>
            </SidebarGroup>
          </SidebarContent>
        </Sidebar>
        <SidebarInset>
          <header className="flex h-12 items-center gap-2 border-b px-4">
            <SidebarTrigger />
            <span className="text-sm text-muted-foreground">Data feeds</span>
            <Badge variant="outline" className="ml-auto">
              live eligible: false
            </Badge>
          </header>
          <main className="p-6">
            <Card>
              <CardHeader>
                <CardTitle>Feeds</CardTitle>
                <CardDescription>
                  Scaffold only. The Feeds page, Jobs page and the demo dataset are built on this shell.
                </CardDescription>
              </CardHeader>
              <CardContent className="text-sm text-muted-foreground">
                Dark theme only, shadcn/ui components, no external requests at runtime.
              </CardContent>
            </Card>
          </main>
        </SidebarInset>
      </SidebarProvider>
    </TooltipProvider>
  )
}
