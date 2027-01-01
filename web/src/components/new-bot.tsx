import { useState, type ReactNode } from 'react'
import { PullFirst } from '@/components/pull-first'
import { Dialog } from '@/components/ui/dialog'
import { FOCUS, SmallButton } from '@/components/ui/small-button'
import { useAction, type Machine } from '@/lib/fleet'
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
  const start = useAction('start')
  const [image, setImage] = useState('')
  // Null while it follows the image.
  const [named, setNamed] = useState<string | null>(null)
  const [machine, setMachine] = useState(0)
  const [pull, setPull] = useState(true)
  const name = named ?? botOf(image)
  const submit = (close: () => void) => {
    const host = machines[machine]?.host ?? null
    start.mutate({ name: name.trim(), host, pull, image: image.trim() }, { onSuccess: close })
  }
  return (
    <Dialog
      title="Pull a new bot"
      note="Starts a bot from an image. Its later starts use the same image."
      submit="Pull and start"
      busy={start.isPending}
      error={start.error}
      onSubmit={submit}
      onClose={onClose}
    >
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
    </Dialog>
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
