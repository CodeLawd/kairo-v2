'use client'

import { useCallback, useEffect, useState } from 'react'
import { PlusIcon, ShieldIcon, Trash2Icon } from 'lucide-react'
import { toast } from 'sonner'
import { useDashboard } from '@/components/dashboard/dashboard-provider'
import { AdminPageHeader, TableSkeleton, initialsOf } from '@/components/admin/list-controls'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ROLE_NAMES, type AdminTeamMember } from '@/lib/admin'

/**
 * Who can open the admin console. Superadmins (set on the server in
 * SUPERADMIN_EMAILS) add and remove admins here; admins can only look.
 */
export default function AdminTeamPage(): React.ReactElement {
  const { request, session } = useDashboard()
  const isSuperadmin = session.user.platformRole === 'superadmin'
  const [team, setTeam] = useState<AdminTeamMember[] | null>(null)
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [email, setEmail] = useState('')
  const [busy, setBusy] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async (): Promise<void> => {
    try {
      setTeam(await request<AdminTeamMember[]>('/v1/admin/admins'))
      setError(null)
    } catch (failure) {
      setError((failure as Error).message)
    }
  }, [request])

  useEffect(() => {
    void load()
  }, [load])

  const add = async (): Promise<void> => {
    if (!email.trim()) return
    setBusy('add')
    setError(null)
    try {
      await request('/v1/admin/admins', { method: 'POST', body: { email: email.trim() } })
      toast.success(`Added ${email.trim()} to the admin team.`)
      setEmail('')
      setDrawerOpen(false)
      await load()
    } catch (failure) {
      const msg = (failure as Error).message
      setError(msg)
      toast.error(msg)
    } finally {
      setBusy(null)
    }
  }

  const remove = async (member: AdminTeamMember): Promise<void> => {
    if (!member.id) return
    setBusy(member.id)
    setError(null)
    try {
      await request(`/v1/admin/admins/${member.id}`, { method: 'DELETE' })
      toast.success(`Removed ${member.name || member.email} from admins.`)
      await load()
    } catch (failure) {
      const msg = (failure as Error).message
      setError(msg)
      toast.error(msg)
    } finally {
      setBusy(null)
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-6">
      <AdminPageHeader
        title="Admin team"
        description="Staff accounts with access to the Kairo admin console."
      >
        {isSuperadmin && (
          <Button size="sm" onClick={() => setDrawerOpen(true)}>
            <PlusIcon data-icon="inline-start" />
            Add admin
          </Button>
        )}
      </AdminPageHeader>

      {error && <p className="text-sm text-destructive">{error}</p>}

      <Card className="overflow-hidden border border-border/80 p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-6">Person</TableHead>
              <TableHead>Status</TableHead>
              <TableHead>Role</TableHead>
              <TableHead className="pr-6 text-right" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {!team ? (
              <TableSkeleton columns={4} rows={4} />
            ) : (
              team.map((member) => (
                <TableRow key={member.email}>
                  <TableCell className="pl-6">
                    <div className="flex items-center gap-3">
                      <Avatar size="sm">
                        <AvatarFallback>{initialsOf(member.name || member.email)}</AvatarFallback>
                      </Avatar>
                      <div className="min-w-0">
                        <div className="truncate font-medium">{member.name || member.email}</div>
                        {member.name && <div className="truncate text-xs text-muted-foreground">{member.email}</div>}
                      </div>
                    </div>
                  </TableCell>
                  <TableCell>
                    {member.status === 'no account' ? (
                      <Badge variant="outline">No account yet</Badge>
                    ) : (
                      <Badge variant="secondary">Active</Badge>
                    )}
                  </TableCell>
                  <TableCell>
                    <Badge variant={member.role === 'superadmin' ? 'default' : 'secondary'}>
                      {ROLE_NAMES[member.role]}
                    </Badge>
                  </TableCell>
                  <TableCell className="pr-6 text-right">
                    {isSuperadmin && member.role === 'admin' && (
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy === member.id}
                        onClick={() => void remove(member)}
                      >
                        <Trash2Icon data-icon="inline-start" />
                        Remove
                      </Button>
                    )}
                  </TableCell>
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </Card>

      <p className="flex items-center gap-2 text-xs text-muted-foreground">
        <ShieldIcon className="size-3.5 shrink-0" />
        Superadmins are configured on the server via SUPERADMIN_EMAILS and cannot be removed here.
      </p>

      <Sheet open={drawerOpen} onOpenChange={setDrawerOpen}>
        <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-md">
          <SheetHeader className="border-b border-border px-6 py-5">
            <SheetTitle>Add an admin</SheetTitle>
            <SheetDescription>
              Grant staff console access to an existing Kairo account.
            </SheetDescription>
          </SheetHeader>
          <form
            id="add-admin-form"
            className="flex flex-1 flex-col gap-5 px-6 py-5"
            onSubmit={(event) => {
              event.preventDefault()
              void add()
            }}
          >
            <div className="flex flex-col gap-2">
              <Label htmlFor="admin-email">Account email</Label>
              <Input
                id="admin-email"
                type="email"
                required
                autoFocus
                placeholder="name@example.com"
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
              <p className="text-xs leading-relaxed text-muted-foreground">
                They need a Kairo account first. Admins can inspect telemetry, triage feedback, and manage users, but cannot add other admins or edit licensing.
              </p>
            </div>
          </form>
          <SheetFooter className="flex-row justify-end gap-2 border-t border-border px-6 py-4">
            <Button type="button" variant="ghost" disabled={busy === 'add'} onClick={() => setDrawerOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" form="add-admin-form" disabled={busy === 'add' || !email.trim()}>
              {busy === 'add' ? 'Adding…' : 'Add admin'}
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    </div>
  )
}
