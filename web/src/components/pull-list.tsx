import type { ReactNode } from 'react'
import { ListCard } from '@/components/list-card'
import { Badge } from '@/components/ui/badge'
import type { Pull, Pulls } from '@/lib/fleet'
import { days, relative } from '@/lib/format'

const NOT_READ = 'This list was not read yet.'

const GROUPS: [Pull['kind'], string][] = [
  ['ready', 'Ready to merge'],
  ['own', 'Yours to fix'],
  ['review', 'Reviews'],
]

export function YourMove({ pulls, onClose }: { pulls: Pulls; onClose: () => void }) {
  const { your_move: list, waiting } = pulls
  const others =
    waiting === 1
      ? '1 more pull request waits for others.'
      : `${waiting} more pull requests wait for others.`
  return (
    <ListCard
      title="Your move"
      empty={list?.length ? null : list ? 'No pull request waits for you.' : NOT_READ}
      footer={waiting > 0 ? others : null}
      onClose={onClose}
    >
      {GROUPS.map(([kind, title]) => (
        <Group key={kind} title={title} pulls={list?.filter((pull) => pull.kind === kind) ?? []} />
      ))}
    </ListCard>
  )
}

function Group({ title, pulls }: { title: string; pulls: Pull[] }) {
  if (pulls.length === 0) return null
  return (
    <li>
      <h3 className="flex gap-2 bg-muted/60 px-5 py-2 text-body-sm font-medium">
        {title}
        <span className="font-normal text-muted-foreground">{pulls.length}</span>
      </h3>
      <ul className="divide-y divide-border">
        {pulls.map((pull) => (
          <Row
            key={pull.url}
            pull={pull}
            when={pull.updated_at && `updated ${relative(pull.updated_at)}`}
          />
        ))}
      </ul>
    </li>
  )
}

export function GoingStale({ pulls, onClose }: { pulls: Pulls; onClose: () => void }) {
  const { stale: list, stale_days: limit } = pulls
  return (
    <ListCard
      title="Going stale"
      empty={list?.length ? null : list ? 'Nothing is stale.' : NOT_READ}
      footer={`No activity for ${limit} days or more, unless a project sets another number.`}
      onClose={onClose}
    >
      {list?.map((pull) => (
        <Row
          key={`${pull.kind} ${pull.url}`}
          pull={pull}
          when={pull.updated_at && `no activity for ${days(pull.updated_at)}`}
          badge={staleBadge(pull)}
        />
      ))}
    </ListCard>
  )
}

function staleBadge({ kind, waits_for }: Pull): ReactNode {
  if (kind === 'own') return <Badge tone="success">Yours</Badge>
  if (kind === 'updates') return <Badge tone="muted">Dependencies</Badge>
  return waits_for && <Badge tone="muted">Waits for {waits_for}</Badge>
}

/** A pull request with what is left to do. */
function Row({ pull, when, badge }: { pull: Pull; when: string | null; badge?: ReactNode }) {
  const facts = [pull.reference, pull.kind !== 'own' && pull.kind !== 'ready' && pull.author, when]
  return (
    <li>
      <a
        href={pull.url}
        target="_blank"
        rel="noreferrer"
        className="flex items-start gap-3 px-5 py-3 hover:bg-muted/60"
      >
        <span className="min-w-0 flex-1 wrap-anywhere">
          <span className="block text-body-sm font-medium">{pull.title}</span>
          <span className="block text-body-sm text-muted-foreground">{pull.what}</span>
          <span className="block text-label font-normal text-muted-foreground">
            {facts.filter(Boolean).join(' · ')}
          </span>
        </span>
        {badge}
      </a>
    </li>
  )
}
