import { CreditCardIcon } from 'lucide-react'
import { AdminPageHeader } from '@/components/admin/list-controls'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'

/** Placeholder until billing launches; plans, revenue and churn will live here. */
export default function AdminSubscriptionsPage(): React.ReactElement {
  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
      <AdminPageHeader
        title="Subscriptions"
        description="Plans, recurring revenue, and church renewals."
      />
      <Empty className="rounded-2xl border border-dashed py-20">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <CreditCardIcon />
          </EmptyMedia>
          <EmptyTitle>Billing is not live yet</EmptyTitle>
          <EmptyDescription>
            Plans, revenue metrics, and renewal schedules will appear here once billing launches.
          </EmptyDescription>
        </EmptyHeader>
      </Empty>
    </div>
  )
}
