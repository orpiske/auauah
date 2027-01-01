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
  label,
  submit = false,
}: {
  children: ReactNode
  onClick?: () => void
  busy?: boolean
  expanded?: boolean
  primary?: boolean
  /** What a screen reader says, when the text alone is not clear. */
  label?: string
  /** It sends the form that it is in. */
  submit?: boolean
}) {
  return (
    <button
      type={submit ? 'submit' : 'button'}
      onClick={() => !busy && onClick?.()}
      aria-label={label}
      aria-disabled={busy}
      aria-expanded={expanded}
      className={cn(
        'cursor-pointer rounded-md border border-border px-2.5 py-1 text-label font-normal hover:border-primary aria-disabled:cursor-default aria-disabled:opacity-50 pointer-coarse:py-2.5',
        FOCUS,
        expanded && 'border-primary',
        primary && 'border-primary bg-primary text-primary-foreground hover:bg-primary/90',
      )}
    >
      {children}
    </button>
  )
}

/** The link at the top of a list. */
export function CloseButton({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        '-my-2.5 cursor-pointer py-2.5 text-body-sm text-primary hover:underline',
        FOCUS,
      )}
    >
      Close
    </button>
  )
}
