'use client'

import { useCallback, useEffect, useState } from 'react'
import Link from 'next/link'
import { Bar, BarChart, Cell, XAxis } from 'recharts'
import {
  BuildingIcon,
  CheckCheckIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  CopyIcon,
  EyeIcon,
  HeartIcon,
  InboxIcon,
  LayersIcon,
  LightbulbIcon,
  MailIcon,
  MessageSquareDashedIcon,
  MessageSquareIcon,
  RotateCcwIcon,
  SearchIcon,
  TriangleAlertIcon,
  type LucideIcon,
} from 'lucide-react'
import { toast } from 'sonner'
import { useDashboard } from '@/components/dashboard/dashboard-provider'
import { AdminPageHeader, Pager, initialsOf, useDebounced } from '@/components/admin/list-controls'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { ChartContainer, ChartTooltip, ChartTooltipContent, type ChartConfig } from '@/components/ui/chart'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { Progress } from '@/components/ui/progress'
import { Separator } from '@/components/ui/separator'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { Skeleton } from '@/components/ui/skeleton'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { cn } from '@/lib/utils'
import {
  FEEDBACK_KIND_LABEL,
  FEEDBACK_STATUS_LABEL,
  OS_NAMES,
  formatDateTime,
  type AdminFeedback,
  type AdminFeedbackList,
  type FeedbackKind,
  type FeedbackStatus,
} from '@/lib/admin'

type Tab = FeedbackStatus | 'all'

const TABS: { id: Tab; label: string; icon: LucideIcon }[] = [
  { id: 'new', label: 'Inbox', icon: InboxIcon },
  { id: 'read', label: 'Read', icon: EyeIcon },
  { id: 'done', label: 'Done', icon: CheckCheckIcon },
  { id: 'all', label: 'All', icon: LayersIcon },
]

const KINDS: { id: FeedbackKind; icon: LucideIcon; tone: string; bar: string }[] = [
  { id: 'idea', icon: LightbulbIcon, tone: 'text-sky-600 dark:text-sky-400', bar: '[&_[data-slot=progress-indicator]]:bg-sky-500' },
  { id: 'problem', icon: TriangleAlertIcon, tone: 'text-rose-600 dark:text-rose-400', bar: '[&_[data-slot=progress-indicator]]:bg-rose-500' },
  { id: 'praise', icon: HeartIcon, tone: 'text-emerald-600 dark:text-emerald-400', bar: '[&_[data-slot=progress-indicator]]:bg-emerald-500' },
  { id: 'other', icon: MessageSquareIcon, tone: 'text-muted-foreground', bar: '' },
]
const KIND = Object.fromEntries(KINDS.map((k) => [k.id, k])) as Record<FeedbackKind, (typeof KINDS)[number]>

const PRIMARY_MOVE: Record<FeedbackStatus, { to: FeedbackStatus; label: string; icon: LucideIcon }> = {
  new: { to: 'read', label: 'Mark read', icon: EyeIcon },
  read: { to: 'done', label: 'Mark done', icon: CheckIcon },
  done: { to: 'new', label: 'Reopen', icon: RotateCcwIcon },
}

function ago(iso: string): string {
  const mins = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60_000))
  if (mins < 1) return 'just now'
  if (mins < 60) return `${mins}m ago`
  const hours = Math.round(mins / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.round(hours / 24)
  return days < 7 ? `${days}d ago` : `${Math.round(days / 7)}w ago`
}

/**
 * Feedback inbox with a right-side review drawer for rapid triage.
 */
export default function AdminFeedbackPage(): React.ReactElement {
  const { request } = useDashboard()
  const [tab, setTab] = useState<Tab>('new')
  const [kinds, setKinds] = useState<FeedbackKind[]>([])
  const [query, setQuery] = useState('')
  const [page, setPage] = useState(1)
  const [data, setData] = useState<AdminFeedbackList | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const q = useDebounced(query)

  const kind = kinds[0]
  const load = useCallback(() => {
    const params = new URLSearchParams({ page: String(page) })
    if (tab !== 'all') params.set('status', tab)
    if (kind) params.set('kind', kind)
    if (q.trim()) params.set('q', q.trim())
    request<AdminFeedbackList>(`/v1/admin/feedback?${params}`)
      .then((result) => {
        setData(result)
        setError(null)
      })
      .catch((failure: Error) => setError(failure.message))
  }, [request, tab, kind, q, page])

  useEffect(load, [load])

  const items = data?.items ?? []
  const selectedIndex = selectedId ? items.findIndex((item) => item.id === selectedId) : -1
  const selected = selectedIndex >= 0 ? items[selectedIndex] : null

  async function move(item: AdminFeedback, to: FeedbackStatus): Promise<void> {
    if (item.status === to) return

    // If reviewing inside the drawer and the item leaves the current tab, advance to the next item.
    if (selectedId === item.id && tab !== 'all') {
      const nextItem = items[selectedIndex + 1] ?? items[selectedIndex - 1] ?? null
      setSelectedId(nextItem?.id ?? null)
    }

    setData((d) =>
      d
        ? {
            ...d,
            items:
              tab === 'all'
                ? d.items.map((i) => (i.id === item.id ? { ...i, status: to } : i))
                : d.items.filter((i) => i.id !== item.id),
          }
        : d,
    )
    try {
      await request(`/v1/admin/feedback/${item.id}`, { method: 'PATCH', body: { status: to } })
      toast.success(`Moved to ${FEEDBACK_STATUS_LABEL[to].toLowerCase()}.`)
    } catch (failure) {
      const msg = (failure as Error).message
      setError(msg)
      toast.error(msg)
    }
    load()
  }

  const count = (t: Tab): number =>
    t === 'all' ? Object.values(data?.counts ?? {}).reduce((a, b) => a + (b ?? 0), 0) : (data?.counts[t] ?? 0)
  const kindsTotal = KINDS.reduce((sum, k) => sum + (data?.kinds[k.id] ?? 0), 0)

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
      <AdminPageHeader
        title="Feedback"
        description="Review ideas, bug reports, and praise sent straight from the desktop app."
      >
        <InputGroup className="w-full sm:w-72">
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput
            placeholder="Search messages..."
            value={query}
            onChange={(e) => {
              setQuery(e.target.value)
              setPage(1)
            }}
          />
        </InputGroup>
      </AdminPageHeader>

      {error && <p className="text-sm text-destructive">{error}</p>}

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_300px]">
        <div className="flex min-w-0 flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <Tabs value={tab} onValueChange={(value) => { setTab(value as Tab); setPage(1); setSelectedId(null) }}>
              <TabsList className="h-9 p-1">
                {TABS.map((t) => {
                  const Icon = t.icon
                  const n = count(t.id)
                  return (
                    <TabsTrigger key={t.id} value={t.id} className="gap-1.5 px-3">
                      <Icon />
                      {t.label}
                      {data && n > 0 && (
                        <Badge variant={t.id === 'new' ? 'default' : 'secondary'} className="h-5 min-w-5 px-1.5 tabular-nums">
                          {n}
                        </Badge>
                      )}
                    </TabsTrigger>
                  )
                })}
              </TabsList>
            </Tabs>

            <ToggleGroup
              variant="outline"
              size="sm"
              spacing={1}
              value={kinds}
              onValueChange={(value) => { setKinds((value as FeedbackKind[]).slice(-1)); setPage(1) }}
              aria-label="Filter by kind"
            >
              {KINDS.filter((k) => k.id !== 'other' || data?.kinds.other).map((k) => {
                const Icon = k.icon
                return (
                  <ToggleGroupItem key={k.id} value={k.id} className="gap-1.5 rounded-full px-3">
                    <Icon className={k.tone} />
                    {FEEDBACK_KIND_LABEL[k.id]}
                  </ToggleGroupItem>
                )
              })}
            </ToggleGroup>
          </div>

          {!data ? (
            <Card className="border border-border/80 p-0">
              <div className="flex flex-col divide-y divide-border/70">
                {[0, 1, 2, 3, 4].map((i) => (
                  <div key={i} className="flex items-center gap-3 p-4">
                    <Skeleton className="size-9 rounded-full" />
                    <div className="flex flex-1 flex-col gap-2">
                      <Skeleton className="h-4 w-48" />
                      <Skeleton className="h-4 w-full" />
                    </div>
                  </div>
                ))}
              </div>
            </Card>
          ) : items.length === 0 ? (
            <Empty className="rounded-2xl border border-dashed py-16">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <MessageSquareDashedIcon />
                </EmptyMedia>
                <EmptyTitle>{tab === 'new' ? 'Inbox zero' : 'Nothing here'}</EmptyTitle>
                <EmptyDescription>
                  {tab === 'new'
                    ? 'Every note has been reviewed. New feedback from the app lands here.'
                    : 'No feedback matches this view.'}
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <Card className="overflow-hidden border border-border/80 p-0">
              <ul className="divide-y divide-border/70">
                {items.map((item) => {
                  const who = item.user.name || item.user.email || 'Unknown user'
                  const k = KIND[item.kind]
                  const KindIcon = k.icon
                  const primary = PRIMARY_MOVE[item.status]
                  const PrimaryIcon = primary.icon
                  const active = selectedId === item.id

                  return (
                    <li
                      key={item.id}
                      onClick={() => setSelectedId(item.id)}
                      className={cn(
                        'group flex cursor-pointer items-start gap-3.5 px-5 py-4 transition-colors hover:bg-muted/40',
                        active && 'bg-muted/60',
                        item.status === 'done' && 'opacity-75',
                      )}
                    >
                      <Avatar size="sm" className="mt-0.5 shrink-0">
                        <AvatarFallback>{initialsOf(who)}</AvatarFallback>
                      </Avatar>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="truncate text-sm font-medium">{who}</span>
                          {item.status === 'new' && (
                            <span className="size-2 shrink-0 rounded-full bg-primary" aria-label="Unread" />
                          )}
                          {item.church && (
                            <span className="truncate text-xs text-muted-foreground">· {item.church.name}</span>
                          )}
                          <span className="ml-auto shrink-0 text-xs text-muted-foreground" title={formatDateTime(item.createdAt)}>
                            {ago(item.createdAt)}
                          </span>
                        </div>
                        <p className="mt-1 line-clamp-2 text-sm leading-relaxed text-muted-foreground group-hover:text-foreground/90">
                          {item.message}
                        </p>
                        <div className="mt-2.5 flex flex-wrap items-center gap-2">
                          <Badge variant="outline" className="gap-1">
                            <KindIcon className={k.tone} />
                            {FEEDBACK_KIND_LABEL[item.kind]}
                          </Badge>
                          <span className="text-xs text-muted-foreground">
                            v{item.appVersion || '?'} · {OS_NAMES[item.os] ?? item.os}
                          </span>
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-1 self-center" onClick={(e) => e.stopPropagation()}>
                        <Button
                          size="sm"
                          variant="ghost"
                          className="hidden sm:inline-flex"
                          onClick={() => void move(item, primary.to)}
                        >
                          <PrimaryIcon data-icon="inline-start" />
                          {primary.label}
                        </Button>
                        <ChevronRightIcon className="size-4 text-muted-foreground" />
                      </div>
                    </li>
                  )
                })}
              </ul>
            </Card>
          )}

          {data && data.total > data.pageSize && (
            <Pager page={data.page} pageSize={data.pageSize} total={data.total} onPage={setPage} />
          )}
        </div>

        <aside className="flex flex-col gap-6">
          <WeekCard data={data} />

          <Card className="border border-border/80">
            <CardHeader>
              <CardTitle className="text-base">By kind</CardTitle>
              <CardDescription>All feedback so far</CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              {KINDS.map((k) => {
                const Icon = k.icon
                const n = data?.kinds[k.id] ?? 0
                return (
                  <div key={k.id} className="flex flex-col gap-1.5">
                    <div className="flex items-center gap-2 text-sm">
                      <Icon className={cn('size-4', k.tone)} />
                      <span>{FEEDBACK_KIND_LABEL[k.id]}</span>
                      <span className="ml-auto tabular-nums text-muted-foreground">{n}</span>
                    </div>
                    <Progress value={kindsTotal ? (n / kindsTotal) * 100 : 0} className={cn('h-1.5', k.bar)} />
                  </div>
                )
              })}
            </CardContent>
          </Card>
        </aside>
      </div>

      <Sheet open={selected !== null} onOpenChange={(open) => !open && setSelectedId(null)}>
        <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-lg">
          {selected && (() => {
            const who = selected.user.name || selected.user.email || 'Unknown user'
            const k = KIND[selected.kind]
            const KindIcon = k.icon
            const hasPrev = selectedIndex > 0
            const hasNext = selectedIndex < items.length - 1

            return (
              <>
                <SheetHeader className="border-b border-border px-6 py-4">
                  <div className="flex items-center justify-between gap-2 pr-8">
                    <div className="flex items-center gap-1.5">
                      <Button
                        size="icon-sm"
                        variant="outline"
                        disabled={!hasPrev}
                        aria-label="Previous note"
                        onClick={() => hasPrev && setSelectedId(items[selectedIndex - 1].id)}
                      >
                        <ChevronUpIcon />
                      </Button>
                      <Button
                        size="icon-sm"
                        variant="outline"
                        disabled={!hasNext}
                        aria-label="Next note"
                        onClick={() => hasNext && setSelectedId(items[selectedIndex + 1].id)}
                      >
                        <ChevronDownIcon />
                      </Button>
                      <span className="ml-1 text-xs tabular-nums text-muted-foreground">
                        {selectedIndex + 1} of {items.length}
                      </span>
                    </div>
                    <Badge variant="outline" className="gap-1">
                      <KindIcon className={k.tone} />
                      {FEEDBACK_KIND_LABEL[selected.kind]}
                    </Badge>
                  </div>
                  <div className="mt-3 flex items-center gap-3">
                    <Avatar>
                      <AvatarFallback>{initialsOf(who)}</AvatarFallback>
                    </Avatar>
                    <div className="min-w-0 flex-1">
                      <SheetTitle className="truncate text-base">{who}</SheetTitle>
                      <SheetDescription className="truncate">
                        {selected.user.email || 'No email'} · {formatDateTime(selected.createdAt)}
                      </SheetDescription>
                    </div>
                  </div>
                </SheetHeader>

                <div className="flex flex-1 flex-col gap-6 overflow-y-auto px-6 py-5">
                  <div className="rounded-xl border border-border/80 bg-muted/20 p-5">
                    <p className="whitespace-pre-wrap text-[15px] leading-relaxed text-foreground">
                      {selected.message}
                    </p>
                  </div>

                  <section className="flex flex-col gap-2.5">
                    <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                      Review status
                    </h3>
                    <ToggleGroup
                      variant="outline"
                      value={[selected.status]}
                      onValueChange={(next) => {
                        const target = next[next.length - 1] as FeedbackStatus | undefined
                        if (target) void move(selected, target)
                      }}
                      className="w-full"
                    >
                      <ToggleGroupItem value="new" className="flex-1 gap-1.5">
                        <InboxIcon />
                        Inbox
                      </ToggleGroupItem>
                      <ToggleGroupItem value="read" className="flex-1 gap-1.5">
                        <EyeIcon />
                        Read
                      </ToggleGroupItem>
                      <ToggleGroupItem value="done" className="flex-1 gap-1.5">
                        <CheckCheckIcon />
                        Done
                      </ToggleGroupItem>
                    </ToggleGroup>
                  </section>

                  <Separator />

                  <section className="flex flex-col gap-3">
                    <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                      Context & environment
                    </h3>
                    <dl className="grid grid-cols-2 gap-3 rounded-xl border border-border/80 bg-muted/15 p-4 text-sm">
                      <div>
                        <dt className="text-xs text-muted-foreground">Church</dt>
                        <dd className="mt-0.5 truncate font-medium">
                          {selected.church ? (
                            <Link
                              href={`/admin/churches/${selected.church.id}`}
                              className="inline-flex items-center gap-1 hover:underline"
                            >
                              <BuildingIcon className="size-3.5 text-muted-foreground" />
                              {selected.church.name}
                            </Link>
                          ) : (
                            'None'
                          )}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-xs text-muted-foreground">App version</dt>
                        <dd className="mt-0.5 font-mono text-xs font-medium">
                          Kairo {selected.appVersion || '—'}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-xs text-muted-foreground">Operating system</dt>
                        <dd className="mt-0.5 font-medium">
                          {OS_NAMES[selected.os] ?? selected.os} {selected.osVersion}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-xs text-muted-foreground">Submitted from</dt>
                        <dd className="mt-0.5 truncate font-medium">{selected.context || 'Desktop app'}</dd>
                      </div>
                    </dl>
                  </section>
                </div>

                <SheetFooter className="flex-row items-center justify-between gap-2 border-t border-border px-6 py-4">
                  <div className="flex items-center gap-2">
                    {selected.user.email && (
                      <>
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() =>
                            void navigator.clipboard
                              ?.writeText(selected.user.email)
                              .then(() => toast.success('Email copied'))
                          }
                        >
                          <CopyIcon data-icon="inline-start" />
                          Copy email
                        </Button>
                        <Button
                          size="sm"
                          variant="default"
                          render={
                            <a
                              href={`mailto:${selected.user.email}?subject=${encodeURIComponent('Your Kairo feedback')}`}
                            />
                          }
                        >
                          <MailIcon data-icon="inline-start" />
                          Reply
                        </Button>
                      </>
                    )}
                  </div>
                  {selected.status !== 'done' && (
                    <Button size="sm" variant="secondary" onClick={() => void move(selected, 'done')}>
                      <CheckIcon data-icon="inline-start" />
                      Mark done
                    </Button>
                  )}
                </SheetFooter>
              </>
            )
          })()}
        </SheetContent>
      </Sheet>
    </div>
  )
}

const WEEK_CONFIG = { count: { label: 'Notes', color: 'var(--chart-1)' } } satisfies ChartConfig

function WeekCard({ data }: { data: AdminFeedbackList | null }): React.ReactElement {
  const rows = (data?.byDay ?? []).map((d) => ({
    ...d,
    label: new Date(`${d.date}T12:00:00Z`).toLocaleDateString(undefined, { weekday: 'short' }),
  }))
  const total = rows.reduce((sum, d) => sum + d.count, 0)

  return (
    <Card className="border border-border/80">
      <CardHeader>
        <CardTitle className="text-base">This week</CardTitle>
        <CardDescription>
          {data ? `${total} ${total === 1 ? 'note' : 'notes'} in the last 7 days` : 'Loading…'}
        </CardDescription>
      </CardHeader>
      <CardContent>
        {!data ? (
          <Skeleton className="h-44 w-full rounded-lg" />
        ) : (
          <ChartContainer config={WEEK_CONFIG} className="h-44 w-full">
            <BarChart accessibilityLayer data={rows} margin={{ top: 4, left: 0, right: 0 }}>
              <XAxis dataKey="label" tickLine={false} axisLine={false} tickMargin={8} />
              <ChartTooltip cursor={false} content={<ChartTooltipContent hideLabel />} />
              <Bar dataKey="count" radius={6} minPointSize={4}>
                {rows.map((row, i) => (
                  <Cell key={row.date} fill="var(--color-count)" fillOpacity={i === rows.length - 1 ? 1 : 0.28} />
                ))}
              </Bar>
            </BarChart>
          </ChartContainer>
        )}
      </CardContent>
    </Card>
  )
}
