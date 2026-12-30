import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState, type ReactNode } from 'react'
import { Badge } from '@/components/ui/badge'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { copy } from '@/lib/copy'
import { relative } from '@/lib/format'
import {
  answer,
  apply,
  groups,
  labelFor,
  look,
  setAside,
  shortName,
  showHidden,
  SUGGESTIONS,
  SURE,
  type Answer,
  type Board,
  type Group,
  type Item,
  type Project,
  type Suggestion,
} from '@/lib/triage'
import { cn } from '@/lib/utils'

/** Issues of a group shown before "Show more". */
const FIRST = 5
const FOCUS = 'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring'

/** The issues that need a decision, with what the model suggests for each. */
export function WorkList({ board, onClose }: { board: Board; onClose: () => void }) {
  const [repo, setRepo] = useState<string | null>(null)
  const items = board.items.filter((item) => !repo || item.repo === repo)
  return (
    <Card>
      <CardHeader className="gap-3 pb-4">
        <div className="flex items-baseline justify-between gap-4">
          <CardTitle>Work to hand out</CardTitle>
          <button
            type="button"
            onClick={onClose}
            className="cursor-pointer text-body-sm text-primary hover:underline"
          >
            Close
          </button>
        </div>
        {board.projects.length > 1 && <Projects board={board} repo={repo} onPick={setRepo} />}
      </CardHeader>
      {board.errors.map((error) => (
        <p key={error} role="alert" className="border-t border-border px-5 py-3 text-body-sm">
          {error}
        </p>
      ))}
      {items.length === 0 && (
        <p className="border-t border-border p-5 text-body-sm text-muted-foreground">
          {board.running ? 'The issues are being read.' : 'No suggestions.'}
        </p>
      )}
      {groups(items, board.projects).map((group) => (
        <Section key={`${repo} ${group.suggestion}`} group={group} projects={board.projects} />
      ))}
      <Footer board={board} />
    </Card>
  )
}

function Projects({
  board,
  repo,
  onPick,
}: {
  board: Board
  repo: string | null
  onPick: (repo: string | null) => void
}) {
  const count = (of: string) => board.items.filter((item) => item.repo === of).length
  const choices = [
    { of: null, label: `All ${board.items.length}` },
    ...board.projects.map((p) => ({
      of: p.repo,
      label: `${shortName(p.repo, board.projects)} ${count(p.repo)}`,
    })),
  ]
  return (
    <fieldset className="flex flex-wrap gap-1.5" aria-label="Project">
      {choices.map(({ of, label }) => (
        <button
          key={label}
          type="button"
          aria-pressed={of === repo}
          onClick={() => onPick(of)}
          className={cn(
            'cursor-pointer rounded-full border border-border px-3 py-0.5 text-label font-normal hover:border-primary',
            FOCUS,
            of === repo && 'border-primary bg-primary/10 text-primary',
          )}
        >
          {label}
        </button>
      ))}
    </fieldset>
  )
}

function Section({ group, projects }: { group: Group; projects: Project[] }) {
  const [all, setAll] = useState(false)
  const { items, labels, suggestion } = group
  const shown = all ? items : items.slice(0, FIRST)
  return (
    <section className="border-t border-border">
      <h3 className="flex flex-wrap items-center gap-x-2 gap-y-1 bg-muted/60 px-5 py-2 text-body-sm font-medium">
        {SUGGESTIONS[suggestion]}
        <span className="font-normal text-muted-foreground">{items.length}</span>
        {labels.length > 0 && (
          <span className="ml-auto text-label font-normal text-muted-foreground">
            Label to add:{' '}
            {labels.map((label) => (
              <code key={label} className="ml-1 rounded bg-card px-1.5 py-0.5">
                {label}
              </code>
            ))}
          </span>
        )}
      </h3>
      <ul className="divide-y divide-border">
        {shown.map((item) => (
          <Row key={`${item.repo}#${item.number}`} item={item} projects={projects} />
        ))}
      </ul>
      {shown.length < items.length && (
        <button
          type="button"
          onClick={() => setAll(true)}
          className="w-full cursor-pointer border-t border-border px-5 py-2 text-left text-body-sm text-primary hover:underline"
        >
          Show {items.length - shown.length} more
        </button>
      )}
    </section>
  )
}

/** Change something, then read the suggestions again. */
function useChange<T>(change: (value: T) => Promise<void>) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: change,
    onSettled: () => client.invalidateQueries({ queryKey: ['triage'] }),
  })
}

function Row({ item, projects }: { item: Item; projects: Project[] }) {
  const [wrong, setWrong] = useState(false)
  const say = useChange((said: Answer) => answer(item, said))
  const add = useChange(() => apply(item))
  const label = labelFor(item.suggestion, item.repo, projects)
  const busy = say.isPending || add.isPending
  const facts = [
    `${shortName(item.repo, projects)} #${item.number}`,
    !item.corrected && SURE[item.confidence],
  ]
  return (
    <li className="px-5 py-3">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:gap-4">
        <div className="min-w-0 flex-1 wrap-anywhere">
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className="text-body-sm font-medium hover:underline"
          >
            {item.title}
          </a>
          <p className="text-body-sm text-muted-foreground">{item.reason}</p>
          {item.missing.length > 0 && (
            <ul className="mt-1 list-disc pl-5 text-body-sm text-muted-foreground">
              {item.missing.map((missing) => (
                <li key={missing}>{missing}</li>
              ))}
            </ul>
          )}
          <p className="mt-1 flex items-center gap-2 text-label font-normal text-muted-foreground">
            {facts.filter(Boolean).join(' · ')}
            {item.corrected && <Badge tone="info">You said so</Badge>}
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap gap-2">
          {item.suggestion === 'ask' && item.missing.length > 0 && <Copy lines={item.missing} />}
          {label && (
            <Small
              primary
              title={`Add the label ${label} on GitHub`}
              onClick={() => add.mutate(undefined)}
              disabled={busy}
            >
              {add.isPending ? 'Adding…' : 'Apply'}
            </Small>
          )}
          <Small onClick={() => say.mutate('later')} disabled={busy}>
            Not now
          </Small>
          <Small onClick={() => setWrong(!wrong)} disabled={busy} expanded={wrong}>
            Wrong
          </Small>
        </div>
      </div>
      {wrong && (
        <Correct current={item.suggestion} disabled={busy} onPick={(said) => say.mutate(said)} />
      )}
      {add.isError && (
        <p role="alert" className="mt-2 text-body-sm text-destructive">
          The label was not added: {add.error.message}.
        </p>
      )}
      {say.isError && (
        <p role="alert" className="mt-2 text-body-sm text-destructive">
          This was not saved. {say.error.message}.
        </p>
      )}
    </li>
  )
}

/** What would have been right. */
function Correct({
  current,
  disabled,
  onPick,
}: {
  current: Suggestion
  disabled: boolean
  onPick: (said: Answer) => void
}) {
  const others = (Object.keys(SUGGESTIONS) as Suggestion[]).filter((s) => s !== current)
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2 text-body-sm">
      What is right?
      {others.map((suggestion) => (
        <Small key={suggestion} onClick={() => onPick(suggestion)} disabled={disabled}>
          {SUGGESTIONS[suggestion]}
        </Small>
      ))}
      <Small onClick={() => onPick('nothing')} disabled={disabled}>
        Nothing to do
      </Small>
    </div>
  )
}

function Copy({ lines }: { lines: string[] }) {
  const [copied, setCopied] = useState<boolean | null>(null)
  const text = lines.map((line) => `- ${line}`).join('\n')
  return (
    <Small onClick={() => void copy(text).then(setCopied)}>
      {copied === null ? 'Copy questions' : copied ? 'Copied' : 'Could not copy'}
    </Small>
  )
}

function Small({
  children,
  onClick,
  disabled,
  expanded,
  primary,
  title,
}: {
  children: ReactNode
  onClick: () => void
  disabled?: boolean
  expanded?: boolean
  primary?: boolean
  title?: string
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-expanded={expanded}
      title={title}
      className={cn(
        'cursor-pointer rounded-md border border-border px-2.5 py-1 text-label font-normal hover:border-primary disabled:cursor-default disabled:opacity-50',
        FOCUS,
        expanded && 'border-primary',
        primary && 'border-primary bg-primary text-primary-foreground hover:bg-primary/90',
      )}
    >
      {children}
    </button>
  )
}

function Footer({ board }: { board: Board }) {
  const start = useChange(look)
  const show = useChange(showHidden)
  const busy = board.running !== null || start.isPending
  const { hidden, outdated, unjudged } = board
  return (
    <div className="flex flex-col gap-2 border-t border-border px-5 py-3 text-body-sm text-muted-foreground">
      <p>
        {[
          board.read_at && `Read ${relative(board.read_at)}.`,
          setAside(board.set_aside),
          unjudged > 0 && `${unjudged} not judged${board.model ? ' yet' : ': there is no model'}.`,
          hidden > 0 && `${hidden} hidden until they change.`,
          outdated > 0 && `${outdated} judged with an earlier prompt or model.`,
        ]
          .filter(Boolean)
          .join(' ')}
      </p>
      <div className="flex flex-wrap gap-2 text-foreground">
        <Small onClick={() => start.mutate(false)} disabled={busy}>
          {busy ? 'Reading…' : 'Look again'}
        </Small>
        {outdated > 0 && (
          <Small onClick={() => start.mutate(true)} disabled={busy}>
            Judge those {outdated} again
          </Small>
        )}
        {hidden > 0 && (
          <Small onClick={() => show.mutate(undefined)} disabled={show.isPending}>
            Show the hidden ones
          </Small>
        )}
      </div>
    </div>
  )
}
