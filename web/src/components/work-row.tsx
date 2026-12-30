import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Badge } from '@/components/ui/badge'
import { FOCUS, SmallButton } from '@/components/ui/small-button'
import { copy } from '@/lib/copy'
import { type Done, type Entry } from '@/lib/handled'
import {
  answer,
  apply,
  labelFor,
  shortName,
  SUGGESTIONS,
  SURE,
  undo,
  type Answer,
  type Item,
  type Project,
  type Suggestion,
} from '@/lib/triage'
import { useChange } from '@/lib/use-change'
import { cn } from '@/lib/utils'

/** What a row tells its list, which keeps the handled issues. */
export interface Handling {
  /** Whether `item` changed last, and has to say where the focus goes. It
   * is asked once. */
  takesFocus: (item: Item) => boolean
  /** Whether a click counts. One right after another, or after a row
   * changed, does not. */
  claim: () => boolean
  onDone: (item: Item, done: Done) => void
  onUndone: (item: Item) => void
}

interface RowProps {
  item: Item
  projects: Project[]
  handling: Handling
}

export function WorkRow({ entry, ...rest }: Omit<RowProps, 'item'> & { entry: Entry }) {
  const { item, done } = entry
  return done ? (
    <HandledRow item={item} done={done} {...rest} />
  ) : (
    <WaitingRow item={item} {...rest} />
  )
}

function WaitingRow({ item, projects, handling }: RowProps) {
  const [wrong, setWrong] = useState(false)
  const title = useRef<HTMLAnchorElement>(null)
  const say = useChange((right: Answer) =>
    answer(item, right).then(() => handling.onDone(item, right)),
  )
  const add = useChange(() => apply(item).then(() => handling.onDone(item, 'applied')))
  const label = labelFor(item.suggestion, item.repo, projects)
  const busy = say.isPending || add.isPending
  const act = (action: () => void) => () => handling.claim() && action()
  // Undo brought this one back.
  useEffect(() => {
    if (handling.takesFocus(item)) title.current?.focus({ preventScroll: true })
  }, [handling, item])
  // Escape closes the choices first, then the list.
  useEffect(() => {
    if (!wrong) return
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.stopPropagation()
      setWrong(false)
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [wrong])
  const facts = [
    `${shortName(item.repo, projects)} #${item.number}`,
    !item.corrected && SURE[item.confidence],
  ]
  return (
    <li className="px-5 py-3">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:gap-4">
        <div className="min-w-0 flex-1 wrap-anywhere">
          <a
            ref={title}
            data-waiting=""
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className={cn('text-body-sm font-medium hover:underline', FOCUS)}
          >
            {item.title}
          </a>
          <p className="text-body-sm text-muted-foreground">{item.reason}</p>
          {item.missing.length > 0 && <Questions lines={item.missing} />}
          <p className="mt-1 flex items-center gap-2 text-label font-normal text-muted-foreground">
            {facts.filter(Boolean).join(' · ')}
            {item.corrected && <Badge tone="info">You said so</Badge>}
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap gap-2">
          {label && (
            <span className="mr-2">
              <SmallButton primary onClick={act(() => add.mutate(undefined))} busy={busy}>
                {add.isPending ? 'Adding' : 'Add'} <code>{label}</code>
              </SmallButton>
            </span>
          )}
          {item.suggestion === 'ask' && item.missing.length > 0 && <Copy lines={item.missing} />}
          <SmallButton onClick={act(() => say.mutate('later'))} busy={busy}>
            Not now
          </SmallButton>
          <SmallButton onClick={() => setWrong(!wrong)} busy={busy} expanded={wrong}>
            Wrong
          </SmallButton>
        </div>
      </div>
      {wrong && (
        <Correct
          current={item.suggestion}
          busy={busy}
          onPick={(right) => act(() => say.mutate(right))()}
        />
      )}
      {add.isError && <Problem>The label was not added: {add.error.message}.</Problem>}
      {say.isError && <Problem>This was not saved: {say.error.message}.</Problem>}
    </li>
  )
}

/** What the issue does not say, behind its number. */
function Questions({ lines }: { lines: string[] }) {
  const [open, setOpen] = useState(false)
  return (
    <>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className={cn(
          'mt-1 block cursor-pointer text-label font-normal text-primary hover:underline pointer-coarse:py-2',
          FOCUS,
        )}
      >
        <span aria-hidden="true">{open ? '▾' : '▸'} </span>
        {lines.length} open question{lines.length > 1 && 's'}
      </button>
      {open && (
        <ul className="mt-1 list-disc pl-5 text-body-sm text-muted-foreground">
          {lines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
    </>
  )
}

function Problem({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="mt-2 text-body-sm text-destructive">
      {children}
    </p>
  )
}

/** One line in place of an issue that the person handled. */
function HandledRow({ item, done, projects, handling }: RowProps & { done: Done }) {
  const row = useRef<HTMLLIElement>(null)
  const client = useQueryClient()
  const back = useMutation({
    mutationFn: async () => {
      await undo(item)
      // The issue is in the list again before its line goes.
      await client.invalidateQueries({ queryKey: ['triage'] })
      handling.onUndone(item)
    },
  })
  useEffect(() => {
    if (handling.takesFocus(item)) next(row.current)?.focus({ preventScroll: true })
  }, [handling, item])
  return (
    <li
      ref={row}
      className="flex flex-wrap items-center gap-x-3 gap-y-1 bg-muted/30 px-5 py-2.5 text-body-sm text-muted-foreground"
    >
      <span aria-hidden="true" className={cn('w-3', done === 'applied' && 'text-success')}>
        {done === 'applied' ? '✓' : '–'}
      </span>
      <span className="min-w-0 flex-1 truncate max-sm:basis-3/4">{item.title}</span>
      <span className="text-label font-normal max-sm:ml-6">
        {done === 'applied' ? (
          <>
            Label <code>{labelFor(item.suggestion, item.repo, projects)}</code> added
          </>
        ) : (
          said(done)
        )}
      </span>
      {done === 'applied' ? (
        <a
          href={item.url}
          target="_blank"
          rel="noreferrer"
          className={cn('text-label font-normal text-primary hover:underline', FOCUS)}
        >
          Open issue
        </a>
      ) : (
        <button
          type="button"
          onClick={() => !back.isPending && back.mutate()}
          aria-disabled={back.isPending}
          className={cn(
            'cursor-pointer text-label font-normal text-primary hover:underline pointer-coarse:-my-2 pointer-coarse:py-2',
            FOCUS,
          )}
        >
          Undo
        </button>
      )}
      {back.isError && <Problem>This was not undone: {back.error.message}.</Problem>}
    </li>
  )
}

function said(done: Exclude<Done, 'applied'>): string {
  if (done === 'later') return 'Hidden until it changes'
  if (done === 'nothing') return 'Nothing to do'
  return `Moved to “${SUGGESTIONS[done]}”`
}

/** The first issue after `row` that waits for the person, in any group. */
function next(row: HTMLElement | null): HTMLElement | undefined {
  const all = [...document.querySelectorAll<HTMLElement>('[data-waiting]')]
  const follows = (link: HTMLElement) =>
    row && row.compareDocumentPosition(link) & Node.DOCUMENT_POSITION_FOLLOWING
  return all.find(follows) ?? all.at(-1)
}

/** What would have been right. */
function Correct({
  current,
  busy,
  onPick,
}: {
  current: Suggestion
  busy: boolean
  onPick: (right: Answer) => void
}) {
  const others = (Object.keys(SUGGESTIONS) as Suggestion[]).filter((s) => s !== current)
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2 text-body-sm">
      What is right?
      {others.map((suggestion) => (
        <SmallButton key={suggestion} onClick={() => onPick(suggestion)} busy={busy}>
          {SUGGESTIONS[suggestion]}
        </SmallButton>
      ))}
      <SmallButton onClick={() => onPick('nothing')} busy={busy}>
        Nothing to do
      </SmallButton>
    </div>
  )
}

function Copy({ lines }: { lines: string[] }) {
  const [copied, setCopied] = useState<boolean | null>(null)
  const text = lines.map((line) => `- ${line}`).join('\n')
  return (
    <SmallButton onClick={() => void copy(text).then(setCopied)}>
      {copied === null ? 'Copy questions' : copied ? 'Copied' : 'Could not copy'}
    </SmallButton>
  )
}
