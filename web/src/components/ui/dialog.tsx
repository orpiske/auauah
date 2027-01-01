import { useEffect, useId, useRef, type FormEvent, type ReactNode } from 'react'
import { SmallButton } from '@/components/ui/small-button'

/** A question over the page, open while it is there. `onSubmit` gets what
 * closes it: closing gives the focus back to the button that opened it. */
export function Dialog({
  title,
  note,
  submit,
  busy,
  error,
  onSubmit,
  onClose,
  children,
}: {
  title: string
  note: ReactNode
  /** The text of the button that says yes. */
  submit: string
  busy: boolean
  error: Error | null
  onSubmit: (close: () => void) => void
  onClose: () => void
  children?: ReactNode
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const id = useId()
  useEffect(() => dialog.current?.showModal(), [])
  const close = () => dialog.current?.close()
  const send = (event: FormEvent) => {
    event.preventDefault()
    if (!busy) onSubmit(close)
  }
  return (
    <dialog
      ref={dialog}
      aria-labelledby={id}
      onClose={onClose}
      // Escape closes only the dialog, not the list behind it.
      onKeyDown={(event) => event.stopPropagation()}
      className="m-auto w-[min(32rem,calc(100vw-2rem))] rounded-lg border border-border bg-popover p-5 text-popover-foreground shadow-lg backdrop:bg-black/40"
    >
      <form onSubmit={send} className="flex flex-col gap-4">
        <div className="flex flex-col gap-1">
          <h2 id={id} className="text-subheading">
            {title}
          </h2>
          <p className="text-body-sm font-normal text-muted-foreground">{note}</p>
        </div>
        {children}
        {error && (
          <p role="alert" className="text-body-sm font-normal text-destructive">
            {error.message}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <SmallButton onClick={close}>Cancel</SmallButton>
          <SmallButton submit primary busy={busy}>
            {submit}
          </SmallButton>
        </div>
      </form>
    </dialog>
  )
}
