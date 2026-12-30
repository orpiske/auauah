import { ListCard } from '@/components/list-card'
import { Badge } from '@/components/ui/badge'
import type { GitHub, Thread } from '@/lib/fleet'
import { reasonLabel, relative } from '@/lib/format'
import type { ListId } from '@/lib/summary'

/** The lists that have only links to GitHub. */
type GitHubList = Exclude<ListId, 'attention' | 'your_move' | 'work' | 'stale'>

const TITLES: Record<GitHubList, string> = {
  reviews: 'Reviews asked of you',
  messages: 'Mentions and replies',
  pulls: 'Your open pull requests',
  notifications: 'Other notifications',
}

export const isGitHubList = (id: ListId | null): id is GitHubList => id !== null && id in TITLES

/** One of the lists read from GitHub. */
export function ThreadList({
  github,
  id,
  onClose,
}: {
  github: GitHub
  id: GitHubList
  onClose: () => void
}) {
  const threads = github[id]
  const empty = threads ? 'Nothing here.' : 'This list was not read yet.'
  return (
    <ListCard
      title={TITLES[id]}
      empty={threads?.length ? null : empty}
      footer={footer(github, id)}
      onClose={onClose}
    >
      {threads?.map((thread) => (
        <Row key={`${thread.url} ${thread.title}`} thread={thread} />
      ))}
    </ListCard>
  )
}

function footer(github: GitHub, id: ListId): string | null {
  const withBots = github.reviews_with_bots
  if (id === 'reviews' && withBots > 0) {
    return `${withBots === 1 ? '1 more review is' : `${withBots} more reviews are`} with your bots.`
  }
  if (id === 'notifications' && github.more_notifications) {
    return 'GitHub has older unread notifications that are not listed here.'
  }
  return null
}

function Row({ thread }: { thread: Thread }) {
  const facts = [
    thread.reference,
    thread.author,
    reasonLabel(thread.reason),
    relative(thread.updated_at),
  ]
  return (
    <li>
      <a
        href={thread.url}
        target="_blank"
        rel="noreferrer"
        className="flex items-center gap-3 px-5 py-2 hover:bg-muted/60"
      >
        <span className="min-w-0 flex-1">
          <span className="block truncate text-body-sm">{thread.title}</span>
          <span className="block text-label font-normal text-muted-foreground">
            {facts.filter(Boolean).join(' · ')}
          </span>
        </span>
        {thread.draft && <Badge tone="muted">Draft</Badge>}
        {thread.bot && <Badge tone="info">{thread.bot}</Badge>}
      </a>
    </li>
  )
}
