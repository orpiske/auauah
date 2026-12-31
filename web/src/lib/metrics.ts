import { queryOptions } from '@tanstack/react-query'

export type Unit = 'count' | 'ratio' | 'percent' | 'time' | 'usd'

export interface Row {
  id: string
  label: string
  unit: Unit
  /** Which way is better. */
  good: 'more' | 'less' | 'any'
  now: number | null
  /** In the period before. */
  before: number | null
  /** The median of the four weeks before. */
  usual: number | null
  note: string
}

export interface Week {
  id: string
  label: string
  merged: number
  reviewed: number
  touches_per_merge: number | null
  so_far: boolean
}

export interface ProjectNumbers {
  repo: string
  merged_own: number
  merged_others: number
  merged_updates: number
  reviewed: number
  wait: number | null
}

export interface BotNumbers {
  name: string
  merged: number
  unattended: number
  wait: number | null
  usd: number
  sessions: number
  unpriced: number
}

export interface Look {
  reference: string
  title: string
  url: string
  why: string
}

export interface Report {
  id: string | null
  label: string
  before: string
  so_far: boolean
  login: string
  summary: string[]
  rows: Row[]
  weeks: Week[]
  projects: ProjectNumbers[]
  bots: BotNumbers[]
  look: Look[]
  notes: string[]
}

export interface Metrics {
  /** Null until Auauah read GitHub once. */
  report: Report | null
  weeks: { id: string; label: string }[]
  running: { done: number; total: number } | null
  read_at: string | null
  error: string | null
}

/** A number as the report writes it (`src/metrics/report/words.rs`). */
export function value(unit: Unit, v: number | null): string {
  if (v === null) return '–'
  switch (unit) {
    case 'count':
      return v.toFixed(0)
    case 'ratio':
      return v.toFixed(1)
    case 'percent':
      return `${(v * 100).toFixed(0)}%`
    case 'usd':
      return `$${v.toFixed(2)}`
    case 'time':
      if (v < 60) return 'under 1 min'
      if (v < 3_570) return `${(v / 60).toFixed(0)} min`
      if (v < 172_800) return `${(v / 3_600).toFixed(1)} h`
      return `${(v / 86_400).toFixed(1)} days`
  }
}

export interface Change {
  text: string
  tone: 'better' | 'worse' | 'same'
}

/** How a metric compares with what is usual, by what the reader sees of both.
 * A week that is not over has fewer of everything: its counts say nothing. */
export function change(row: Row, soFar: boolean): Change | null {
  const { unit, good, now, usual } = row
  if (now === null || usual === null || (soFar && unit === 'count')) return null
  if (value(unit, now) === value(unit, usual)) return { text: 'as usual', tone: 'same' }
  const text = `${now > usual ? '▲' : '▼'} usually ${value(unit, usual)}`
  if (good === 'any') return { text, tone: 'same' }
  return { text, tone: now > usual === (good === 'more') ? 'better' : 'worse' }
}

export const metricsQuery = (week: string | null) =>
  queryOptions({
    queryKey: ['metrics', week],
    queryFn: async ({ signal }): Promise<Metrics | null> => {
      const response = await fetch(`/api/metrics${week ? `?week=${week}` : ''}`, { signal })
      if (!response.ok) throw new Error((await response.text()) || `${response.status}`)
      return response.json()
    },
    // Sooner while the first read goes on.
    refetchInterval: ({ state }) => (state.data?.running ? 2_000 : 60_000),
    placeholderData: (last) => last,
    retry: false,
  })
