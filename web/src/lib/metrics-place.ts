import { useSyncExternalStore } from 'react'

export const VIEWS = ['overview', 'numbers', 'projects', 'bots', 'look'] as const
export type View = (typeof VIEWS)[number]

export interface MetricsPlace {
  /** `2026-W52`; this week without it. */
  week: string | null
  /** The open tab. */
  view: View
}

/** `#metrics?week=2026-W52&view=projects`, or null for another place. */
export function parseMetrics(hash: string): MetricsPlace | null {
  const [name, query] = hash.replace(/^#/, '').split('?')
  if (name !== 'metrics') return null
  const params = new URLSearchParams(query)
  const week = params.get('week')
  return {
    week: week && /^\d{4}-W\d{2}$/.test(week) ? week : null,
    view: VIEWS.find((view) => view === params.get('view')) ?? 'overview',
  }
}

export function formatMetrics(week: string | null, view: View = 'overview'): string {
  const params = new URLSearchParams()
  if (week) params.set('week', week)
  if (view !== 'overview') params.set('view', view)
  const query = params.toString()
  return query ? `#metrics?${query}` : '#metrics'
}

function subscribe(listener: () => void) {
  window.addEventListener('hashchange', listener)
  window.addEventListener('popstate', listener)
  return () => {
    window.removeEventListener('hashchange', listener)
    window.removeEventListener('popstate', listener)
  }
}

export function useMetricsPlace(): MetricsPlace | null {
  return parseMetrics(useSyncExternalStore(subscribe, () => window.location.hash))
}
