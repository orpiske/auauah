import { useSyncExternalStore } from 'react'

export interface MetricsPlace {
  /** `2026-W52`; this week without it. */
  week: string | null
}

/** `#metrics?week=2026-W52`, or null for another place. */
export function parseMetrics(hash: string): MetricsPlace | null {
  const [name, query] = hash.replace(/^#/, '').split('?')
  if (name !== 'metrics') return null
  const week = new URLSearchParams(query).get('week')
  return { week: week && /^\d{4}-W\d{2}$/.test(week) ? week : null }
}

export const formatMetrics = (week: string | null) =>
  week ? `#metrics?${new URLSearchParams({ week })}` : '#metrics'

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
