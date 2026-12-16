'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import {
  BuildingIcon,
  ChevronRightIcon,
  ExternalLinkIcon,
  MonitorIcon,
  SearchIcon,
} from 'lucide-react'
import { useDashboard } from '@/components/dashboard/dashboard-provider'
import { BreakdownCard, DailyChart } from '@/components/admin/admin-charts'
import { AdminPageHeader, Pager, TableSkeleton, useDebounced } from '@/components/admin/list-controls'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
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
import {
  ERROR_NAMES,
  FEATURE_NAMES,
  OS_NAMES,
  formatDate,
  formatDay,
  type AdminChurch,
  type AdminUsageChurchDetail,
  type Page,
} from '@/lib/admin'

export default function AdminChurchesPage(): React.ReactElement {
  const { request } = useDashboard()
  const [query, setQuery] = useState('')
  const [page, setPage] = useState(1)
  const [data, setData] = useState<Page<AdminChurch> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [selected, setSelected] = useState<AdminChurch | null>(null)
  const [detail, setDetail] = useState<AdminUsageChurchDetail | null>(null)
  const [detailLoading, setDetailLoading] = useState(false)
  const q = useDebounced(query)

  useEffect(() => {
    request<Page<AdminChurch>>(`/v1/admin/churches?q=${encodeURIComponent(q)}&page=${page}`)
      .then((result) => {
        setData(result)
        setError(null)
      })
      .catch((failure: Error) => setError(failure.message))
  }, [request, q, page])

  useEffect(() => {
    if (!selected) {
      setDetail(null)
      return
    }
    let cancelled = false
    setDetailLoading(true)
    request<AdminUsageChurchDetail>(`/v1/admin/usage/churches/${encodeURIComponent(selected.id)}?days=30`)
      .then((result) => {
        if (!cancelled) setDetail(result)
      })
      .catch(() => {
        if (!cancelled) setDetail(null)
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [request, selected])

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
      <AdminPageHeader
        title="Churches"
        description="Registered organizations, desktop installs, and sermon recap activity."
      >
        {data && (
          <Badge variant="secondary" className="h-7 px-2.5 tabular-nums">
            {data.total.toLocaleString()} total
          </Badge>
        )}
      </AdminPageHeader>

      <InputGroup className="w-full sm:max-w-sm">
        <InputGroupAddon>
          <SearchIcon />
        </InputGroupAddon>
        <InputGroupInput
          placeholder="Search churches..."
          value={query}
          onChange={(event) => {
            setQuery(event.target.value)
            setPage(1)
          }}
        />
      </InputGroup>

      {error && <p className="text-sm text-destructive">{error}</p>}

      <Card className="overflow-hidden border border-border/80 p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-6">Church</TableHead>
              <TableHead>Owner</TableHead>
              <TableHead className="text-right">Members</TableHead>
              <TableHead className="text-right">Recaps</TableHead>
              <TableHead>Last active</TableHead>
              <TableHead>App</TableHead>
              <TableHead>Created</TableHead>
              <TableHead className="w-10 pr-6" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {!data ? (
              <TableSkeleton columns={8} rows={8} />
            ) : data.items.length === 0 ? (
              <TableRow>
                <TableCell colSpan={8} className="p-0">
                  <Empty className="py-16">
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <BuildingIcon />
                      </EmptyMedia>
                      <EmptyTitle>No churches found</EmptyTitle>
                      <EmptyDescription>
                        {query ? `No churches match "${query}".` : 'Registered churches will appear here.'}
                      </EmptyDescription>
                    </EmptyHeader>
                  </Empty>
                </TableCell>
              </TableRow>
            ) : (
              data.items.map((church) => (
                <TableRow
                  key={church.id}
                  data-state={selected?.id === church.id ? 'selected' : undefined}
                  className="cursor-pointer"
                  onClick={() => setSelected(church)}
                >
                  <TableCell className="pl-6">
                    <div className="font-medium">{church.name}</div>
                    {church.timezone && <div className="text-xs text-muted-foreground">{church.timezone}</div>}
                  </TableCell>
                  <TableCell className="text-sm">
                    {church.owner ? (
                      <>
                        <div>{church.owner.name}</div>
                        <div className="text-xs text-muted-foreground">{church.owner.email}</div>
                      </>
                    ) : (
                      <span className="text-muted-foreground">—</span>
                    )}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">{church.members}</TableCell>
                  <TableCell className="text-right tabular-nums">{church.sermons}</TableCell>
                  <TableCell className="text-sm text-muted-foreground">{formatDay(church.lastActive)}</TableCell>
                  <TableCell className="font-mono text-xs text-muted-foreground">
                    {church.appVersion ?? '—'}
                  </TableCell>
                  <TableCell className="text-sm text-muted-foreground">{formatDate(church.createdAt)}</TableCell>
                  <TableCell className="pr-6 text-right text-muted-foreground">
                    <ChevronRightIcon className="size-4" />
                  </TableCell>
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </Card>

      {data && data.total > 0 && (
        <Pager page={data.page} pageSize={data.pageSize} total={data.total} onPage={setPage} />
      )}

      <Sheet open={selected !== null} onOpenChange={(open) => !open && setSelected(null)}>
        <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-xl">
          {selected && (
            <>
              <SheetHeader className="border-b border-border px-6 py-5">
                <SheetTitle className="pr-8">{selected.name}</SheetTitle>
                <SheetDescription>
                  {selected.owner ? `${selected.owner.name} · ${selected.owner.email}` : 'No owner assigned'}
                  {selected.timezone ? ` · ${selected.timezone}` : ''}
                </SheetDescription>
              </SheetHeader>

              <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
                <dl className="grid grid-cols-3 gap-3 rounded-xl border border-border/80 bg-muted/20 p-4 text-sm">
                  <div>
                    <dt className="text-xs text-muted-foreground">Members</dt>
                    <dd className="mt-0.5 text-lg font-semibold tabular-nums">{selected.members}</dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">Recaps</dt>
                    <dd className="mt-0.5 text-lg font-semibold tabular-nums">{selected.sermons}</dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">Last active</dt>
                    <dd className="mt-0.5 text-sm font-medium">{formatDay(selected.lastActive)}</dd>
                  </div>
                </dl>

                <DailyChart
                  title="30-day activity"
                  description="Actions recorded in Kairo each day"
                  data={detail?.activity ?? []}
                  unit="Actions"
                  loading={detailLoading}
                  chartClassName="h-40 w-full"
                />

                <section className="flex flex-col gap-2.5">
                  <div className="flex items-center justify-between">
                    <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                      Desktop computers
                    </h3>
                    {detail && (
                      <Badge variant="secondary" className="tabular-nums">
                        {detail.installs.length}
                      </Badge>
                    )}
                  </div>
                  {detailLoading ? (
                    <Skeleton className="h-24 w-full rounded-xl" />
                  ) : !detail || detail.installs.length === 0 ? (
                    <p className="rounded-xl border border-dashed p-4 text-sm text-muted-foreground">
                      No desktop install has reported telemetry yet.
                    </p>
                  ) : (
                    <ul className="divide-y divide-border/70 rounded-xl border border-border/80">
                      {detail.installs.map((install) => {
                        const s = install.system
                        const setup = [
                          Number(s.screens) > 0 && `${s.screens} screen${Number(s.screens) === 1 ? '' : 's'}`,
                          Number(s.ndiOutputs) > 0 && 'NDI',
                          s.propresenter === true && 'ProPresenter',
                          s.transcription === true && 'Transcription',
                          s.automation === true && 'Automation',
                        ].filter(Boolean) as string[]

                        return (
                          <li key={install.installId} className="flex flex-col gap-2 px-4 py-3 text-sm">
                            <div className="flex items-center justify-between gap-2">
                              <span className="flex items-center gap-2 font-medium">
                                <MonitorIcon className="size-3.5 text-muted-foreground" />
                                {OS_NAMES[String(s.os)] ?? String(s.os || 'Unknown')} {String(s.osVersion ?? '')}
                              </span>
                              <span className="font-mono text-xs text-muted-foreground">
                                v{String(s.appVersion || '—')}
                              </span>
                            </div>
                            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                              <span>
                                {String(s.arch ?? '')}
                                {s.memoryGb ? ` · ${s.memoryGb} GB` : ''}
                              </span>
                              <span>Last active {formatDay(install.lastActive)}</span>
                            </div>
                            {setup.length > 0 && (
                              <div className="flex flex-wrap gap-1">
                                {setup.map((item) => (
                                  <Badge key={item} variant="secondary" className="text-[11px]">
                                    {item}
                                  </Badge>
                                ))}
                              </div>
                            )}
                          </li>
                        )
                      })}
                    </ul>
                  )}
                </section>

                <div className="grid gap-4 sm:grid-cols-2">
                  <BreakdownCard
                    title="Top features"
                    rows={(detail?.features ?? []).slice(0, 6)}
                    names={FEATURE_NAMES}
                    loading={detailLoading}
                  />
                  <BreakdownCard
                    title="Errors"
                    rows={(detail?.errors ?? []).slice(0, 6)}
                    names={ERROR_NAMES}
                    loading={detailLoading}
                  />
                </div>
              </div>

              <SheetFooter className="flex-row items-center justify-between gap-2 border-t border-border px-6 py-4">
                <Button variant="outline" size="sm" render={<Link href={`/admin/churches/${selected.id}`} />}>
                  <ExternalLinkIcon data-icon="inline-start" />
                  Open full page
                </Button>
                <Button variant="ghost" size="sm" onClick={() => setSelected(null)}>
                  Close
                </Button>
              </SheetFooter>
            </>
          )}
        </SheetContent>
      </Sheet>
    </div>
  )
}
