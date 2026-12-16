'use client'

import { useId } from 'react'
import { Area, AreaChart, CartesianGrid, XAxis, YAxis } from 'recharts'
import type { LucideIcon } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Card, CardAction, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { ChartContainer, ChartTooltip, ChartTooltipContent, type ChartConfig } from '@/components/ui/chart'
import { Progress } from '@/components/ui/progress'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'
import type { DayCount, KeyCount } from '@/lib/admin'

const dayLabel = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', timeZone: 'UTC' })

/** Interactive daily area chart modeled after shadcn dashboard-01. */
export function DailyChart({
  title,
  description,
  data,
  unit,
  loading,
  color = 'var(--chart-1)',
  chartClassName = 'h-64 w-full',
  action,
}: {
  title: string
  description: string
  data: DayCount[]
  unit: string
  loading: boolean
  color?: string
  chartClassName?: string
  action?: React.ReactNode
}): React.ReactElement {
  const gradientId = useId().replace(/:/g, '')
  const config = { count: { label: unit, color } } satisfies ChartConfig
  const rows = data.map((row) => ({ label: dayLabel.format(new Date(`${row.date}T00:00:00Z`)), count: row.count }))
  const total = data.reduce((sum, row) => sum + row.count, 0)
  const tickEvery = rows.length > 14 ? Math.ceil(rows.length / 8) : 0

  return (
    <Card className="@container/card border border-border/80">
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        <CardDescription>{description}</CardDescription>
        <CardAction className="flex items-center gap-2">
          {action}
          {!loading && (
            <Badge variant="outline" className="tabular-nums">
              {total.toLocaleString()} total
            </Badge>
          )}
        </CardAction>
      </CardHeader>
      <CardContent className="px-2 pt-2 sm:px-6">
        {loading ? (
          <Skeleton className={cn('rounded-xl', chartClassName)} />
        ) : (
          <ChartContainer config={config} className={chartClassName}>
            <AreaChart accessibilityLayer data={rows} margin={{ top: 8, right: 8, left: 0, bottom: 0 }}>
              <defs>
                <linearGradient id={`fill-${gradientId}`} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="5%" stopColor="var(--color-count)" stopOpacity={0.38} />
                  <stop offset="95%" stopColor="var(--color-count)" stopOpacity={0.02} />
                </linearGradient>
              </defs>
              <CartesianGrid vertical={false} strokeDasharray="3 3" />
              <XAxis dataKey="label" tickLine={false} tickMargin={8} axisLine={false} interval={tickEvery} />
              <YAxis tickLine={false} axisLine={false} width={36} allowDecimals={false} />
              <ChartTooltip cursor={false} content={<ChartTooltipContent indicator="dot" />} />
              <Area
                dataKey="count"
                type="monotone"
                fill={`url(#fill-${gradientId})`}
                stroke="var(--color-count)"
                strokeWidth={2}
                activeDot={{ r: 4 }}
              />
            </AreaChart>
          </ChartContainer>
        )}
      </CardContent>
    </Card>
  )
}

/** Ranked rows with a proportional progress bar — platform, source, version, country. */
export function BreakdownCard({
  title,
  description,
  rows,
  names,
  loading,
}: {
  title: string
  description?: string
  rows: KeyCount[]
  names?: Record<string, string>
  loading: boolean
}): React.ReactElement {
  const max = Math.max(1, ...rows.map((row) => row.count))
  const total = rows.reduce((sum, row) => sum + row.count, 0)

  return (
    <Card className="border border-border/80">
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        {description && <CardDescription>{description}</CardDescription>}
        {!loading && total > 0 && (
          <CardAction>
            <Badge variant="secondary" className="tabular-nums">
              {total.toLocaleString()}
            </Badge>
          </CardAction>
        )}
      </CardHeader>
      <CardContent>
        {loading ? (
          <div className="flex flex-col gap-3">
            {[0, 1, 2, 3].map((i) => (
              <div key={i} className="flex flex-col gap-1.5">
                <Skeleton className="h-4 w-full" />
                <Skeleton className="h-1.5 w-3/4" />
              </div>
            ))}
          </div>
        ) : rows.length === 0 ? (
          <p className="py-4 text-sm text-muted-foreground">No data in this window.</p>
        ) : (
          <ul className="flex flex-col gap-3.5">
            {rows.map((row) => (
              <li key={row.key} className="flex flex-col gap-1.5 text-sm">
                <div className="flex items-baseline justify-between gap-3">
                  <span className="truncate font-medium">{names?.[row.key] ?? row.key}</span>
                  <span className="shrink-0 tabular-nums text-xs text-muted-foreground">
                    {row.count.toLocaleString()}
                  </span>
                </div>
                <Progress value={(row.count / max) * 100} className="h-1.5" />
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  )
}

/** KPI summary card modeled after shadcn dashboard-01 SectionCards. */
export function StatCard({
  label,
  value,
  detail,
  badge,
  icon: Icon,
  loading,
  tone = 'default',
}: {
  label: string
  value: number | undefined
  detail?: string | null
  badge?: string | null
  icon?: LucideIcon
  loading: boolean
  tone?: 'default' | 'destructive'
}): React.ReactElement {
  return (
    <Card className="@container/card border border-border/80 bg-gradient-to-t from-primary/[0.03] to-card">
      <CardHeader>
        <CardDescription className="flex items-center gap-1.5">
          {Icon && <Icon className="size-3.5 text-muted-foreground" />}
          <span>{label}</span>
        </CardDescription>
        {loading || value === undefined ? (
          <Skeleton className="mt-1 h-8 w-24" />
        ) : (
          <CardTitle
            className={cn(
              'text-2xl font-semibold tabular-nums tracking-tight @[220px]/card:text-3xl',
              tone === 'destructive' && value > 0 && 'text-destructive',
            )}
          >
            {value.toLocaleString()}
          </CardTitle>
        )}
        {badge && !loading && (
          <CardAction>
            <Badge variant="outline" className="tabular-nums">
              {badge}
            </Badge>
          </CardAction>
        )}
      </CardHeader>
      {detail && !loading && (
        <CardFooter className="border-t-0 bg-transparent pt-0 text-xs text-muted-foreground">
          {detail}
        </CardFooter>
      )}
    </Card>
  )
}
