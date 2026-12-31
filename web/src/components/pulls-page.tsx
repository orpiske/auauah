import { useQuery } from '@tanstack/react-query'
import { Notice } from '@/components/notice'
import { GoingStale, YourMove } from '@/components/pull-list'
import { SafeList } from '@/components/safe-list'
import { Tabs } from '@/components/tabs'
import { Skeleton } from '@/components/ui/skeleton'
import type { Pulls } from '@/lib/fleet'
import type { PullListId } from '@/lib/place'
import { safeQuery } from '@/lib/safe'

/** The pull requests, by what there is to do with them. */
export function PullsPage({ open, pulls }: { open: PullListId; pulls: Pulls }) {
  const { data: safe, error } = useQuery(safeQuery)
  const { your_move: yourMove, stale } = pulls
  const errors = [...new Set([...(safe?.errors ?? []), ...pulls.errors])]
  return (
    <>
      <Tabs
        label="Pull requests"
        open={open}
        tabs={[
          { id: 'safe', label: 'Safe to merge', href: '#safe', count: safe?.pulls?.length },
          { id: 'your_move', label: 'Your move', href: '#your_move', count: yourMove?.length },
          { id: 'stale', label: 'Going stale', href: '#stale', count: stale?.length },
        ]}
      />
      {error && <Notice>What is safe to merge cannot be read: {error.message}.</Notice>}
      {errors.map((text) => (
        <Notice key={text}>{text}</Notice>
      ))}
      {open === 'safe' &&
        (safe ? <SafeList safe={safe} /> : !error && <Skeleton className="h-64" />)}
      {open === 'your_move' && <YourMove pulls={pulls} />}
      {open === 'stale' && <GoingStale pulls={pulls} />}
    </>
  )
}
