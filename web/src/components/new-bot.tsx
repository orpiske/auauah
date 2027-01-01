import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { PullFirst } from '@/components/pull-first'
import { FOCUS, SmallButton } from '@/components/ui/small-button'
import { useStart, type Machine } from '@/lib/fleet'
import { botOf } from '@/lib/image'
import { cn } from '@/lib/utils'

const FIELD = cn(
  'w-full rounded-md border border-input bg-card px-3 py-2 text-body-sm font-normal',
  FOCUS,
)

/** The button for a bot from an image that no machine runs yet. */
export function NewBot({ machines }: { machines: Machine[] }) {
  const [open, setOpen] = useState(false)
  // Only an amaru-bot can start one.
  if (machines.length === 0) return null
  return (
    <>
      <SmallButton onClick={() => setOpen(true)}>Pull new</SmallButton>
      {open && <NewBotDialog machines={machines} onClose={() => setOpen(false)} />}
    </>
  )
}

function NewBotDialog({ machines, onClose }: { machines: Machine[]; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const start = useStart()
  const [image, setImage] = useState('')
  // Null while it follows the image.
  const [named, setNamed] = useState<string | null>(null)
  const [machine, setMachine] = useState(0)
  const [pull, setPull] = useState(true)
  const name = named ?? botOf(image)
  useEffect(() => dialog.current?.showModal(), [])
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (start.isPending) return
    const host = machines[machine]?.host ?? null
    start.mutate(
      { name: name.trim(), host, pull, image: image.trim() },
      // Closing it gives the focus back to the button.
      { onSuccess: () => dialog.current?.close() },
    )
  }
  return (
    <dialog
      ref={dialog}
      aria-labelledby="new-bot"
      onClose={onClose}
      // Escape closes only the dialog, not the list behind it.
      onKeyDown={(event) => event.stopPropagation()}
      className="m-auto w-[min(32rem,calc(100vw-2rem))] rounded-lg border border-border bg-popover p-5 text-popover-foreground shadow-lg backdrop:bg-black/40"
    >
      <form onSubmit={submit} className="flex flex-col gap-4">
        <div className="flex flex-col gap-1">
          <h2 id="new-bot" className="text-subheading">
            Pull a new bot
          </h2>
          <p className="text-body-sm text-muted-foreground">
            Starts a bot from an image. Its later starts use the same image.
          </p>
        </div>
        <Field label="Image">
          <input
            required
            value={image}
            onChange={(event) => setImage(event.target.value)}
            placeholder="quay.io/you/amaru-light-my-bot:latest"
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
            className={FIELD}
          />
        </Field>
        <Field label="Bot name">
          <input
            required
            value={name}
            onChange={(event) => setNamed(event.target.value)}
            pattern="[a-z0-9]+(-[a-z0-9]+)*"
            title="Lowercase letters, digits and single dashes"
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
            className={FIELD}
          />
        </Field>
        {machines.length > 1 && (
          <Field label="Machine">
            <select
              value={machine}
              onChange={(event) => setMachine(Number(event.target.value))}
              className={FIELD}
            >
              {machines.map(({ host }, index) => (
                <option key={host} value={index}>
                  {host ?? 'This machine'}
                </option>
              ))}
            </select>
          </Field>
        )}
        <PullFirst on={pull} onChange={setPull} note="Untick it for an image built there" />
        {start.error && (
          <p role="alert" className="text-body-sm text-destructive">
            {start.error.message}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <SmallButton onClick={() => dialog.current?.close()}>Cancel</SmallButton>
          <SmallButton submit primary busy={start.isPending}>
            Pull and start
          </SmallButton>
        </div>
      </form>
    </dialog>
  )
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5 text-label">
      {label}
      {children}
    </label>
  )
}
