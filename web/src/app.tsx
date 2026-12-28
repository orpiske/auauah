import { useQuery } from '@tanstack/react-query'
import { useState, type ReactNode } from 'react'
import { FleetTable } from '@/components/fleet-table'
import { NeedsYou } from '@/components/needs-you'
import { ThreadList } from '@/components/thread-list'
import { Tiles } from '@/components/tiles'
import { Skeleton } from '@/components/ui/skeleton'
import { fleetQuery, type Fleet } from '@/lib/fleet'
import { tiles, type ListId } from '@/lib/summary'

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
  const close = () => setOpen(null)
  return (
    <>
      <Tiles tiles={tiles(fleet)} open={open} onToggle={(id) => setOpen(id === open ? null : id)} />
      {open === 'attention' && <NeedsYou items={fleet.attention} onClose={close} />}
      {open && open !== 'attention' && fleet.github && (
        <ThreadList github={fleet.github} id={open} onClose={close} />
      )}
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
