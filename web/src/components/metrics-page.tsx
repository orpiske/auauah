import { useQuery } from '@tanstack/react-query'
import { type ReactNode } from 'react'
import { Notice } from '@/components/notice'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { FOCUS, SmallButton } from '@/components/ui/small-button'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { Tabs } from '@/components/tabs'
import { WeekBars } from '@/components/week-bars'
import { relative } from '@/lib/format'
import {
  change,
  metricsQuery,
  value,
  type BotNumbers,
  type Look,
  type Metrics,
  type ProjectNumbers,
  type Report,
  type Row,
} from '@/lib/metrics'
import { formatMetrics, type MetricsPlace, type View } from '@/lib/metrics-place'
import { cn } from '@/lib/utils'

/** The person's own numbers for a week. It prints as a report. */
export function MetricsPage({ place }: { place: MetricsPlace }) {
  const { week, view } = place
  const { data, error } = useQuery(metricsQuery(week))
  const report = data?.report
  return (
    <>
      <Header metrics={data ?? null} place={place} />
      {error && <Notice>Your numbers cannot be read: {error.message}.</Notice>}
      {data?.error && <Notice>GitHub cannot be read: {data.error}.</Notice>}
      {data === null && <Notice>The settings turn GitHub off, so there are no numbers.</Notice>}
      {report ? (
        <ReportView report={report} view={view} />
      ) : (
        !error && data !== null && <Reading metrics={data} />
      )}
    </>
  )
}

function Header({ metrics, place }: { metrics: Metrics | null; place: MetricsPlace }) {
  const report = metrics?.report
  const weeks = metrics?.weeks ?? []
  const open = report?.id ?? place.week ?? ''
  return (
    <div className="flex flex-wrap items-end justify-between gap-x-4 gap-y-3">
      <div>
        <h2 className="text-heading">
          <span className="hidden print:inline">Your numbers, </span>
          {report ? report.label : 'What got finished'}
        </h2>
        <p className="text-body-sm text-muted-foreground print:hidden">
          {report?.so_far && 'So far. '}
          {metrics?.read_at && `GitHub read ${relative(metrics.read_at)}`}
        </p>
      </div>
      {report && (
        <div className="flex flex-wrap items-center gap-2 print:hidden">
          <select
            aria-label="Week"
            value={open}
            onChange={(event) => {
              window.location.hash = formatMetrics(event.target.value, place.view)
            }}
            className={cn(
              'max-w-full rounded-md border border-border bg-card px-2.5 py-1 text-label font-normal pointer-coarse:py-2.5',
              FOCUS,
            )}
          >
            {weeks.map(({ id, label }) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
          <a
            href={`/api/metrics/report.md?week=${open}`}
            className={cn(
              'rounded-md border border-border px-2.5 py-1 text-label font-normal hover:border-primary pointer-coarse:py-2.5',
              FOCUS,
            )}
          >
            Download as Markdown
          </a>
          <SmallButton onClick={() => window.print()}>Print or save as PDF</SmallButton>
        </div>
      )}
    </div>
  )
}

function Reading({ metrics }: { metrics?: Metrics }) {
  const running = metrics?.running
  return (
    <>
      {running && (
        <output className="block text-body-sm text-muted-foreground">
          Reading your pull requests of the last weeks
          {running.total > 0 && `: ${running.done} of ${running.total}`}. The first time takes a few
          minutes.
        </output>
      )}
      <Skeleton className="h-64" />
    </>
  )
}

/** One tab of the report. The others only print. */
function Panel({ open, children }: { open: boolean; children: ReactNode }) {
  return <div className={cn('flex-col gap-6 print:flex', open ? 'flex' : 'hidden')}>{children}</div>
}

function ReportView({ report, view }: { report: Report; view: View }) {
  const { projects, bots, look } = report
  const tab = (id: View, label: string, count?: number) => ({
    id,
    label,
    count,
    href: formatMetrics(report.id, id),
  })
  const tabs = [
    tab('overview', 'Overview'),
    tab('numbers', 'All numbers'),
    ...(projects.length ? [tab('projects', 'Projects')] : []),
    ...(bots.length ? [tab('bots', 'Bots')] : []),
    ...(look.length ? [tab('look', 'Worth a look', look.length)] : []),
  ]
  // Another week may not have the tab that was open.
  const open = tabs.some(({ id }) => id === view) ? view : 'overview'
  return (
    <>
      <Tabs label="Your numbers" tabs={tabs} open={open} />
      <Panel open={open === 'overview'}>
        <Overview report={report} />
      </Panel>
      <Panel open={open === 'numbers'}>
        <AllNumbers report={report} />
      </Panel>
      <Panel open={open === 'projects'}>
        <Projects projects={projects} />
      </Panel>
      <Panel open={open === 'bots'}>
        <Bots bots={bots} />
      </Panel>
      <Panel open={open === 'look'}>
        <WorthALook look={look} />
      </Panel>
      <Panel open={open === 'numbers'}>
        <HowItWasCounted notes={report.notes} />
      </Panel>
    </>
  )
}

function Overview({ report }: { report: Report }) {
  const row = (id: string) => report.rows.find((r) => r.id === id)
  const tiles = ['touches', 'one_round', 'review_wait', 'bot_wait', 'own_time']
  const large = tiles.map(row).filter((r) => r !== undefined)
  return (
    <>
      <p className="max-w-prose text-body-lg">{report.summary.join(' ')}</p>
      <div className="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4">
        {large.slice(0, 4).map((r) => (
          <NumberTile key={r.id} row={r} soFar={report.so_far} />
        ))}
      </div>
      <div className="grid gap-3 sm:gap-4 lg:grid-cols-2 print:grid-cols-2">
        <WeekBars
          title="Pull requests merged each week"
          weeks={report.weeks}
          open={report.id}
          unit="count"
          read={(week) => week.merged}
        />
        <WeekBars
          title="Touches per merged pull request"
          weeks={report.weeks}
          open={report.id}
          unit="ratio"
          read={(week) => week.touches_per_merge}
        />
      </div>
    </>
  )
}

const TONES = { better: 'text-success', worse: 'text-warning', same: 'text-muted-foreground' }

function Compared({ row, soFar }: { row: Row; soFar: boolean }) {
  const compared = change(row, soFar)
  return compared && <span className={TONES[compared.tone]}>{compared.text}</span>
}

function NumberTile({ row, soFar }: { row: Row; soFar: boolean }) {
  return (
    <Card className="break-inside-avoid p-4">
      <p className="text-body-sm font-medium">{row.label}</p>
      <p className="my-1 text-4xl font-semibold">{value(row.unit, row.now)}</p>
      <p className="min-h-5 text-label font-normal">
        <Compared row={row} soFar={soFar} />
      </p>
    </Card>
  )
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <Card className="break-inside-avoid">
      <CardHeader className="pb-4">
        <CardTitle>{title}</CardTitle>
      </CardHeader>
      <div className="border-t border-border">{children}</div>
    </Card>
  )
}

const RIGHT = 'text-right whitespace-nowrap tabular-nums'

function AllNumbers({ report }: { report: Report }) {
  return (
    <Section title="All numbers">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Metric</TableHead>
            <TableHead className="text-right">{report.so_far ? 'So far' : 'This week'}</TableHead>
            <TableHead className="text-right">Week before</TableHead>
            <TableHead className="text-right">Usual</TableHead>
            <TableHead className="max-md:hidden">Behind it</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {report.rows.map((row) => (
            <TableRow key={row.id}>
              <TableCell>{row.label}</TableCell>
              <TableCell className={cn(RIGHT, 'font-medium')}>{value(row.unit, row.now)}</TableCell>
              <TableCell className={RIGHT}>{value(row.unit, row.before)}</TableCell>
              <TableCell className={RIGHT}>{value(row.unit, row.usual)}</TableCell>
              <TableCell className="text-muted-foreground max-md:hidden">{row.note}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Section>
  )
}

function Projects({ projects }: { projects: ProjectNumbers[] }) {
  if (projects.length === 0) return null
  return (
    <Section title="Projects">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Project</TableHead>
            <TableHead className="text-right">Yours merged</TableHead>
            <TableHead className="text-right">For others</TableHead>
            <TableHead className="text-right max-sm:hidden">Updates</TableHead>
            <TableHead className="text-right max-sm:hidden">Reviewed</TableHead>
            <TableHead className="text-right max-sm:hidden">Wait for you</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {projects.map((p) => (
            <TableRow key={p.repo}>
              <TableCell className="break-all">{p.repo}</TableCell>
              <TableCell className={RIGHT}>{p.merged_own}</TableCell>
              <TableCell className={RIGHT}>{p.merged_others}</TableCell>
              <TableCell className={cn(RIGHT, 'max-sm:hidden')}>{p.merged_updates}</TableCell>
              <TableCell className={cn(RIGHT, 'max-sm:hidden')}>{p.reviewed}</TableCell>
              <TableCell className={cn(RIGHT, 'max-sm:hidden')}>{value('time', p.wait)}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Section>
  )
}

function Bots({ bots }: { bots: BotNumbers[] }) {
  if (bots.length === 0) return null
  return (
    <Section title="Bots">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Bot</TableHead>
            <TableHead className="text-right">Merged</TableHead>
            <TableHead className="text-right">Without your help</TableHead>
            <TableHead className="text-right max-sm:hidden">Waited for you</TableHead>
            <TableHead className="text-right">Cost</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {bots.map((bot) => (
            <TableRow key={bot.name}>
              <TableCell>{bot.name}</TableCell>
              <TableCell className={RIGHT}>{bot.merged}</TableCell>
              <TableCell className={RIGHT}>{bot.unattended}</TableCell>
              <TableCell className={cn(RIGHT, 'max-sm:hidden')}>
                {value('time', bot.wait)}
              </TableCell>
              <TableCell className={RIGHT}>
                {value('usd', bot.sessions > bot.unpriced ? bot.usd : null)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Section>
  )
}

function WorthALook({ look }: { look: Look[] }) {
  if (look.length === 0) return null
  return (
    <Section title="Worth a look">
      <ul className="divide-y divide-border">
        {look.map(({ reference, title, url, why }) => (
          <li key={url + why} className="flex flex-col gap-0.5 px-5 py-3 text-body-sm">
            <a href={url} target="_blank" rel="noreferrer" className="hover:underline">
              {title}
            </a>
            <span className="text-muted-foreground">
              {reference}. {why}
            </span>
          </li>
        ))}
      </ul>
    </Section>
  )
}

function HowItWasCounted({ notes }: { notes: string[] }) {
  return (
    <Section title="How it was counted">
      <ul className="flex list-disc flex-col gap-1.5 py-4 pr-5 pl-9 text-body-sm text-muted-foreground">
        <li>
          A touch is a review, a comment, a merge or an answer to a bot. What you do on one pull
          request within 10 minutes is one touch, and so is a batch of merges. What says that an AI
          wrote it is none.
        </li>
        <li>
          Waits and times are medians, with nights and weekends. “Usual” is the median of the four
          weeks before.
        </li>
        <li>Rework is a merged pull request that a fix or a revert names within 14 days.</li>
        <li>Updates of dependencies are only in their own column.</li>
        {notes.map((note) => (
          <li key={note}>{note}</li>
        ))}
      </ul>
    </Section>
  )
}
