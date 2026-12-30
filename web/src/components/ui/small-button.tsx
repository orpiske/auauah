import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

export const FOCUS =
  'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring'

/** A small button. A busy one keeps the focus, but does nothing. */
export function SmallButton({
  children,
  onClick,
  busy = false,
  expanded,
  primary = false,
}: {
  children: ReactNode
  onClick: () => void
  busy?: boolean
  expanded?: boolean
  primary?: boolean
}) {
  return (
    <button
      type="button"
      onClick={() => !busy && onClick()}
      aria-disabled={busy}
      aria-expanded={expanded}
      className={cn(
        'cursor-pointer rounded-md border border-border px-2.5 py-1 text-label font-normal hover:border-primary aria-disabled:cursor-default aria-disabled:opacity-50',
        FOCUS,
        expanded && 'border-primary',
        primary && 'border-primary bg-primary text-primary-foreground hover:bg-primary/90',
      )}
    >
      {children}
    </button>
  )
}
