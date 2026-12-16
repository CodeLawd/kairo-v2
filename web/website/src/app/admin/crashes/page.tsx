'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import {
  AlertOctagonIcon,
  BugIcon,
  ChevronRightIcon,
  CopyIcon,
  ExternalLinkIcon,
  MonitorIcon,
  TerminalIcon,
  UsersIcon,
} from 'lucide-react'
import { toast } from 'sonner'
import { useDashboard } from '@/components/dashboard/dashboard-provider'
import { DailyChart, StatCard } from '@/components/admin/admin-charts'
import { AdminPageHeader, Pager, RangePicker, TableSkeleton } from '@/components/admin/list-controls'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { Skeleton } from '@/components/ui/skeleton'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import {
  OS_NAMES,
  crashProcessName,
  crashSystemName,
  formatDateTime,
  type AdminCrashDetail,
  type AdminCrashes,
  type AdminCrashSummary,
} from '@/lib/admin'

/**
 * Crash summaries the desktop app sent, with a slide-over Crash Inspector drawer
 * so admins can inspect errors, logs, and affected machines without losing filters.
 */
export default function AdminCrashesPage(): React.ReactElement {
  const { request } = useDashboard()
  const [days, setDays] = useState(30)
  const [version, setVersion] = useState('')
  const [page, setPage] = useState(1)
  const [view, setView] = useState<'groups' | 'reports'>('groups')
  const [summary, setSummary] = useState<AdminCrashSummary | null>(null)
  const [data, setData] = useState<AdminCrashes | null>(null)
  const [error, setError] = useState<string | null>(null)

  const [inspectId, setInspectId] = useState<string | null>(null)
  const [detail, setDetail] = useState<AdminCrashDetail | null>(null)
  const [detailLoading, setDetailLoading] = useState(false)
  const [detailError, setDetailError] = useState<string | null>(null)

  useEffect(() => {
    request<AdminCrashSummary>('/v1/admin/crashes/summary')
      .then(setSummary)
      .catch((failure: Error) => setError(failure.message))
  }, [request])

  useEffect(() => {
    request<AdminCrashes>(
      `/v1/admin/crashes?days=${days}&page=${page}${version ? `&version=${encodeURIComponent(version)}` : ''}`,
    )
      .then((result) => {
        setData(result)
        setError(null)
      })
      .catch((failure: Error) => setError(failure.message))
  }, [request, days, version, page])

  useEffect(() => {
    if (!inspectId) {
      setDetail(null)
      setDetailError(null)
      return
    }
    let cancelled = false
    setDetailLoading(true)
    setDetailError(null)
    request<AdminCrashDetail>(`/v1/admin/crashes/${encodeURIComponent(inspectId)}`)
      .then((result) => {
        if (!cancelled) setDetail(result)
      })
      .catch((failure: Error) => {
        if (!cancelled) setDetailError(failure.message)
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [request, inspectId])

  const loading = !summary
  const gpuEntries = Object.entries(detail?.system?.gpu ?? {})

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
      <AdminPageHeader
        title="Crashes"
        description="Desktop crash telemetry grouped by failure mode, with logs and affected devices."
      >
        <select
          className="h-8 rounded-md border border-input bg-background px-2.5 text-sm"
          value={version}
          aria-label="App version"
          onChange={(event) => {
            setVersion(event.target.value)
            setPage(1)
          }}
        >
          <option value="">All versions</option>
          {data?.versions.map((v) => (
            <option key={v} value={v}>
              v{v}
            </option>
          ))}
        </select>
        <RangePicker
          value={days}
          onChange={(next) => {
            setDays(next)
            setPage(1)
          }}
          ranges={[7, 30, 90]}
        />
      </AdminPageHeader>

      {error && <p className="text-sm text-destructive">{error}</p>}

      <div className="grid gap-4 @xl/main:grid-cols-2 @4xl/main:grid-cols-4">
        <StatCard
          label="Crashes (30d)"
          icon={BugIcon}
          value={summary?.crashes}
          detail={summary && `${summary.reports} report${summary.reports === 1 ? '' : 's'} received`}
          tone="destructive"
          loading={loading}
        />
        <StatCard
          label="Users affected"
          icon={UsersIcon}
          value={summary?.users}
          detail={summary && `Across ${summary.churches} church${summary.churches === 1 ? '' : 'es'}`}
          loading={loading}
        />
        <StatCard
          label="Computers affected"
          icon={MonitorIcon}
          value={summary?.installs}
          detail="Unique desktop installations"
          loading={loading}
        />
        <StatCard
          label="Top crash"
          icon={AlertOctagonIcon}
          value={summary ? (summary.top?.crashes ?? 0) : undefined}
          detail={
            summary?.top
              ? `${summary.top.kind === 'renderer' ? 'Window' : 'Helper'} ${summary.top.reason} · ${OS_NAMES[summary.top.os] ?? summary.top.os}`
              : summary && 'No crashes recorded'
          }
          loading={loading}
        />
      </div>

      <DailyChart
        title="Crash volume"
        description="Crashes per day over the last 30 days"
        data={summary?.byDay ?? []}
        unit="Crashes"
        color="var(--destructive)"
        loading={loading}
      />

      <Tabs value={view} onValueChange={(v) => setView(v as 'groups' | 'reports')} className="gap-4">
        <TabsList className="w-fit">
          <TabsTrigger value="groups" className="gap-2">
            Commonest crashes
            {data && (
              <Badge variant="secondary" className="h-5 px-1.5 tabular-nums">
                {data.groups.length}
              </Badge>
            )}
          </TabsTrigger>
          <TabsTrigger value="reports" className="gap-2">
            All reports
            {data && (
              <Badge variant="secondary" className="h-5 px-1.5 tabular-nums">
                {data.total}
              </Badge>
            )}
          </TabsTrigger>
        </TabsList>

        <TabsContent value="groups">
          <Card className="overflow-hidden border border-border/80 p-0">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="pl-6">Crash signature</TableHead>
                  <TableHead className="text-right">Crashes</TableHead>
                  <TableHead className="text-right">Users</TableHead>
                  <TableHead className="text-right">Computers</TableHead>
                  <TableHead>Systems</TableHead>
                  <TableHead>Versions</TableHead>
                  <TableHead>Latest</TableHead>
                  <TableHead className="w-10 pr-6" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {!data ? (
                  <TableSkeleton columns={8} rows={6} />
                ) : data.groups.length === 0 ? (
                  <TableRow>
                    <TableCell colSpan={8} className="p-0">
                      <Empty className="py-16">
                        <EmptyHeader>
                          <EmptyMedia variant="icon">
                            <BugIcon />
                          </EmptyMedia>
                          <EmptyTitle>No crashes reported</EmptyTitle>
                          <EmptyDescription>No desktop crashes occurred in the selected period.</EmptyDescription>
                        </EmptyHeader>
                      </Empty>
                    </TableCell>
                  </TableRow>
                ) : (
                  data.groups.map((group) => (
                    <TableRow
                      key={`${group.kind}-${group.reason}-${group.exitCode}-${group.os}`}
                      data-state={inspectId === group.latestId ? 'selected' : undefined}
                      className="cursor-pointer"
                      onClick={() => setInspectId(group.latestId)}
                    >
                      <TableCell className="pl-6">
                        <div className="font-medium">
                          {group.kind === 'renderer' ? 'Window' : 'Helper process'} · {group.reason}
                        </div>
                        <div className="text-xs tabular-nums text-muted-foreground">
                          {OS_NAMES[group.os] ?? (group.os || '—')} · exit {group.exitCode}
                        </div>
                      </TableCell>
                      <TableCell className="text-right font-medium tabular-nums">{group.crashes}</TableCell>
                      <TableCell className="text-right tabular-nums">{group.users}</TableCell>
                      <TableCell className="text-right tabular-nums">{group.installs}</TableCell>
                      <TableCell className="text-xs text-muted-foreground">
                        {group.systems.slice(0, 2).map((system) => (
                          <div key={system}>{system}</div>
                        ))}
                        {group.systems.length > 2 && <div>+{group.systems.length - 2} more</div>}
                      </TableCell>
                      <TableCell className="text-xs text-muted-foreground">
                        {group.versions.join(', ') || '—'}
                      </TableCell>
                      <TableCell className="text-xs text-muted-foreground">{formatDateTime(group.lastAt)}</TableCell>
                      <TableCell className="pr-6 text-right text-muted-foreground">
                        <ChevronRightIcon className="size-4" />
                      </TableCell>
                    </TableRow>
                  ))
                )}
              </TableBody>
            </Table>
          </Card>
        </TabsContent>

        <TabsContent value="reports" className="flex flex-col gap-4">
          <Card className="overflow-hidden border border-border/80 p-0">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="pl-6">When</TableHead>
                  <TableHead>User</TableHead>
                  <TableHead>Process & reason</TableHead>
                  <TableHead className="text-right">Times</TableHead>
                  <TableHead>System</TableHead>
                  <TableHead>App</TableHead>
                  <TableHead className="w-10 pr-6" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {!data ? (
                  <TableSkeleton columns={7} rows={6} />
                ) : data.items.length === 0 ? (
                  <TableRow>
                    <TableCell colSpan={7} className="p-0">
                      <Empty className="py-16">
                        <EmptyHeader>
                          <EmptyMedia variant="icon">
                            <BugIcon />
                          </EmptyMedia>
                          <EmptyTitle>No reports in this window</EmptyTitle>
                          <EmptyDescription>Try widening the date range or clearing the version filter.</EmptyDescription>
                        </EmptyHeader>
                      </Empty>
                    </TableCell>
                  </TableRow>
                ) : (
                  data.items.map((crash) => (
                    <TableRow
                      key={crash.id}
                      data-state={inspectId === crash.id ? 'selected' : undefined}
                      className="cursor-pointer"
                      onClick={() => setInspectId(crash.id)}
                    >
                      <TableCell className="pl-6 text-sm font-medium">{formatDateTime(crash.lastAt)}</TableCell>
                      <TableCell className="text-sm">
                        <div className="font-medium">{crash.user.name}</div>
                        <div className="text-xs text-muted-foreground">
                          {crash.church ? crash.church.name : crash.user.email}
                        </div>
                      </TableCell>
                      <TableCell className="text-sm">
                        <div>{crashProcessName(crash)}</div>
                        <div className="text-xs tabular-nums text-muted-foreground">
                          {crash.reason} · exit {crash.exitCode}
                        </div>
                      </TableCell>
                      <TableCell className="text-right font-medium tabular-nums">{crash.count}</TableCell>
                      <TableCell className="text-xs text-muted-foreground">{crashSystemName(crash)}</TableCell>
                      <TableCell className="font-mono text-xs text-muted-foreground">
                        {crash.appVersion || '—'}
                      </TableCell>
                      <TableCell className="pr-6 text-right text-muted-foreground">
                        <ChevronRightIcon className="size-4" />
                      </TableCell>
                    </TableRow>
                  ))
                )}
              </TableBody>
            </Table>
          </Card>

          {data && data.total > data.pageSize && (
            <Pager page={data.page} pageSize={data.pageSize} total={data.total} onPage={setPage} />
          )}
        </TabsContent>
      </Tabs>

      <Sheet open={inspectId !== null} onOpenChange={(open) => !open && setInspectId(null)}>
        <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-xl">
          <SheetHeader className="border-b border-border px-6 py-5">
            <SheetTitle className="pr-8">
              {detail ? `${crashProcessName(detail)} · ${detail.reason}` : 'Crash report'}
            </SheetTitle>
            <SheetDescription>
              {detail
                ? `${detail.user.name}${detail.church ? ` · ${detail.church.name}` : ''} · ${
                    detail.count === 1
                      ? formatDateTime(detail.firstAt)
                      : `${detail.count} times (${formatDateTime(detail.firstAt)} – ${formatDateTime(detail.lastAt)})`
                  }`
                : 'Loading crash telemetry…'}
            </SheetDescription>
          </SheetHeader>

          <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
            {detailLoading ? (
              <div className="flex flex-col gap-4">
                <Skeleton className="h-28 w-full rounded-xl" />
                <Skeleton className="h-64 w-full rounded-xl" />
              </div>
            ) : detailError ? (
              <p className="text-sm text-destructive">{detailError}</p>
            ) : detail ? (
              <>
                <dl className="grid grid-cols-2 gap-3 rounded-xl border border-border/80 bg-muted/20 p-4 text-sm sm:grid-cols-3">
                  <div>
                    <dt className="text-xs text-muted-foreground">Exit code</dt>
                    <dd className="mt-0.5 font-mono font-medium">{detail.exitCode}</dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">App version</dt>
                    <dd className="mt-0.5 font-mono font-medium">{detail.appVersion || '—'}</dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">Electron</dt>
                    <dd className="mt-0.5 font-mono font-medium">{String(detail.system?.electronVersion ?? '—')}</dd>
                  </div>
                  <div className="col-span-2">
                    <dt className="text-xs text-muted-foreground">System</dt>
                    <dd className="mt-0.5 font-medium">
                      {OS_NAMES[detail.os] ?? detail.os} {String(detail.system?.osVersion ?? '')} ·{' '}
                      {String(detail.system?.arch ?? '')}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">Memory</dt>
                    <dd className="mt-0.5 font-medium">
                      {detail.system?.memoryGb ? `${String(detail.system.memoryGb)} GB` : '—'}
                    </dd>
                  </div>
                </dl>

                <Tabs defaultValue="errors" className="flex flex-1 flex-col gap-3">
                  <TabsList className="w-fit">
                    <TabsTrigger value="errors">
                      Errors ({detail.errors.length})
                    </TabsTrigger>
                    <TabsTrigger value="log">App log</TabsTrigger>
                    <TabsTrigger value="affected">
                      Affected ({detail.affected.length})
                    </TabsTrigger>
                    {gpuEntries.length > 0 && <TabsTrigger value="gpu">GPU</TabsTrigger>}
                  </TabsList>

                  <TabsContent value="errors" className="flex flex-col gap-2">
                    {detail.errors.length === 0 ? (
                      <p className="rounded-xl border border-dashed p-6 text-center text-sm text-muted-foreground">
                        No script errors were logged before the crash.
                      </p>
                    ) : (
                      <>
                        <div className="flex justify-end">
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() =>
                              void navigator.clipboard
                                ?.writeText(detail.errors.join('\n'))
                                .then(() => toast.success('Errors copied'))
                            }
                          >
                            <CopyIcon data-icon="inline-start" />
                            Copy errors
                          </Button>
                        </div>
                        <pre className="max-h-96 overflow-auto whitespace-pre-wrap rounded-xl border border-border/80 bg-muted/30 p-3.5 font-mono text-xs leading-relaxed">
                          {detail.errors.join('\n')}
                        </pre>
                      </>
                    )}
                  </TabsContent>

                  <TabsContent value="log" className="flex flex-col gap-2">
                    <div className="flex items-center justify-between gap-2">
                      <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                        <TerminalIcon className="size-3.5" />
                        Tail of desktop log at crash time
                      </span>
                      {detail.log && (
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() =>
                            void navigator.clipboard
                              ?.writeText(detail.log)
                              .then(() => toast.success('Log copied'))
                          }
                        >
                          <CopyIcon data-icon="inline-start" />
                          Copy log
                        </Button>
                      )}
                    </div>
                    <pre className="max-h-[28rem] overflow-auto rounded-xl border border-border/80 bg-muted/30 p-3.5 font-mono text-xs leading-relaxed">
                      {detail.log || 'No log was attached to this report.'}
                    </pre>
                  </TabsContent>

                  <TabsContent value="affected">
                    <ul className="divide-y divide-border/70 rounded-xl border border-border/80">
                      {detail.affected.map((other) => (
                        <li key={other.id}>
                          <button
                            type="button"
                            onClick={() => setInspectId(other.id)}
                            className={`flex w-full items-center justify-between gap-3 px-4 py-3 text-left text-sm transition-colors hover:bg-muted/40 ${
                              other.id === detail.id ? 'bg-muted/50' : ''
                            }`}
                          >
                            <div className="min-w-0">
                              <div className="truncate font-medium">{other.user.name}</div>
                              <div className="truncate text-xs text-muted-foreground">
                                {other.church?.name ?? other.user.email} · {crashSystemName(other)}
                              </div>
                            </div>
                            <div className="shrink-0 text-right">
                              <Badge variant="outline" className="tabular-nums">
                                {other.count}×
                              </Badge>
                              <div className="mt-1 text-xs text-muted-foreground">
                                {formatDateTime(other.lastAt)}
                              </div>
                            </div>
                          </button>
                        </li>
                      ))}
                    </ul>
                  </TabsContent>

                  {gpuEntries.length > 0 && (
                    <TabsContent value="gpu">
                      <dl className="divide-y divide-border/70 rounded-xl border border-border/80 text-xs">
                        {gpuEntries.map(([key, value]) => (
                          <div key={key} className="flex items-center justify-between gap-4 px-4 py-2.5">
                            <dt className="truncate text-muted-foreground">{key}</dt>
                            <dd className="shrink-0 font-mono">{value}</dd>
                          </div>
                        ))}
                      </dl>
                    </TabsContent>
                  )}
                </Tabs>
              </>
            ) : null}
          </div>

          <SheetFooter className="flex-row items-center justify-between gap-2 border-t border-border px-6 py-4">
            {inspectId && (
              <Button variant="outline" size="sm" render={<Link href={`/admin/crashes/${inspectId}`} />}>
                <ExternalLinkIcon data-icon="inline-start" />
                Open full page
              </Button>
            )}
            <Button variant="ghost" size="sm" onClick={() => setInspectId(null)}>
              Close
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    </div>
  )
}
