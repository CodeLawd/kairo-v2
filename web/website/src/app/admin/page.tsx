'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import {
  ActivityIcon,
  ArrowRightIcon,
  BookOpenTextIcon,
  BugIcon,
  BuildingIcon,
  DownloadIcon,
  MessageSquareIcon,
  MonitorIcon,
  UserXIcon,
  UsersIcon,
} from 'lucide-react'
import { useDashboard } from '@/components/dashboard/dashboard-provider'
import { DailyChart, StatCard } from '@/components/admin/admin-charts'
import { AdminPageHeader } from '@/components/admin/list-controls'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import type { AdminOverview } from '@/lib/admin'

const QUICK_LINKS = [
  { href: '/admin/users', label: 'Users', description: 'Inspect accounts, roles, and access', icon: UsersIcon },
  { href: '/admin/feedback', label: 'Feedback inbox', description: 'Triage notes from churches', icon: MessageSquareIcon },
  { href: '/admin/crashes', label: 'Crash reports', description: 'Desktop stability and logs', icon: BugIcon },
  { href: '/admin/usage', label: 'Usage telemetry', description: 'Active installs and features', icon: ActivityIcon },
] as const

export default function AdminOverviewPage(): React.ReactElement {
  const { request } = useDashboard()
  const [data, setData] = useState<AdminOverview | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    request<AdminOverview>('/v1/admin/overview')
      .then(setData)
      .catch((failure: Error) => setError(failure.message))
  }, [request])

  const loading = !data

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
      <AdminPageHeader
        title="Overview"
        description="Platform health, signups, and desktop activity across Kairo."
      >
        <Button variant="outline" size="sm" render={<Link href="/admin/feedback" />}>
          <MessageSquareIcon data-icon="inline-start" />
          Feedback
        </Button>
        <Button variant="outline" size="sm" render={<Link href="/admin/crashes" />}>
          <BugIcon data-icon="inline-start" />
          Crashes
        </Button>
      </AdminPageHeader>

      {error && <p className="text-sm text-destructive">{error}</p>}

      <div className="grid gap-4 @xl/main:grid-cols-2 @4xl/main:grid-cols-4">
        <StatCard
          label="Users"
          icon={UsersIcon}
          value={data?.users.total}
          badge={data ? `+${data.users.new7d} 7d` : null}
          detail={data && `${data.users.verified.toLocaleString()} verified · +${data.users.new30d} in 30d`}
          loading={loading}
        />
        <StatCard
          label="Churches"
          icon={BuildingIcon}
          value={data?.churches.total}
          badge={data ? `+${data.churches.new30d} 30d` : null}
          detail="Registered church organizations"
          loading={loading}
        />
        <StatCard
          label="Active desktop installs"
          icon={MonitorIcon}
          value={data?.activeInstalls30d}
          badge={data ? `${data.activeThisWeek} this wk` : null}
          detail="Signed in within the last 30 days"
          loading={loading}
        />
        <StatCard
          label="Downloads"
          icon={DownloadIcon}
          value={data?.downloads.total}
          badge={data ? `+${data.downloads.last30d} 30d` : null}
          detail="Installer downloads from website"
          loading={loading}
        />
      </div>

      <DailyChart
        title="Signups"
        description="New accounts created per day over the last 30 days"
        data={data?.signups ?? []}
        unit="Signups"
        loading={loading}
      />

      <div className="grid gap-4 @3xl/main:grid-cols-3">
        <StatCard
          label="Sermon recaps"
          icon={BookOpenTextIcon}
          value={data?.sermons.total}
          badge={data ? `+${data.sermons.last30d} 30d` : null}
          detail="Total published recaps across churches"
          loading={loading}
        />
        <StatCard
          label="Disabled accounts"
          icon={UserXIcon}
          value={data?.users.disabled}
          detail="Accounts currently blocked from signing in"
          tone="destructive"
          loading={loading}
        />
        <Card className="border border-border/80">
          <CardHeader>
            <CardTitle className="text-base">Quick navigation</CardTitle>
            <CardDescription>Jump straight into review queues</CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-1">
            {QUICK_LINKS.map((item) => {
              const Icon = item.icon
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  className="group flex items-center gap-3 rounded-lg px-2.5 py-2 text-sm transition-colors hover:bg-muted/60"
                >
                  <Icon className="size-4 shrink-0 text-muted-foreground group-hover:text-foreground" />
                  <span className="min-w-0 flex-1 truncate font-medium">{item.label}</span>
                  <ArrowRightIcon className="size-3.5 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
                </Link>
              )
            })}
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
