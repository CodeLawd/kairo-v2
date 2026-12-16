'use client'

import { useEffect, useState } from 'react'
import { ChevronLeftIcon, ChevronRightIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { TableCell, TableRow } from '@/components/ui/table'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'

/** The value, once it has stopped changing for `ms` — so search fires after typing, not per key. */
export function useDebounced<T>(value: T, ms = 300): T {
  const [settled, setSettled] = useState(value)
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms)
    return () => clearTimeout(timer)
  }, [value, ms])
  return settled
}

export function initialsOf(value: string): string {
  return (
    value
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((part) => part[0]?.toUpperCase() ?? '')
      .join('') || 'K'
  )
}

export function AdminPageHeader({
  title,
  description,
  children,
}: {
  title: string
  description?: string
  children?: React.ReactNode
}): React.ReactElement {
  return (
    <div className="flex flex-wrap items-end justify-between gap-4">
      <div className="flex min-w-0 flex-col gap-1">
        <h2 className="font-heading text-2xl font-semibold tracking-tight">{title}</h2>
        {description && <p className="text-sm text-muted-foreground">{description}</p>}
      </div>
      {children && <div className="flex flex-wrap items-center gap-2">{children}</div>}
    </div>
  )
}

export function Pager({
  page,
  pageSize,
  total,
  onPage,
}: {
  page: number
  pageSize: number
  total: number
  onPage: (page: number) => void
}): React.ReactElement {
  const pages = Math.max(1, Math.ceil(total / pageSize))
  const first = total === 0 ? 0 : (page - 1) * pageSize + 1
  const last = Math.min(total, page * pageSize)

  return (
    <div className="flex items-center justify-between gap-4 text-sm text-muted-foreground">
      <span className="tabular-nums">
        Showing <span className="font-medium text-foreground">{first}–{last}</span> of{' '}
        <span className="font-medium text-foreground">{total.toLocaleString()}</span>
      </span>
      <div className="flex items-center gap-2">
        <span className="hidden tabular-nums text-xs sm:inline">
          Page {page} of {pages}
        </span>
        <Button size="sm" variant="outline" disabled={page <= 1} onClick={() => onPage(page - 1)}>
          <ChevronLeftIcon data-icon="inline-start" />
          Previous
        </Button>
        <Button size="sm" variant="outline" disabled={page >= pages} onClick={() => onPage(page + 1)}>
          Next
          <ChevronRightIcon data-icon="inline-end" />
        </Button>
      </div>
    </div>
  )
}

/** "Last 7 / 30 / 90 days / 1 year" — built on shadcn ToggleGroup. */
export function RangePicker({
  value,
  onChange,
  ranges = [7, 30, 90, 365],
}: {
  value: number
  onChange: (days: number) => void
  ranges?: readonly number[]
}): React.ReactElement {
  return (
    <ToggleGroup
      variant="outline"
      size="sm"
      value={[String(value)]}
      onValueChange={(next) => {
        const picked = next[next.length - 1]
        if (picked) onChange(Number(picked))
      }}
      aria-label="Date range"
    >
      {ranges.map((range) => (
        <ToggleGroupItem key={range} value={String(range)} className="px-3">
          {range === 365 ? '1y' : `${range}d`}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

export function TableSkeleton({ columns, rows = 6 }: { columns: number; rows?: number }): React.ReactElement {
  return (
    <>
      {Array.from({ length: rows }).map((_, rowIndex) => (
        <TableRow key={rowIndex}>
          {Array.from({ length: columns }).map((__, colIndex) => (
            <TableCell key={colIndex} className={colIndex === 0 ? 'pl-6' : colIndex === columns - 1 ? 'pr-6' : undefined}>
              <Skeleton className="h-4 w-full max-w-[140px]" />
            </TableCell>
          ))}
        </TableRow>
      ))}
    </>
  )
}
