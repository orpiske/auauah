import { queryOptions } from '@tanstack/react-query'
import type { Entry } from './handled'
import type { Tile } from './summary'

export type Suggestion = 'implement' | 'analyze' | 'ask' | 'person'
/** What the person can say about a suggestion. */
export type Answer = Suggestion | 'later' | 'nothing'

export interface Item {
  repo: string
  number: number
  title: string
  url: string
  suggestion: Suggestion
  confidence: 'high' | 'medium' | 'low'
  reason: string
  missing: string[]
  /** The person chose this suggestion in place of the model's. */
  corrected: boolean
}

export interface Project {
  repo: string
  /** The labels for the first two suggestions. */
  implement: string
  analyze: string
}

export interface Board {
  running: { done: number; total: number } | null
  read_at: string | null
  errors: string[]
  /** Null when only the rules run. */
  model: string | null
  projects: Project[]
  items: Item[]
  /** How many issues each rule set aside. */
  set_aside: Record<string, number>
  unjudged: number
  hidden: number
  /** Issues judged with another prompt or model. */
  outdated: number
}

/** Null when the settings list no projects. */
export const boardQuery = queryOptions({
  queryKey: ['triage'],
  queryFn: async ({ signal }): Promise<Board | null> => {
    const response = await fetch('/api/triage', { signal })
    if (!response.ok) throw new Error(`Auauah answered ${response.status}`)
    return response.json()
  },
  refetchInterval: 5_000,
  retry: false,
})

async function send(method: 'POST' | 'DELETE', path: string, body?: unknown): Promise<void> {
  const response = await fetch(`/api/triage/${path}`, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body === undefined ? null : JSON.stringify(body),
  })
  if (!response.ok) {
    const problem = await response.text()
    throw new Error(problem || `Auauah answered ${response.status}`)
  }
}

export const look = (again: boolean) => send('POST', 'look', { again })
export const showHidden = () => send('DELETE', 'hidden')
export const answer = ({ repo, number }: Item, said: Answer) =>
  send('POST', 'answers', { repo, number, answer: said })

/** Take back the last answer about an issue. */
export const undo = ({ repo, number }: Item) => send('DELETE', 'answers', { repo, number })

/** Add the label of the suggestion to the issue on GitHub. */
export const apply = ({ repo, number, suggestion }: Item) =>
  send('POST', 'labels', { repo, number, suggestion })

export const SUGGESTIONS: Record<Suggestion, string> = {
  implement: 'Ready to implement',
  analyze: 'Needs analysis',
  ask: 'Ask the reporter',
  person: 'Leave to a person',
}

/** The same in a word, for a filter. */
export const SHORT: Record<Suggestion, string> = {
  implement: 'Ready',
  analyze: 'Analysis',
  ask: 'Ask',
  person: 'Person',
}

export const SURE: Record<Item['confidence'], string> = {
  high: 'Sure',
  medium: 'Fairly sure',
  low: 'Not sure',
}

export interface Group {
  suggestion: Suggestion
  list: Entry[]
}

/** The issues by suggestion, without the empty groups. */
export function groups(entries: Entry[]): Group[] {
  return (Object.keys(SUGGESTIONS) as Suggestion[])
    .map((suggestion) => ({
      suggestion,
      list: entries.filter(({ item }) => item.suggestion === suggestion),
    }))
    .filter((group) => group.list.length > 0)
}

/** The label that gives the issue to a bot, if the suggestion has one. */
export function labelFor(suggestion: Suggestion, repo: string, projects: Project[]): string | null {
  const project = projects.find((p) => p.repo === repo)
  if (!project || suggestion === 'ask' || suggestion === 'person') return null
  return project[suggestion]
}

const name = (full: string) => full.slice(full.indexOf('/') + 1)

/** The name without its owner, unless two projects share it. */
export function shortName(repo: string, projects: Project[]): string {
  const same = projects.filter((p) => name(p.repo) === name(repo))
  return same.length > 1 ? repo : name(repo)
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`

/** "Set aside by rules: 55 depends on an open issue, 3 assigned". */
export function setAside(rules: Record<string, number>): string {
  const counts = Object.entries(rules).toSorted(([, a], [, b]) => b - a)
  if (counts.length === 0) return ''
  const total = counts.reduce((sum, [, n]) => sum + n, 0)
  const parts = counts.map(([rule, n]) => `${lower(rule).replaceAll('`', '')} (${n})`)
  return `${plural(total, 'issue', 'issues')} set aside: ${parts.join(', ')}.`
}

const lower = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

export function workTile(board: Board): Tile {
  const ready = board.items.filter((item) => item.suggestion === 'implement').length
  const known = board.read_at !== null
  return {
    id: 'work',
    label: 'Work to hand out',
    count: known && board.model ? board.items.length : null,
    note: note(board, ready),
  }
}

function note({ running, model, errors, read_at }: Board, ready: number): string {
  if (running) {
    return running.total ? `Judged ${running.done} of ${running.total}` : 'Reading the issues'
  }
  if (!model) return errors.length ? 'The model cannot be used' : 'No model in the settings'
  if (!read_at) return errors.length ? 'Could not be read' : 'Not read yet'
  return `${ready} ready to implement`
}
