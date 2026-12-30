import { useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { FleetTable } from '@/components/fleet-table'
import { NeedsYou } from '@/components/needs-you'
import { GoingStale, YourMove } from '@/components/pull-list'
import { isGitHubList, ThreadList } from '@/components/thread-list'
import { cardId, Tiles } from '@/components/tiles'
import { WorkList } from '@/components/work-list'
import { Skeleton } from '@/components/ui/skeleton'
import { fleetQuery, type Fleet } from '@/lib/fleet'
import { tiles, type ListId } from '@/lib/summary'
import { boardQuery, workTile } from '@/lib/triage'

export function App() {
  const { data: fleet, isError } = useQuery(fleetQuery)
  const login = fleet?.github?.login
  return (
    <main className="mx-auto flex w-full max-w-content flex-col gap-6 px-(--layout-gutter) py-8">
      <div className="flex items-baseline justify-between gap-4">
        <h1 className="text-heading">Auauah</h1>
        {login && <p className="text-body-sm text-muted-foreground">GitHub as {login}</p>}
      </div>
      {isError && <Notice>Auauah is not answering. This page shows what it knew last.</Notice>}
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
    </main>
  )
}

function Dashboard({ fleet }: { fleet: Fleet }) {
  const [open, setOpen] = useState<ListId | null>(null)
  const { data: board } = useQuery(boardQuery)
  const { github, pulls } = fleet
  const cards = tiles(fleet, board ? workTile(board) : null)
  const close = useCallback(() => {
    if (open) document.getElementById(cardId(open))?.focus()
    setOpen(null)
  }, [open])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === 'Escape' && close()
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [close])
  return (
    <>
      <Tiles tiles={cards} open={open} onToggle={(id) => setOpen(id === open ? null : id)} />
      {open === 'attention' && <NeedsYou items={fleet.attention} onClose={close} />}
      {open === 'work' && board && <WorkList board={board} onClose={close} />}
      {pulls && open === 'your_move' && <YourMove pulls={pulls} onClose={close} />}
      {pulls && open === 'stale' && <GoingStale pulls={pulls} onClose={close} />}
      {github && isGitHubList(open) && <ThreadList github={github} id={open} onClose={close} />}
      <FleetTable bots={fleet.bots} />
    </>
  )
}

function Notice({ children }: { children: ReactNode }) {
  return (
    <p
      role="alert"
      className="rounded-md border border-warning/40 bg-warning/10 px-4 py-3 text-body-sm"
    >
      {children}
    </p>
  )
}
