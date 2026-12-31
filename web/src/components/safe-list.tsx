import { useEffect, useRef, useState } from 'react'
import { Check, Clock, LoaderCircle, SkipForward, type LucideIcon } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { FOCUS, SmallButton } from '@/components/ui/small-button'
import type { Thread } from '@/lib/fleet'
import { relative } from '@/lib/format'
import {
  action,
  closeBatch,
  groups,
  lookAgain,
  merge,
  progress,
  stop,
  useSafeChange,
  type Batch,
  type BatchItem,
  type Change,
  type LeftOut,
  type Safe,
  type SafePull,
  type Stage,
} from '@/lib/safe'
import { cn } from '@/lib/utils'

const KINDS: Record<SafePull['kind'], string> = { patch: 'Patch', minor: 'Minor', docs: 'Docs' }

/** The pull requests that are safe to merge, or how their merge goes. */
export function SafeList({ safe }: { safe: Safe }) {
  // By reference: one that gets a new commit stays unticked.
  const [off, setOff] = useState<ReadonlySet<string>>(new Set())
  if (safe.batch) return <Merging batch={safe.batch} />
  const tick = (pulls: SafePull[], on: boolean) => {
    const next = new Set(off)
    for (const { reference } of pulls) {
      if (on) next.delete(reference)
      else next.add(reference)
    }
    setOff(next)
  }
  return <Choosing safe={safe} off={off} onTick={tick} />
}

interface Ticks {
  off: ReadonlySet<string>
  onTick: (pulls: SafePull[], on: boolean) => void
}

function Choosing({ safe, off, onTick }: { safe: Safe } & Ticks) {
  const start = useSafeChange(merge)
  const pulls = safe.pulls ?? []
  const chosen = pulls.filter((pull) => !off.has(pull.reference))
  const button = pulls.length > 0 && (
    <button
      type="button"
      onClick={() => !start.isPending && chosen.length > 0 && start.mutate(chosen)}
      aria-disabled={start.isPending || chosen.length === 0}
      className={cn(
        'cursor-pointer rounded-md bg-primary px-4 py-2 text-control text-primary-foreground hover:bg-primary/90 aria-disabled:cursor-default aria-disabled:opacity-50 max-sm:w-full max-sm:py-3',
        FOCUS,
      )}
    >
      {action(chosen)}
    </button>
  )
  return (
    <>
      <Card>
        <Header
          title="Safe to merge"
          note={pulls.length > 0 ? 'Untick what you want to look at yourself.' : null}
        >
          <div className="max-sm:hidden">{button}</div>
        </Header>
        {start.isError && <Problem>Nothing was merged: {start.error.message}.</Problem>}
        {pulls.length === 0 && (
          <p className="border-t border-border p-5 text-body-sm text-muted-foreground">
            {safe.pulls
              ? 'Nothing is safe to merge without a closer look.'
              : safe.errors.length > 0
                ? 'Your pull requests could not be read yet.'
                : 'Auauah is reading your pull requests.'}
          </p>
        )}
        {groups(pulls).map(({ title, list }) => (
          <section key={title} className="border-t border-border">
            <GroupTitle title={title} list={list} off={off} onTick={onTick} />
            <ul className="divide-y divide-border">
              {list.map((pull) => (
                <Row
                  key={pull.url}
                  pull={pull}
                  on={!off.has(pull.reference)}
                  onTick={(on) => onTick([pull], on)}
                />
              ))}
            </ul>
          </section>
        ))}
        <LeftOutList list={safe.left_out} />
        <Footer safe={safe} />
      </Card>
      {button && (
        <div className="sticky bottom-0 -mx-(--layout-gutter) -mb-8 border-t border-border bg-card p-3 shadow-lg sm:hidden">
          {button}
        </div>
      )}
    </>
  )
}

function Header({
  title,
  note,
  children,
}: {
  title: string
  note: string | null
  children: React.ReactNode
}) {
  return (
    <CardHeader className="gap-3 pb-4 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <CardTitle>{title}</CardTitle>
        {note && <p className="text-body-sm text-muted-foreground">{note}</p>}
      </div>
      {children}
    </CardHeader>
  )
}

function Problem({ children }: { children: React.ReactNode }) {
  return (
    <p role="alert" className="border-t border-border px-5 py-3 text-body-sm text-destructive">
      {children}
    </p>
  )
}

function Tick({
  label,
  on,
  some = false,
  onTick,
}: {
  label: string
  on: boolean
  /** Only a part of a group is ticked. */
  some?: boolean
  onTick: (on: boolean) => void
}) {
  const box = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (box.current) box.current.indeterminate = some && !on
  }, [some, on])
  return (
    <label className="-m-2 flex cursor-pointer p-2 pointer-coarse:-m-3 pointer-coarse:p-3">
      <input
        ref={box}
        type="checkbox"
        aria-label={label}
        checked={on}
        onChange={() => onTick(!on)}
        className="size-4.5 cursor-pointer accent-primary"
      />
    </label>
  )
}

function GroupTitle({ title, list, off, onTick }: { title: string; list: SafePull[] } & Ticks) {
  const on = list.filter((pull) => !off.has(pull.reference)).length
  const all = on === list.length
  return (
    <div className="flex items-center gap-3 bg-muted/60 px-5 py-2 text-body-sm font-medium">
      <Tick label={title} on={all} some={on > 0} onTick={(tick) => onTick(list, tick)} />
      <h3>{title}</h3>
      <span className="font-normal text-muted-foreground">
        {all ? on : `${on} of ${list.length}`}
      </span>
    </div>
  )
}

function Row({ pull, on, onTick }: { pull: SafePull; on: boolean; onTick: (on: boolean) => void }) {
  return (
    <li className="flex items-start gap-3 px-5 py-3">
      <Tick label={pull.title} on={on} onTick={onTick} />
      <div className="min-w-0 flex-1 wrap-anywhere">
        <div className={cn(!on && 'opacity-60')}>
          <Title pull={pull} />
          <p className="text-body-sm text-muted-foreground">{pull.what}</p>
          <Facts pull={pull} />
        </div>
        {pull.files.length > 0 && <Diff files={pull.files} />}
      </div>
      <Badge tone="muted">{KINDS[pull.kind]}</Badge>
    </li>
  )
}

function Title({ pull }: { pull: Thread }) {
  return (
    <a
      href={pull.url}
      target="_blank"
      rel="noreferrer"
      className={cn('block w-fit text-body-sm font-medium hover:underline', FOCUS)}
    >
      {pull.title}
    </a>
  )
}

function Facts({ pull }: { pull: SafePull }) {
  const author = pull.own ? 'you' : pull.author?.replace('[bot]', '')
  return (
    <p className="text-label font-normal text-muted-foreground">
      {[pull.reference, author].filter(Boolean).join(' · ')}
    </p>
  )
}

function Diff({ files }: { files: Change[] }) {
  return (
    <details className="mt-1">
      <summary
        className={cn(
          'w-fit cursor-pointer text-label font-normal text-primary hover:underline pointer-coarse:py-2',
          FOCUS,
        )}
      >
        The change
      </summary>
      {files.map(({ path, patch }) => (
        <div
          key={path}
          className="mt-2 overflow-hidden rounded-md border border-border font-mono text-code"
        >
          <p className="bg-muted/60 px-3 py-1 text-muted-foreground">{path}</p>
          {(patch ?? 'Only its name changes.').split('\n').map((line, index) => (
            // The lines of a text have no other name than their place.
            <p key={index} className={cn('px-3 whitespace-pre-wrap', lineStyle(line))}>
              {line || ' '}
            </p>
          ))}
        </div>
      ))}
    </details>
  )
}

function lineStyle(line: string): string {
  if (line.startsWith('+')) return 'bg-success/10'
  if (line.startsWith('-')) return 'bg-destructive/10'
  return 'text-muted-foreground'
}

/** Why other updates and documentation changes are not on the list. */
function LeftOutList({ list }: { list: LeftOut[] }) {
  const [open, setOpen] = useState<string | null>(null)
  if (list.length === 0) return null
  const shown = list.find(({ reason }) => reason === open)
  const count = list.reduce((sum, { pulls }) => sum + pulls.length, 0)
  return (
    <section className="border-t border-border px-5 py-3 text-body-sm">
      <h3 className="mb-2 font-medium">
        Left out{' '}
        <span className="font-normal text-muted-foreground">
          {count === 1
            ? '1 other update or documentation change'
            : `${count} other updates and documentation changes`}
        </span>
      </h3>
      <div className="flex flex-wrap gap-1.5">
        {list.map(({ reason, text, pulls }) => (
          <button
            key={reason}
            type="button"
            aria-expanded={reason === open}
            onClick={() => setOpen(reason === open ? null : reason)}
            className={cn(
              'cursor-pointer rounded-full border border-border px-3 py-0.5 text-label font-normal text-muted-foreground hover:border-primary pointer-coarse:py-2',
              FOCUS,
              reason === open && 'border-primary text-primary',
            )}
          >
            {text} {pulls.length}
          </button>
        ))}
      </div>
      {shown && (
        <ul className="mt-3 flex flex-col gap-2">
          {shown.pulls.map((pull) => (
            <li key={pull.url} className="wrap-anywhere">
              <Title pull={pull} />
              <p className="text-label font-normal text-muted-foreground">{pull.reference}</p>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function Footer({ safe }: { safe: Safe }) {
  const look = useSafeChange(lookAgain)
  const busy = safe.looking || look.isPending
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border px-5 py-3 text-body-sm text-muted-foreground">
      <p>{safe.read_at && `Read ${relative(safe.read_at)}.`}</p>
      <span className="text-foreground">
        <SmallButton onClick={() => look.mutate(undefined)} busy={busy}>
          {busy ? 'Reading…' : 'Look again'}
        </SmallButton>
      </span>
    </div>
  )
}

const ICONS: Record<Stage, [LucideIcon, string]> = {
  merged: [Check, 'text-success'],
  merging: [LoaderCircle, 'animate-spin text-primary'],
  next: [Clock, 'text-muted-foreground'],
  waits: [Clock, 'text-warning'],
  skipped: [SkipForward, 'text-warning'],
  stopped: [SkipForward, 'text-muted-foreground'],
}

function Merging({ batch }: { batch: Batch }) {
  const { items, running, stopping } = batch
  const end = useSafeChange(running ? stop : closeBatch)
  const pulls = `${items.length} pull request${items.length === 1 ? '' : 's'}`
  const leave = running ? '. You can leave this page.' : '.'
  return (
    <Card>
      <Header
        title={running ? `Merging ${pulls}` : `Done with ${pulls}`}
        note={progress(items) + leave}
      >
        <div>
          <SmallButton
            primary={!running}
            onClick={() => end.mutate(undefined)}
            busy={end.isPending || stopping}
          >
            {running ? (stopping ? 'Stopping…' : 'Stop after this one') : 'Back to the list'}
          </SmallButton>
        </div>
      </Header>
      {end.isError && <Problem>That did not work: {end.error.message}.</Problem>}
      {groups(items).map(({ title, list }) => (
        <section key={title} className="border-t border-border">
          <h3 className="flex gap-2 bg-muted/60 px-5 py-2 text-body-sm font-medium">
            {title}
            <span className="font-normal text-muted-foreground">{list.length}</span>
          </h3>
          <ul className="divide-y divide-border">
            {list.map((item) => (
              <ProgressRow key={item.url} item={item} />
            ))}
          </ul>
        </section>
      ))}
    </Card>
  )
}

function ProgressRow({ item }: { item: BatchItem }) {
  const [Icon, color] = ICONS[item.stage]
  const warns = item.stage === 'waits' || item.stage === 'skipped'
  return (
    <li className="flex items-start gap-3 px-5 py-3">
      <Icon className={cn('mt-0.5 size-4 shrink-0', color)} aria-hidden="true" />
      <div className="min-w-0 flex-1 wrap-anywhere">
        <Title pull={item} />
        <p className={cn('text-body-sm', warns ? 'text-warning' : 'text-muted-foreground')}>
          {item.note}
        </p>
        <Facts pull={item} />
      </div>
    </li>
  )
}
