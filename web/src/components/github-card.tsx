import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import type { GitHub, Thread } from '@/lib/fleet'
import { reasonLabel, relative } from '@/lib/format'

/** Rows of a list before "Show all". */
const FEW = 5

export function GitHubCard({ github }: { github: GitHub }) {
  const { reviews, messages, pulls, notifications, reviews_with_bots: withBots } = github
  const empty = [reviews, messages, pulls, notifications].every((list) => list.length === 0)
  return (
    <Card>
      <CardHeader className="pb-4">
        <CardTitle>
          GitHub
          {github.login && (
            <span className="font-normal text-muted-foreground"> as {github.login}</span>
          )}
        </CardTitle>
      </CardHeader>
      {github.errors.map((error) => (
        <p key={error} role="alert" className="border-t border-border px-5 py-3 text-body-sm">
          {error}
        </p>
      ))}
      {empty && github.errors.length === 0 && (
        <p className="border-t border-border p-5 text-body-sm text-muted-foreground">
          {github.ready ? 'Nothing waits for you on GitHub.' : 'Reading GitHub.'}
        </p>
      )}
      <Threads title="Reviews asked of you" threads={reviews} />
      {withBots > 0 && (
        <p className="border-t border-border px-5 py-3 text-body-sm text-muted-foreground">
          {withBots === 1 ? '1 more review is' : `${withBots} more reviews are`} with your bots.
        </p>
      )}
      <Threads title="Mentions and replies" threads={messages} />
      <Threads title="Your open pull requests" threads={pulls} />
      <Threads title="Other notifications" threads={notifications} />
    </Card>
  )
}

function Threads({ title, threads }: { title: string; threads: Thread[] }) {
  const [all, setAll] = useState(false)
  if (threads.length === 0) return null
  const shown = all ? threads : threads.slice(0, FEW)
  return (
    <section className="border-t border-border">
      <h3 className="px-5 pt-4 pb-1 text-body-sm font-medium">
        {title} ({threads.length})
      </h3>
      <ul>
        {shown.map((thread) => (
          <Row key={`${thread.url} ${thread.title}`} thread={thread} />
        ))}
      </ul>
      {threads.length > FEW && (
        <button
          type="button"
          aria-expanded={all}
          onClick={() => setAll(!all)}
          className="cursor-pointer px-5 pt-1 pb-3 text-body-sm text-primary hover:underline"
        >
          {all ? 'Show fewer' : `Show all ${threads.length}`}
        </button>
      )}
    </section>
  )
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
