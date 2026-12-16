'use client'

import { useCallback, useEffect, useState } from 'react'
import Link from 'next/link'
import {
  BuildingIcon,
  CheckCircle2Icon,
  ChevronRightIcon,
  CopyIcon,
  EllipsisIcon,
  ExternalLinkIcon,
  MailIcon,
  SearchIcon,
  ShieldAlertIcon,
  ShieldCheckIcon,
  UserCheckIcon,
  UserXIcon,
  UsersIcon,
} from 'lucide-react'
import { toast } from 'sonner'
import { useDashboard } from '@/components/dashboard/dashboard-provider'
import {
  AdminPageHeader,
  Pager,
  TableSkeleton,
  initialsOf,
  useDebounced,
} from '@/components/admin/list-controls'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { Separator } from '@/components/ui/separator'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { formatDate, formatRelative, ROLE_NAMES, type AdminUser, type Page } from '@/lib/admin'

function StatusBadge({ user }: { user: AdminUser }): React.ReactElement {
  if (user.status === 'disabled') return <Badge variant="destructive">Disabled</Badge>
  if (user.verified) return <Badge variant="secondary">Active</Badge>
  return <Badge variant="outline">Unverified</Badge>
}

export default function AdminUsersPage(): React.ReactElement {
  const { request, session } = useDashboard()
  const isSuperadmin = session.user.platformRole === 'superadmin'
  const [query, setQuery] = useState('')
  const [page, setPage] = useState(1)
  const [data, setData] = useState<Page<AdminUser> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [confirmDisable, setConfirmDisable] = useState(false)
  const q = useDebounced(query)

  const load = useCallback(async (): Promise<void> => {
    try {
      setData(await request<Page<AdminUser>>(`/v1/admin/users?q=${encodeURIComponent(q)}&page=${page}`))
      setError(null)
    } catch (failure) {
      setError((failure as Error).message)
    }
  }, [request, q, page])

  useEffect(() => {
    void load()
  }, [load])

  const selectedUser = data?.items.find((u) => u.id === selectedId) ?? null

  useEffect(() => {
    setConfirmDisable(false)
  }, [selectedId])

  const setStatus = async (user: AdminUser, status: AdminUser['status']): Promise<void> => {
    setBusyId(user.id)
    try {
      await request(`/v1/admin/users/${user.id}`, { method: 'PATCH', body: { status } })
      toast.success(status === 'disabled' ? `${user.name || user.email} disabled.` : `${user.name || user.email} re-enabled.`)
      setConfirmDisable(false)
      await load()
    } catch (failure) {
      const msg = (failure as Error).message
      setError(msg)
      toast.error(msg)
    } finally {
      setBusyId(null)
    }
  }

  const toggleAdmin = async (user: AdminUser): Promise<void> => {
    setBusyId(user.id)
    try {
      if (user.platformRole === 'admin') {
        await request(`/v1/admin/admins/${user.id}`, { method: 'DELETE' })
        toast.success(`Removed admin access from ${user.name || user.email}.`)
      } else {
        await request('/v1/admin/admins', { method: 'POST', body: { email: user.email } })
        toast.success(`${user.name || user.email} is now an admin.`)
      }
      await load()
    } catch (failure) {
      const msg = (failure as Error).message
      setError(msg)
      toast.error(msg)
    } finally {
      setBusyId(null)
    }
  }

  const copyText = (value: string, label: string): void => {
    void navigator.clipboard?.writeText(value).then(() => toast.success(`${label} copied`))
  }

  // Superadmins are config-held and untouchable; admins only by a superadmin.
  const canDisable = (user: AdminUser): boolean =>
    user.id !== session.user.id &&
    user.platformRole !== 'superadmin' &&
    (user.platformRole !== 'admin' || isSuperadmin)

  const canToggleAdmin = (user: AdminUser): boolean =>
    isSuperadmin && user.platformRole !== 'superadmin' && user.status === 'active'

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
      <AdminPageHeader
        title="Users"
        description="Search accounts, inspect church memberships, and manage platform access."
      >
        {data && (
          <Badge variant="secondary" className="h-7 px-2.5 tabular-nums">
            {data.total.toLocaleString()} total
          </Badge>
        )}
      </AdminPageHeader>

      <div className="flex flex-wrap items-center justify-between gap-3">
        <InputGroup className="w-full sm:max-w-sm">
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput
            placeholder="Search by name or email..."
            value={query}
            onChange={(event) => {
              setQuery(event.target.value)
              setPage(1)
            }}
          />
        </InputGroup>
      </div>

      {error && <p className="text-sm text-destructive">{error}</p>}

      <Card className="overflow-hidden border border-border/80 p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-6">User</TableHead>
              <TableHead>Churches</TableHead>
              <TableHead>Joined</TableHead>
              <TableHead>Last sign-in</TableHead>
              <TableHead>Status</TableHead>
              <TableHead className="w-20 pr-6 text-right" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {!data ? (
              <TableSkeleton columns={6} rows={8} />
            ) : data.items.length === 0 ? (
              <TableRow>
                <TableCell colSpan={6} className="p-0">
                  <Empty className="py-16">
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <UsersIcon />
                      </EmptyMedia>
                      <EmptyTitle>No users found</EmptyTitle>
                      <EmptyDescription>
                        {query ? `No accounts match "${query}".` : 'Registered accounts will appear here.'}
                      </EmptyDescription>
                    </EmptyHeader>
                  </Empty>
                </TableCell>
              </TableRow>
            ) : (
              data.items.map((user) => (
                <TableRow
                  key={user.id}
                  data-state={selectedId === user.id ? 'selected' : undefined}
                  className="cursor-pointer"
                  onClick={() => setSelectedId(user.id)}
                >
                  <TableCell className="pl-6">
                    <div className="flex items-center gap-3">
                      <Avatar size="sm">
                        <AvatarFallback>{initialsOf(user.name || user.email)}</AvatarFallback>
                      </Avatar>
                      <div className="min-w-0">
                        <div className="truncate font-medium">{user.name || 'Unnamed user'}</div>
                        <div className="truncate text-xs text-muted-foreground">
                          {user.email} · {user.signIn === 'google' ? 'Google' : 'Email'}
                        </div>
                      </div>
                    </div>
                  </TableCell>
                  <TableCell className="max-w-[240px]">
                    {user.churches.length === 0 ? (
                      <span className="text-muted-foreground">—</span>
                    ) : (
                      <div className="flex flex-wrap items-center gap-1">
                        {user.churches.slice(0, 2).map((church) => (
                          <Badge key={church.id} variant="outline" className="max-w-[160px] truncate font-normal">
                            {church.name}
                          </Badge>
                        ))}
                        {user.churches.length > 2 && (
                          <Badge variant="secondary" className="tabular-nums">
                            +{user.churches.length - 2}
                          </Badge>
                        )}
                      </div>
                    )}
                  </TableCell>
                  <TableCell className="text-sm text-muted-foreground">{formatDate(user.createdAt)}</TableCell>
                  <TableCell className="text-sm text-muted-foreground">{formatRelative(user.lastLoginAt)}</TableCell>
                  <TableCell>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <StatusBadge user={user} />
                      {user.platformRole && (
                        <Badge variant={user.platformRole === 'superadmin' ? 'default' : 'outline'}>
                          {ROLE_NAMES[user.platformRole]}
                        </Badge>
                      )}
                    </div>
                  </TableCell>
                  <TableCell className="pr-6 text-right" onClick={(e) => e.stopPropagation()}>
                    <div className="flex items-center justify-end gap-1">
                      <DropdownMenu>
                        <DropdownMenuTrigger
                          render={<Button variant="ghost" size="icon-sm" aria-label={`Actions for ${user.name || user.email}`} />}
                        >
                          <EllipsisIcon />
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                          <DropdownMenuGroup>
                            <DropdownMenuItem onClick={() => setSelectedId(user.id)}>
                              <UsersIcon />
                              Inspect user
                            </DropdownMenuItem>
                            <DropdownMenuItem onClick={() => copyText(user.email, 'Email')}>
                              <CopyIcon />
                              Copy email
                            </DropdownMenuItem>
                          </DropdownMenuGroup>
                          {(canToggleAdmin(user) || canDisable(user)) && (
                            <>
                              <DropdownMenuSeparator />
                              <DropdownMenuGroup>
                                {canToggleAdmin(user) && (
                                  <DropdownMenuItem
                                    disabled={busyId === user.id}
                                    onClick={() => void toggleAdmin(user)}
                                  >
                                    <ShieldCheckIcon />
                                    {user.platformRole === 'admin' ? 'Remove admin' : 'Make admin'}
                                  </DropdownMenuItem>
                                )}
                                {canDisable(user) && (
                                  <DropdownMenuItem
                                    variant={user.status === 'disabled' ? 'default' : 'destructive'}
                                    disabled={busyId === user.id}
                                    onClick={() =>
                                      void setStatus(user, user.status === 'disabled' ? 'active' : 'disabled')
                                    }
                                  >
                                    {user.status === 'disabled' ? <UserCheckIcon /> : <UserXIcon />}
                                    {user.status === 'disabled' ? 'Enable account' : 'Disable account'}
                                  </DropdownMenuItem>
                                )}
                              </DropdownMenuGroup>
                            </>
                          )}
                        </DropdownMenuContent>
                      </DropdownMenu>
                      <ChevronRightIcon className="size-4 text-muted-foreground" />
                    </div>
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

      <Sheet open={selectedUser !== null} onOpenChange={(open) => !open && setSelectedId(null)}>
        <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-md">
          {selectedUser && (
            <>
              <SheetHeader className="border-b border-border px-6 py-5">
                <div className="flex items-start gap-3.5 pr-8">
                  <Avatar className="size-11">
                    <AvatarFallback className="text-sm font-medium">
                      {initialsOf(selectedUser.name || selectedUser.email)}
                    </AvatarFallback>
                  </Avatar>
                  <div className="min-w-0 flex-1">
                    <SheetTitle className="truncate text-base">
                      {selectedUser.name || 'Unnamed user'}
                    </SheetTitle>
                    <SheetDescription className="truncate">{selectedUser.email}</SheetDescription>
                    <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
                      <StatusBadge user={selectedUser} />
                      {selectedUser.platformRole && (
                        <Badge variant={selectedUser.platformRole === 'superadmin' ? 'default' : 'outline'}>
                          {ROLE_NAMES[selectedUser.platformRole]}
                        </Badge>
                      )}
                      {selectedUser.id === session.user.id && <Badge variant="outline">You</Badge>}
                    </div>
                  </div>
                </div>
              </SheetHeader>

              <div className="flex flex-1 flex-col gap-6 overflow-y-auto px-6 py-5">
                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => copyText(selectedUser.email, 'Email')}
                  >
                    <CopyIcon data-icon="inline-start" />
                    Copy email
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    render={<a href={`mailto:${selectedUser.email}`} />}
                  >
                    <MailIcon data-icon="inline-start" />
                    Email user
                  </Button>
                </div>

                <section className="flex flex-col gap-3">
                  <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                    Account details
                  </h3>
                  <dl className="grid grid-cols-2 gap-3 rounded-xl border border-border/80 bg-muted/20 p-4 text-sm">
                    <div>
                      <dt className="text-xs text-muted-foreground">Sign-in method</dt>
                      <dd className="mt-0.5 font-medium">
                        {selectedUser.signIn === 'google' ? 'Google OAuth' : 'Email & password'}
                      </dd>
                    </div>
                    <div>
                      <dt className="text-xs text-muted-foreground">Email verification</dt>
                      <dd className="mt-0.5 flex items-center gap-1.5 font-medium">
                        {selectedUser.verified ? (
                          <>
                            <CheckCircle2Icon className="size-3.5 text-emerald-500" />
                            Verified
                          </>
                        ) : (
                          'Pending'
                        )}
                      </dd>
                    </div>
                    <div>
                      <dt className="text-xs text-muted-foreground">Joined</dt>
                      <dd className="mt-0.5 font-medium">{formatDate(selectedUser.createdAt)}</dd>
                    </div>
                    <div>
                      <dt className="text-xs text-muted-foreground">Last sign-in</dt>
                      <dd className="mt-0.5 font-medium">{formatRelative(selectedUser.lastLoginAt)}</dd>
                    </div>
                    <div className="col-span-2 border-t border-border/60 pt-2.5">
                      <dt className="text-xs text-muted-foreground">User ID</dt>
                      <dd className="mt-0.5 flex items-center justify-between gap-2 font-mono text-xs text-muted-foreground">
                        <span className="truncate">{selectedUser.id}</span>
                        <Button
                          size="icon-sm"
                          variant="ghost"
                          aria-label="Copy user ID"
                          onClick={() => copyText(selectedUser.id, 'User ID')}
                        >
                          <CopyIcon />
                        </Button>
                      </dd>
                    </div>
                  </dl>
                </section>

                <section className="flex flex-col gap-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                      Churches
                    </h3>
                    <Badge variant="secondary" className="tabular-nums">
                      {selectedUser.churches.length}
                    </Badge>
                  </div>
                  {selectedUser.churches.length === 0 ? (
                    <p className="rounded-xl border border-dashed border-border p-4 text-sm text-muted-foreground">
                      Not a member of any church yet.
                    </p>
                  ) : (
                    <ul className="flex flex-col divide-y divide-border/70 rounded-xl border border-border/80">
                      {selectedUser.churches.map((church) => (
                        <li key={church.id}>
                          <Link
                            href={`/admin/churches/${church.id}`}
                            className="flex items-center justify-between gap-3 px-4 py-3 text-sm transition-colors hover:bg-muted/40"
                          >
                            <div className="flex min-w-0 items-center gap-2.5">
                              <BuildingIcon className="size-4 shrink-0 text-muted-foreground" />
                              <span className="truncate font-medium">{church.name}</span>
                            </div>
                            <div className="flex shrink-0 items-center gap-2">
                              <Badge variant="outline" className="capitalize">
                                {church.role}
                              </Badge>
                              <ExternalLinkIcon className="size-3.5 text-muted-foreground" />
                            </div>
                          </Link>
                        </li>
                      ))}
                    </ul>
                  )}
                </section>

                {(canToggleAdmin(selectedUser) || canDisable(selectedUser)) && (
                  <>
                    <Separator />
                    <section className="flex flex-col gap-3">
                      <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                        Access & moderation
                      </h3>

                      {canToggleAdmin(selectedUser) && (
                        <div className="flex items-center justify-between gap-3 rounded-xl border border-border/80 p-3.5">
                          <div className="min-w-0">
                            <p className="text-sm font-medium">
                              {selectedUser.platformRole === 'admin' ? 'Staff admin access' : 'Grant admin access'}
                            </p>
                            <p className="text-xs text-muted-foreground">
                              {selectedUser.platformRole === 'admin'
                                ? 'Can view staff telemetry and manage users.'
                                : 'Allows opening the Kairo admin console.'}
                            </p>
                          </div>
                          <Button
                            size="sm"
                            variant="outline"
                            disabled={busyId === selectedUser.id}
                            onClick={() => void toggleAdmin(selectedUser)}
                          >
                            <ShieldCheckIcon data-icon="inline-start" />
                            {selectedUser.platformRole === 'admin' ? 'Remove' : 'Promote'}
                          </Button>
                        </div>
                      )}

                      {canDisable(selectedUser) && (
                        <div className="flex flex-col gap-3 rounded-xl border border-border/80 p-3.5">
                          <div className="flex items-center justify-between gap-3">
                            <div className="min-w-0">
                              <p className="text-sm font-medium">
                                {selectedUser.status === 'disabled' ? 'Re-enable account' : 'Disable account'}
                              </p>
                              <p className="text-xs text-muted-foreground">
                                {selectedUser.status === 'disabled'
                                  ? 'Restores sign-in and dashboard access.'
                                  : 'Immediately blocks sign-in across web and desktop.'}
                              </p>
                            </div>
                            {selectedUser.status === 'disabled' ? (
                              <Button
                                size="sm"
                                variant="outline"
                                disabled={busyId === selectedUser.id}
                                onClick={() => void setStatus(selectedUser, 'active')}
                              >
                                <UserCheckIcon data-icon="inline-start" />
                                Enable
                              </Button>
                            ) : !confirmDisable ? (
                              <Button
                                size="sm"
                                variant="destructive"
                                disabled={busyId === selectedUser.id}
                                onClick={() => setConfirmDisable(true)}
                              >
                                <UserXIcon data-icon="inline-start" />
                                Disable
                              </Button>
                            ) : null}
                          </div>

                          {confirmDisable && selectedUser.status !== 'disabled' && (
                            <div className="flex items-center justify-between gap-2 rounded-lg bg-destructive/10 px-3 py-2.5 text-xs">
                              <span className="flex items-center gap-1.5 font-medium text-destructive">
                                <ShieldAlertIcon className="size-3.5 shrink-0" />
                                Confirm disabling this account?
                              </span>
                              <div className="flex items-center gap-1.5">
                                <Button
                                  size="sm"
                                  variant="ghost"
                                  disabled={busyId === selectedUser.id}
                                  onClick={() => setConfirmDisable(false)}
                                >
                                  Cancel
                                </Button>
                                <Button
                                  size="sm"
                                  variant="destructive"
                                  disabled={busyId === selectedUser.id}
                                  onClick={() => void setStatus(selectedUser, 'disabled')}
                                >
                                  {busyId === selectedUser.id ? 'Disabling…' : 'Confirm'}
                                </Button>
                              </div>
                            </div>
                          )}
                        </div>
                      )}
                    </section>
                  </>
                )}
              </div>

              <SheetFooter className="border-t border-border px-6 py-4">
                <Button variant="outline" className="w-full" onClick={() => setSelectedId(null)}>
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
