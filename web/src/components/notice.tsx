import type { ReactNode } from 'react'

export function Notice({ children }: { children: ReactNode }) {
  return (
    <p
      role="alert"
      className="rounded-md border border-warning/40 bg-warning/10 px-4 py-3 text-body-sm"
    >
      {children}
    </p>
  )
}
