import { useRef, useState } from 'react'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { CloseButton, FOCUS, SmallButton } from '@/components/ui/small-button'
import { WorkRow, type Handling } from '@/components/work-row'
import { relative } from '@/lib/format'
import { entries, first, handle, keyOf, without, type Handled } from '@/lib/handled'
import type { Place } from '@/lib/place'
import { useChange } from '@/lib/use-change'
import {
  groups,
  look,
  setAside,
  shortName,
  showHidden,
  SUGGESTIONS,
  type Board,
  type Group,
  type Project,
} from '@/lib/triage'
import { cn } from '@/lib/utils'

/** Issues of a group shown before "Show more". */
const FIRST = 5
/** Milliseconds in which another click of a double click may come. */
const SETTLE = 500

/** The issues that need a decision, with what the model suggests for each. */
export function WorkList({
  board,
  place,
  onPlace,
  onClose,
}: {
  board: Board
  place: Place
  onPlace: (place: Place) => void
  onClose: () => void
}) {
  // A project may have left the settings since the address was kept.
  const repo = board.projects.find((p) => p.repo === place.project)?.repo ?? null
  const [handled, setHandled] = useState<Handled[]>([])
  const changed = useRef<string | null>(null)
  const settled = useRef(0)
  const all = entries(board.items, handled)
  const shown = all.filter(({ item }) => !repo || item.repo === repo)
  const handling: Handling = {
    takesFocus: (item) => {
      const takes = changed.current === keyOf(item)
      if (takes) changed.current = null
      return takes
    },
    // The second click of a double click is not meant for what moved there.
    claim: () => {
      const counts = Date.now() - settled.current > SETTLE
      if (counts) settled.current = Date.now()
      return counts
    },
    onDone: (item, done) => {
      settled.current = Date.now()
      changed.current = keyOf(item)
      setHandled((known) => handle(known, entries(board.items, known), item, done))
    },
    onUndone: (item) => {
      settled.current = Date.now()
      changed.current = keyOf(item)
      setHandled((known) => without(known, item))
    },
  }
  return (
    <Card>
      <CardHeader className="gap-3 pb-4">
        <div className="flex items-baseline justify-between gap-4">
          <CardTitle>Work to hand out</CardTitle>
          <CloseButton onClick={onClose} />
        </div>
        {board.projects.length > 1 && (
          <Projects
            board={board}
            repo={repo}
            onPick={(project) => onPlace({ ...place, project })}
          />
        )}
      </CardHeader>
      {board.errors.map((error) => (
        <p key={error} role="alert" className="border-t border-border px-5 py-3 text-body-sm">
          {error}
        </p>
      ))}
      {shown.length === 0 && (
        <p className="border-t border-border p-5 text-body-sm text-muted-foreground">
          {board.running ? 'The issues are being read.' : 'No suggestions.'}
        </p>
      )}
      {groups(shown).map((group) => (
        <Section
          key={`${repo} ${group.suggestion}`}
          group={group}
          projects={board.projects}
          handling={handling}
        />
      ))}
      <Footer
        board={board}
        onShowHidden={() =>
          setHandled((known) => known.filter(({ done }) => done !== 'later' && done !== 'nothing'))
        }
      />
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
            'cursor-pointer rounded-full border border-border px-3 py-0.5 text-label font-normal hover:border-primary pointer-coarse:py-2',
            FOCUS,
            of === repo && 'border-primary text-primary',
          )}
        >
          {label}
        </button>
      ))}
    </fieldset>
  )
}

function Section({
  group,
  projects,
  handling,
}: {
  group: Group
  projects: Project[]
  handling: Handling
}) {
  const [all, setAll] = useState(false)
  const { list, suggestion } = group
  const shown = all ? list : first(list, FIRST)
  const waiting = list.filter(({ done }) => done === null).length
  return (
    <section className="border-t border-border">
      <h3 className="flex flex-wrap items-center gap-x-2 gap-y-1 bg-muted/60 px-5 py-2 text-body-sm font-medium">
        {SUGGESTIONS[suggestion]}
        <span className="font-normal text-muted-foreground">{waiting}</span>
      </h3>
      <ul className="divide-y divide-border">
        {shown.map((entry) => (
          <WorkRow key={keyOf(entry.item)} entry={entry} projects={projects} handling={handling} />
        ))}
      </ul>
      {shown.length < list.length && (
        <button
          type="button"
          onClick={() => setAll(true)}
          className="w-full cursor-pointer border-t border-border px-5 py-2 text-left text-body-sm text-primary hover:underline"
        >
          Show {list.length - shown.length} more
        </button>
      )}
    </section>
  )
}

function Footer({ board, onShowHidden }: { board: Board; onShowHidden: () => void }) {
  const start = useChange(look)
  const show = useChange(() => showHidden().then(onShowHidden))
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
        <SmallButton onClick={() => start.mutate(false)} busy={busy}>
          {busy ? 'Reading…' : 'Look again'}
        </SmallButton>
        {outdated > 0 && (
          <SmallButton onClick={() => start.mutate(true)} busy={busy}>
            Judge those {outdated} again
          </SmallButton>
        )}
        {hidden > 0 && (
          <SmallButton onClick={() => show.mutate(undefined)} busy={show.isPending}>
            Show the hidden ones
          </SmallButton>
        )}
      </div>
    </div>
  )
}
