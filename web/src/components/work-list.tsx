import { useRef, useState } from 'react'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { CloseButton, FOCUS, SmallButton } from '@/components/ui/small-button'
import { WorkRow, type Handling } from '@/components/work-row'
import { relative } from '@/lib/format'
import { entries, first, handle, keyOf, without, type Entry, type Handled } from '@/lib/handled'
import type { Place } from '@/lib/place'
import { useChange } from '@/lib/use-change'
import {
  groups,
  look,
  setAside,
  SHORT,
  shortName,
  showHidden,
  SUGGESTIONS,
  type Board,
  type Group,
  type Project,
  type Suggestion,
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
  const only = place.suggestion
  const [handled, setHandled] = useState<Handled[]>([])
  const changed = useRef<string | null>(null)
  const settled = useRef(0)
  const all = entries(board.items, handled)
  const ofProject = all.filter(({ item }) => !repo || item.repo === repo)
  const shown = ofProject.filter(({ item }) => !only || item.suggestion === only)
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
        <div className="flex flex-col gap-2">
          {board.projects.length > 1 && (
            <Chips
              label="Project"
              choices={projectChoices(board)}
              chosen={repo}
              onPick={(project) => onPlace({ ...place, project })}
            />
          )}
          <Chips
            label="Suggestion"
            choices={suggestionChoices(ofProject)}
            chosen={only}
            onPick={(suggestion) => onPlace({ ...place, suggestion })}
          />
        </div>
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
          key={`${repo} ${only} ${group.suggestion}`}
          whole={only !== null}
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

interface Choice<T> {
  /** Null for no limit. */
  value: T | null
  label: string
}

function projectChoices({ items, projects }: Board): Choice<string>[] {
  const count = (repo: string) => items.filter((item) => item.repo === repo).length
  const each = projects.map(({ repo }) => ({
    value: repo,
    label: `${shortName(repo, projects)} ${count(repo)}`,
  }))
  return [{ value: null, label: `All ${items.length}` }, ...each]
}

/** The suggestions with how many issues of each wait for the person. */
function suggestionChoices(list: Entry[]): Choice<Suggestion>[] {
  const waits = list.filter(({ done }) => done === null)
  const count = (of: Suggestion) => waits.filter(({ item }) => item.suggestion === of).length
  const each = (Object.keys(SHORT) as Suggestion[]).map((value) => ({
    value,
    label: `${SHORT[value]} ${count(value)}`,
  }))
  return [{ value: null, label: 'Any suggestion' }, ...each]
}

/** Buttons that limit the list, of which one is chosen. */
function Chips<T extends string>({
  label,
  choices,
  chosen,
  onPick,
}: {
  label: string
  choices: Choice<T>[]
  chosen: T | null
  onPick: (value: T | null) => void
}) {
  return (
    <fieldset className="flex flex-wrap gap-1.5" aria-label={label}>
      {choices.map(({ value, label: text }) => (
        <button
          key={value}
          type="button"
          aria-pressed={value === chosen}
          onClick={() => onPick(value)}
          className={cn(
            'cursor-pointer rounded-full border border-border px-3 py-0.5 text-label font-normal hover:border-primary pointer-coarse:py-2',
            FOCUS,
            value === chosen && 'border-primary text-primary',
          )}
        >
          {text}
        </button>
      ))}
    </fieldset>
  )
}

function Section({
  group,
  whole,
  projects,
  handling,
}: {
  group: Group
  /** Show all of it from the start. */
  whole: boolean
  projects: Project[]
  handling: Handling
}) {
  const [all, setAll] = useState(whole)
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
