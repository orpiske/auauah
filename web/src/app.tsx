import { useQuery } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { FleetTable } from '@/components/fleet-table'
import { GitHubCard } from '@/components/github-card'
import { NeedsYou } from '@/components/needs-you'
import { Skeleton } from '@/components/ui/skeleton'
import { fleetQuery } from '@/lib/fleet'

export function App() {
  const { data: fleet, isError } = useQuery(fleetQuery)
  return (
    <main className="mx-auto flex w-full max-w-content flex-col gap-6 px-(--layout-gutter) py-8">
      <h1 className="text-heading">Auauah</h1>
      {isError && <Notice>Auauah is not answering. This page shows what it knew last.</Notice>}
      {fleet?.discovery_error && <Notice>{fleet.discovery_error}</Notice>}
      {fleet && (fleet.ready || fleet.bots.length > 0) ? (
        <>
          <NeedsYou items={fleet.attention} />
          {fleet.github && <GitHubCard github={fleet.github} />}
          <FleetTable bots={fleet.bots} />
        </>
      ) : (
        !isError && <Skeleton className="h-64" />
      )}
    </main>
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
