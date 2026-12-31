import type { ReactNode } from 'react'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { CloseButton } from '@/components/ui/small-button'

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
  /** None for a list that is always open. */
  onClose?: (() => void) | undefined
  children: ReactNode
}) {
  return (
    <Card>
      <CardHeader className="flex-row items-baseline justify-between pb-4">
        <CardTitle>{title}</CardTitle>
        {onClose && <CloseButton onClick={onClose} />}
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
