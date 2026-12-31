import { useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, type ReactNode } from 'react'
import { FleetTable } from '@/components/fleet-table'
import { NeedsYou } from '@/components/needs-you'
import { MetricsPage } from '@/components/metrics-page'
import { Notice } from '@/components/notice'
import { GoingStale, YourMove } from '@/components/pull-list'
import { ThreadList } from '@/components/thread-list'
import { Tabs } from '@/components/tabs'
import { cardId, Tiles } from '@/components/tiles'
import { WorkList } from '@/components/work-list'
import { Skeleton } from '@/components/ui/skeleton'
import { fleetQuery, type Fleet } from '@/lib/fleet'
import { useMetricsPlace } from '@/lib/metrics-place'
import { goTo, NOWHERE, usePlace } from '@/lib/place'
import { tiles } from '@/lib/summary'
import { showInTab } from '@/lib/tab'
import { boardQuery, workTile } from '@/lib/triage'

export function App() {
  const { data: fleet, isError } = useQuery(fleetQuery)
  const waiting = fleet?.attention.length ?? 0
  useEffect(() => showInTab(waiting), [waiting])
  const numbers = useMetricsPlace()
  const login = fleet?.github?.login
  if (numbers) {
    return (
      <Main>
        <Top open="metrics" login={login} />
        <MetricsPage place={numbers} />
      </Main>
    )
  }
  return (
    <Main>
      <Top open="home" login={login} numbers={Boolean(fleet?.github)} />
      {isError && (
        <Notice>Auauah is not answering. {fleet && 'This page shows what it knew last.'}</Notice>
      )}
      {fleet?.discovery_error && <Notice>{fleet.discovery_error}</Notice>}
      {fleet?.github?.errors.map((error) => (
        <Notice key={error}>{error}</Notice>
      ))}
      {fleet?.pulls?.errors.map((error) => (
        <Notice key={error}>{error}</Notice>
      ))}
      {fleet && (fleet.ready || fleet.bots.length > 0) ? (
        <Dashboard fleet={fleet} />
      ) : (
        !isError && <Skeleton className="h-64" />
      )}
    </Main>
  )
}

/** The name of the page and the tabs of its views. */
function Top({
  open,
  login,
  numbers = true,
}: {
  open: 'home' | 'metrics'
  login?: string | null
  /** Whether there are numbers: they come from GitHub. */
  numbers?: boolean
}) {
  return (
    <header className="flex flex-col gap-3 print:hidden">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h1 className="text-heading">Auauah</h1>
        {login && <p className="text-body-sm text-muted-foreground">GitHub as {login}</p>}
      </div>
      {numbers && (
        <Tabs
          label="Views"
          open={open}
          tabs={[
            { id: 'home', label: 'Bots', href: '#home' },
            { id: 'metrics', label: 'Your numbers', href: '#metrics' },
          ]}
        />
      )}
    </header>
  )
}

function Main({ children }: { children: ReactNode }) {
  return (
    <main className="mx-auto flex w-full max-w-content flex-col gap-6 px-(--layout-gutter) py-8">
      {children}
    </main>
  )
}

/** Show a list that opens below the cards of a narrow screen. */
function reveal(list: HTMLElement | null) {
  if (window.matchMedia('(max-width: 639px)').matches) list?.scrollIntoView()
}

function Dashboard({ fleet }: { fleet: Fleet }) {
  const place = usePlace()
  const open = place.list
  const { data: board, error } = useQuery(boardQuery)
  const { github, pulls } = fleet
  const cards = tiles(fleet, board ? workTile(board) : null)
  const close = useCallback(() => {
    if (!open) return
    document.getElementById(cardId(open))?.focus()
    goTo(NOWHERE)
  }, [open])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === 'Escape' && close()
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [close])
  const openList = (): ReactNode => {
    if (open === 'attention') return <NeedsYou items={fleet.attention} onClose={close} />
    if (open === 'work') {
      return board && <WorkList board={board} place={place} onPlace={goTo} onClose={close} />
    }
    if (open === 'your_move') return pulls && <YourMove pulls={pulls} onClose={close} />
    if (open === 'stale') return pulls && <GoingStale pulls={pulls} onClose={close} />
    return github && open && <ThreadList github={github} id={open} onClose={close} />
  }
  const list = openList()
  return (
    <>
      <Tiles
        tiles={cards}
        open={open}
        onToggle={(id) => goTo({ ...NOWHERE, list: id === open ? null : id })}
      />
      {error && <Notice>The suggestions cannot be read: {error.message}.</Notice>}
      {list && (
        <div key={open} ref={reveal} className="scroll-mt-4">
          {list}
        </div>
      )}
      <FleetTable bots={fleet.bots} />
    </>
  )
}
