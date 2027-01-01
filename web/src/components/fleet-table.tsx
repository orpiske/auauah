import { useState } from 'react'
import { BotControls, Problem } from '@/components/bot-controls'
import { Badge } from '@/components/ui/badge'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { NewBot } from '@/components/new-bot'
import { PullFirst } from '@/components/pull-first'
import { SmallButton } from '@/components/ui/small-button'
import { useAction, type Bot, type Machine, type Status } from '@/lib/fleet'
import { relative, stateLabel, version } from '@/lib/format'
import { fullName, pageOf } from '@/lib/links'
import { groups, type Group } from '@/lib/machines'

const STATUS: Record<
  Status,
  { label: string; tone: 'success' | 'info' | 'warning' | 'destructive' | 'muted' }
> = {
  working: { label: 'Working', tone: 'info' },
  idle: { label: 'Idle', tone: 'success' },
  needs_setup: { label: 'Needs setup', tone: 'warning' },
  needs_sign_in: { label: 'Needs sign-in', tone: 'warning' },
  offline: { label: 'Not answering', tone: 'destructive' },
  connecting: { label: 'Connecting', tone: 'muted' },
  starting: { label: 'Starting', tone: 'info' },
  stopping: { label: 'Stopping', tone: 'info' },
  restarting: { label: 'Restarting', tone: 'info' },
  stopped: { label: 'Stopped', tone: 'muted' },
}

/** Without a page to open now, and with nothing to stop. */
const DOWN = new Set<Status>(['stopped', 'starting', 'stopping', 'restarting'])

export function FleetTable({ bots, machines }: { bots: Bot[]; machines: Machine[] }) {
  const parts = groups(bots, machines)
  return (
    <Card>
      <CardHeader className="flex-row items-center justify-between pb-4">
        <CardTitle>Fleet</CardTitle>
        <NewBot machines={machines} />
      </CardHeader>
      {bots.length === 0 ? (
        <p className="border-t border-border p-5 text-body-sm text-muted-foreground">
          No bot yet. Start one with <b>Pull new</b>, or list it in{' '}
          <code className="text-code">auauah.yaml</code>.
        </p>
      ) : (
        <div className="border-t border-border">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Bot</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="max-sm:hidden">Working on</TableHead>
                <TableHead className="max-lg:hidden">Queued</TableHead>
                <TableHead className="max-lg:hidden">Blocked</TableHead>
                <TableHead className="max-lg:hidden">In review</TableHead>
                <TableHead className="max-lg:hidden">Version</TableHead>
              </TableRow>
            </TableHeader>
            {parts.map((part) => (
              <TableBody key={part.title} className="not-last:border-b not-last:border-border">
                {parts.length > 1 && <GroupRow group={part} />}
                {part.bots.map((bot) => (
                  <Row key={bot.name} bot={bot} />
                ))}
              </TableBody>
            ))}
          </Table>
        </div>
      )}
    </Card>
  )
}

/** The name of a machine, above its bots. */
function GroupRow({ group }: { group: Group }) {
  const { title, note } = group
  return (
    <TableRow className="bg-muted/60">
      <th colSpan={7} scope="rowgroup" className="px-5 py-2 text-left text-label">
        {title} <span className="font-normal text-muted-foreground">· {note}</span>
      </th>
    </TableRow>
  )
}

function Row({ bot }: { bot: Bot }) {
  const { label, tone } = STATUS[bot.status]
  // The columns that a narrow screen has no room for.
  const facts = [
    bot.queued > 0 && `${bot.queued} queued`,
    bot.blocked > 0 && `${bot.blocked} blocked`,
    bot.in_review > 0 && `${bot.in_review} in review`,
    version(bot.version, bot.revision),
  ]
  return (
    <TableRow>
      <TableCell>
        <Name bot={bot} />
        <div className="text-label font-normal text-muted-foreground">{bot.repos.join(', ')}</div>
        {!DOWN.has(bot.status) && <BotControls bot={bot} />}
        <div className="mt-1 sm:hidden">
          <Work bot={bot} />
        </div>
        <div className="mt-1 text-label font-normal text-muted-foreground lg:hidden">
          {facts.filter(Boolean).join(' · ')}
        </div>
      </TableCell>
      <TableCell>
        <Badge tone={tone}>{label}</Badge>
      </TableCell>
      <TableCell className="min-w-56 max-sm:hidden">
        <Work bot={bot} />
      </TableCell>
      <TableCell className="max-lg:hidden">{bot.queued}</TableCell>
      <TableCell className="max-lg:hidden">{bot.blocked}</TableCell>
      <TableCell className="max-lg:hidden">{bot.in_review}</TableCell>
      <TableCell className="whitespace-nowrap text-muted-foreground max-lg:hidden">
        {version(bot.version, bot.revision)}
      </TableCell>
    </TableRow>
  )
}

function Name({ bot }: { bot: Bot }) {
  if (!bot.url || DOWN.has(bot.status)) return <span className="font-medium">{bot.name}</span>
  return (
    <a
      href={pageOf(fullName(bot))}
      target="_blank"
      rel="noreferrer"
      className="font-medium text-primary hover:underline"
    >
      {bot.name}
    </a>
  )
}

function Work({ bot }: { bot: Bot }) {
  if (bot.status === 'offline') {
    return (
      <span className="text-muted-foreground">
        {bot.error}
        {bot.seen_at && ` (last answer ${relative(bot.seen_at)})`}
      </span>
    )
  }
  if (bot.status === 'stopped') return <StartBot bot={bot} />
  if (bot.status === 'stopping') {
    return <span className="text-muted-foreground">It gets 30 seconds to end its work.</span>
  }
  if (bot.status === 'starting' || bot.status === 'restarting') {
    return (
      <span className="text-muted-foreground">
        It can take some minutes when its image has to be downloaded.
      </span>
    )
  }
  if (bot.working.length === 0) {
    return <span className="text-muted-foreground">Nothing</span>
  }
  return (
    <ul className="flex flex-col gap-1">
      {bot.working.map((ticket) => (
        <li key={ticket.id}>
          <a
            href={pageOf(fullName(bot), `/tickets/${ticket.id}`)}
            target="_blank"
            rel="noreferrer"
            className="hover:underline"
          >
            {ticket.title}
          </a>
          <div className="text-label font-normal text-muted-foreground">
            {ticket.reference} · {stateLabel(ticket.state)}
          </div>
        </li>
      ))}
    </ul>
  )
}

function StartBot({ bot }: { bot: Bot }) {
  const start = useAction('start')
  const [pull, setPull] = useState(false)
  const { name, host } = bot
  const problem = start.error?.message ?? bot.problem
  return (
    <div className="flex flex-col items-start gap-1.5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <SmallButton
          onClick={() => start.mutate({ name, host, pull })}
          busy={start.isPending}
          label={`Start ${name}`}
        >
          Start
        </SmallButton>
        <PullFirst on={pull} onChange={setPull} label={`Pull the image of ${name} first`} />
      </div>
      {bot.image && (
        <p className="text-label font-normal break-all text-muted-foreground">{bot.image}</p>
      )}
      {problem && <Problem text={problem} />}
    </div>
  )
}
