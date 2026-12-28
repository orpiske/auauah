import type { ReactNode } from 'react'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'

/** The list behind a number of the dashboard. */
export function ListCard({
  title,
  empty,
  footer,
  onClose,
  children,
}: {
  title: string
  /** What to say in place of an empty list. */
  empty: string | null
  footer?: string | null
  onClose: () => void
  children: ReactNode
}) {
  return (
    <Card>
      <CardHeader className="flex-row items-baseline justify-between pb-4">
        <CardTitle>{title}</CardTitle>
        <button
          type="button"
          onClick={onClose}
          className="cursor-pointer text-body-sm text-primary hover:underline"
        >
          Close
        </button>
      </CardHeader>
      {empty ? (
        <p className="border-t border-border p-5 text-body-sm text-muted-foreground">{empty}</p>
      ) : (
        <ul className="divide-y divide-border border-t border-border">{children}</ul>
      )}
      {footer && (
        <p className="border-t border-border px-5 py-3 text-body-sm text-muted-foreground">
          {footer}
        </p>
      )}
    </Card>
  )
}
