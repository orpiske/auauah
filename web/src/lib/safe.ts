import { queryOptions, useMutation, useQueryClient } from '@tanstack/react-query'
import type { Pull, Thread } from './fleet'

/** A file of a documentation change. */
export interface Change {
  path: string
  /** Its changed lines, as `git diff` shows them. */
  patch: string | null
}

/** A pull request that is safe to merge. */
export interface SafePull extends Thread {
  /** The commit that Auauah read. */
  sha: string
  kind: 'patch' | 'minor' | 'docs'
  what: string
  /** Your own is merged without an approval. */
  own: boolean
  files: Change[]
}

export type Stage = 'next' | 'merging' | 'waits' | 'merged' | 'skipped' | 'stopped'

export interface BatchItem extends SafePull {
  stage: Stage
  note: string
}

export interface Batch {
  items: BatchItem[]
  running: boolean
  /** It ends after the current one. */
  stopping: boolean
}

export interface LeftOut {
  reason: string
  text: string
  pulls: Thread[]
}

export interface Safe {
  /** Null until Auauah read GitHub once. */
  pulls: SafePull[] | null
  left_out: LeftOut[]
  read_at: string | null
  looking: boolean
  errors: string[]
  /** What you merged last, until you close it. */
  batch: Batch | null
}

/** Null when the settings turn GitHub off. */
export const safeQuery = queryOptions({
  queryKey: ['safe'],
  queryFn: async ({ signal }): Promise<Safe | null> => {
    const response = await fetch('/api/safe', { signal })
    if (!response.ok) throw new Error(`Auauah answered ${response.status}`)
    return response.json()
  },
  refetchInterval: ({ state }) => (state.data?.batch?.running ? 1_500 : 5_000),
  retry: false,
})

async function send(method: 'POST' | 'DELETE', path: string, body: unknown): Promise<void> {
  const response = await fetch(`/api/safe/${path}`, {
    method,
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  })
  if (!response.ok) {
    const problem = await response.text()
    throw new Error(problem || `Auauah answered ${response.status}`)
  }
}

/** Approve and merge `pulls`, each at the commit that the page shows. */
export const merge = (pulls: SafePull[]) =>
  send('POST', 'batch', { pulls: pulls.map(({ reference, sha }) => ({ reference, sha })) })
export const stop = () => send('DELETE', 'batch', { stop: true })
export const closeBatch = () => send('DELETE', 'batch', { stop: false })
export const lookAgain = () => send('POST', 'look', {})

/** Do something, then read the list again. */
export function useSafeChange<T>(change: (value: T) => Promise<void>) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: change,
    onSettled: () => client.invalidateQueries({ queryKey: ['safe'] }),
  })
}

export interface Group<T> {
  title: string
  list: T[]
}

/** The updates, then the documentation; without the empty group. */
export function groups<T extends SafePull>(pulls: T[]): Group<T>[] {
  const all = [
    { title: 'Dependency updates', list: pulls.filter((pull) => pull.kind !== 'docs') },
    { title: 'Small documentation changes', list: pulls.filter((pull) => pull.kind === 'docs') },
  ]
  return all.filter(({ list }) => list.length > 0)
}

/** What the button does to `chosen`: your own get no approval. */
export function action(chosen: SafePull[]): string {
  const approves = chosen.some((pull) => !pull.own)
  return `${approves ? 'Approve and merge' : 'Merge'} ${chosen.length}`
}

const STAGES: [Stage, string][] = [
  ['merged', 'merged'],
  ['merging', 'merging'],
  ['next', 'to do'],
  ['waits', 'waiting'],
  ['skipped', 'skipped'],
  ['stopped', 'stopped'],
]

/** "3 merged, 1 merging, 1 skipped". */
export function progress(items: BatchItem[]): string {
  const count = (stage: Stage) => items.filter((item) => item.stage === stage).length
  return STAGES.filter(([stage]) => count(stage) > 0)
    .map(([stage, word]) => `${count(stage)} ${word}`)
    .join(', ')
}

/** How many pull requests wait behind the tab: each once, though one that is
 * safe may also ask for your review. */
export function waiting(safe: Safe | null | undefined, yourMove: Pull[] | null): number {
  const urls = [...(safe?.pulls ?? []), ...(yourMove ?? [])].map((pull) => pull.url)
  return new Set(urls).size
}
