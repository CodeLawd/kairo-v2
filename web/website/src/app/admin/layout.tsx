'use client'

import { useEffect } from 'react'
import Link from 'next/link'
import { usePathname, useRouter } from 'next/navigation'
import {
  ActivityIcon,
  ArrowLeftIcon,
  BuildingIcon,
  BugIcon,
  CreditCardIcon,
  DownloadIcon,
  KeyRoundIcon,
  LayoutDashboardIcon,
  MessageSquareIcon,
  ShieldIcon,
  UsersIcon,
  type LucideIcon,
} from 'lucide-react'
import { KairoMark } from '@/components/brand/KairoMark'
import { DashboardProvider, useDashboard } from '@/components/dashboard/dashboard-provider'
import { ThemeToggle } from '@/components/dashboard/theme-toggle'
import { NavUser } from '@/components/nav-user'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from '@/components/ui/breadcrumb'
import { Button } from '@/components/ui/button'
import { Separator } from '@/components/ui/separator'
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarInset,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarRail,
  SidebarTrigger,
} from '@/components/ui/sidebar'
import { Toaster } from '@/components/ui/sonner'
import { TooltipProvider } from '@/components/ui/tooltip'

interface AdminNavItem {
  title: string
  href: string
  icon: LucideIcon
}

interface AdminNavGroup {
  label: string
  items: AdminNavItem[]
}

const BASE_GROUPS: AdminNavGroup[] = [
  {
    label: 'Overview',
    items: [{ title: 'Overview', href: '/admin', icon: LayoutDashboardIcon }],
  },
  {
    label: 'Directory',
    items: [
      { title: 'Users', href: '/admin/users', icon: UsersIcon },
      { title: 'Churches', href: '/admin/churches', icon: BuildingIcon },
      { title: 'Team', href: '/admin/team', icon: ShieldIcon },
    ],
  },
  {
    label: 'Product & Telemetry',
    items: [
      { title: 'Usage', href: '/admin/usage', icon: ActivityIcon },
      { title: 'Feedback', href: '/admin/feedback', icon: MessageSquareIcon },
      { title: 'Crashes', href: '/admin/crashes', icon: BugIcon },
      { title: 'Downloads', href: '/admin/downloads', icon: DownloadIcon },
    ],
  },
  {
    label: 'Billing',
    items: [{ title: 'Subscriptions', href: '/admin/subscriptions', icon: CreditCardIcon }],
  },
]

const TITLES: Record<string, string> = {
  '/admin': 'Overview',
  '/admin/licensing': 'Licensing',
  '/admin/users': 'Users',
  '/admin/churches': 'Churches',
  '/admin/team': 'Team',
  '/admin/usage': 'Usage',
  '/admin/crashes': 'Crashes',
  '/admin/feedback': 'Feedback',
  '/admin/downloads': 'Downloads',
  '/admin/subscriptions': 'Subscriptions',
}

function isNavActive(pathname: string, href: string): boolean {
  if (href === '/admin') return pathname === '/admin'
  return pathname === href || pathname.startsWith(`${href}/`)
}

function getBreadcrumbs(pathname: string): { parent?: { label: string; href: string }; current: string } {
  if (TITLES[pathname]) return { current: TITLES[pathname] }
  if (pathname.startsWith('/admin/churches/')) {
    return { parent: { label: 'Churches', href: '/admin/churches' }, current: 'Church detail' }
  }
  if (pathname.startsWith('/admin/crashes/')) {
    return { parent: { label: 'Crashes', href: '/admin/crashes' }, current: 'Crash report' }
  }
  return { current: 'Admin' }
}

/**
 * Kairo staff console powered by shadcn's inset Sidebar layout. The flag only
 * decides what to render — every /v1/admin request is checked again by the API.
 */
function AdminChrome({ children }: { children: React.ReactNode }): React.ReactElement | null {
  const { session, signOut } = useDashboard()
  const router = useRouter()
  const pathname = usePathname()
  const allowed = session.user.isAdmin === true

  useEffect(() => {
    if (!allowed) router.replace('/dashboard')
  }, [allowed, router])

  if (!allowed) return null

  const isSuperadmin = session.user.platformRole === 'superadmin'
  const groups = BASE_GROUPS.map((group) =>
    group.label === 'Billing' && isSuperadmin
      ? {
          ...group,
          items: [{ title: 'Licensing', href: '/admin/licensing', icon: KeyRoundIcon }, ...group.items],
        }
      : group,
  )
  const crumbs = getBreadcrumbs(pathname)

  return (
    <TooltipProvider delay={200}>
      <SidebarProvider
        style={
          {
            '--sidebar-width': '16rem',
            '--header-height': '3.5rem',
          } as React.CSSProperties
        }
      >
        <Sidebar variant="inset" collapsible="icon">
          <SidebarHeader>
            <SidebarMenu>
              <SidebarMenuItem>
                <SidebarMenuButton size="lg" render={<Link href="/admin" />}>
                  <div className="flex size-8 shrink-0 items-center justify-center rounded-lg">
                    <KairoMark size={28} />
                  </div>
                  <div className="grid flex-1 text-left text-sm leading-tight">
                    <span className="truncate font-display font-semibold tracking-tight">Kairo</span>
                    <span className="truncate text-xs text-muted-foreground">
                      {isSuperadmin ? 'Superadmin' : 'Admin'}
                    </span>
                  </div>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarHeader>

          <SidebarContent>
            {groups.map((group) => (
              <SidebarGroup key={group.label}>
                <SidebarGroupLabel>{group.label}</SidebarGroupLabel>
                <SidebarGroupContent>
                  <SidebarMenu>
                    {group.items.map((item) => {
                      const Icon = item.icon
                      return (
                        <SidebarMenuItem key={item.href}>
                          <SidebarMenuButton
                            isActive={isNavActive(pathname, item.href)}
                            tooltip={item.title}
                            render={<Link href={item.href} />}
                          >
                            <Icon />
                            <span>{item.title}</span>
                          </SidebarMenuButton>
                        </SidebarMenuItem>
                      )
                    })}
                  </SidebarMenu>
                </SidebarGroupContent>
              </SidebarGroup>
            ))}
          </SidebarContent>

          <SidebarFooter>
            <NavUser
              user={{
                name: session.user.name || session.user.email,
                email: session.user.email,
                avatar: '',
              }}
              onSignOut={() => void signOut()}
            />
          </SidebarFooter>
          <SidebarRail />
        </Sidebar>

        <SidebarInset className="bg-page md:peer-data-[variant=inset]:shadow-none md:peer-data-[variant=inset]:border md:peer-data-[variant=inset]:border-border">
          <header className="sticky top-0 z-10 flex h-14 shrink-0 items-center justify-between gap-3 border-b border-border/70 bg-page/90 px-4 backdrop-blur-sm md:px-6">
            <div className="flex min-w-0 items-center gap-2">
              <SidebarTrigger className="-ml-1" />
              <Separator orientation="vertical" className="mr-1 data-[orientation=vertical]:h-4" />
              <Breadcrumb>
                <BreadcrumbList>
                  <BreadcrumbItem className="hidden sm:inline-flex">
                    {pathname === '/admin' ? (
                      <BreadcrumbPage>Admin</BreadcrumbPage>
                    ) : (
                      <BreadcrumbLink render={<Link href="/admin" />}>Admin</BreadcrumbLink>
                    )}
                  </BreadcrumbItem>
                  {pathname !== '/admin' && <BreadcrumbSeparator className="hidden sm:inline-flex" />}
                  {crumbs.parent && (
                    <>
                      <BreadcrumbItem>
                        <BreadcrumbLink render={<Link href={crumbs.parent.href} />}>
                          {crumbs.parent.label}
                        </BreadcrumbLink>
                      </BreadcrumbItem>
                      <BreadcrumbSeparator />
                    </>
                  )}
                  {pathname !== '/admin' && (
                    <BreadcrumbItem>
                      <BreadcrumbPage>{crumbs.current}</BreadcrumbPage>
                    </BreadcrumbItem>
                  )}
                </BreadcrumbList>
              </Breadcrumb>
            </div>
            <div className="flex items-center gap-1.5">
              <ThemeToggle />
              <Button variant="ghost" size="sm" render={<Link href="/dashboard" />}>
                <ArrowLeftIcon data-icon="inline-start" />
                <span className="hidden sm:inline">Church dashboard</span>
              </Button>
            </div>
          </header>

          <main className="@container/main flex flex-1 flex-col gap-6 p-4 md:p-6 lg:p-8">
            {children}
          </main>
        </SidebarInset>
      </SidebarProvider>
      <Toaster position="bottom-right" />
    </TooltipProvider>
  )
}

export default function AdminLayout({ children }: { children: React.ReactNode }): React.ReactElement {
  return (
    <DashboardProvider>
      <AdminChrome>{children}</AdminChrome>
    </DashboardProvider>
  )
}
