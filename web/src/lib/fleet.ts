import { queryOptions, useMutation, useQueryClient } from '@tanstack/react-query'

export type Status =
  | 'stopped'
  | 'starting'
  | 'stopping'
  | 'restarting'
  | 'connecting'
  | 'offline'
  | 'needs_setup'
  | 'needs_sign_in'
  | 'working'
  | 'idle'

export type Kind =
  'offline' | 'setup' | 'sign_in' | 'question' | 'approval' | 'input' | 'blocked' | 'review'

export interface Ticket {
  id: number
  reference: string
  title: string
  state: string
  issue_url: string
}

export interface Bot {
  name: string
  /** Null on Auauah's own machine, and for a listed bot. */
  host: string | null
  /** The settings file lists it: nobody knows the machine. */
  listed: boolean
  status: Status
  /** Why it does not answer. */
  error: string | null
  /** Why the last start, stop or restart did not work. */
  problem: string | null
  url: string | null
  /** The one it runs, or that was named for its next start. */
  image: string | null
  /** Just started from an image that was named here: its page asks for its token. */
  fresh: boolean
  seen_at: string | null
  version: string | null
  revision: string | null
  repos: string[]
  sign_in: string[]
  working: Ticket[]
  queued: number
  in_review: number
  blocked: number
}

export interface Item {
  kind: Kind
  bot: string
  reference: string | null
  title: string | null
  detail: string
  url: string
  since: string | null
}

/** An issue, a pull request or another page of GitHub. */
export interface Thread {
  reference: string
  title: string
  url: string
  author: string | null
  draft: boolean
  reason: string | null
  updated_at: string | null
  /** The bot that has a ticket for it. */
  bot: string | null
}

/** A list is null until Auauah read it once. */
export interface GitHub {
  ready: boolean
  login: string | null
  errors: string[]
  reviews: Thread[] | null
  reviews_with_bots: number
  pulls: Thread[] | null
  messages: Thread[] | null
  notifications: Thread[] | null
  /** There are older unread ones that were not read. */
  more_notifications: boolean
}

/** A pull request, and what is left to do for it. */
export interface Pull extends Thread {
  /** `ready` is an own one that can be merged now. */
  kind: 'own' | 'ready' | 'review' | 'updates' | 'other'
  what: string
  /** Who has to act, when it is someone else and known. */
  waits_for: string | null
}

/** A list is null until Auauah read it once. */
export interface Pulls {
  your_move: Pull[] | null
  /** Your own pull requests that wait for others. */
  waiting: number
  stale: Pull[] | null
  stale_days: number
  errors: string[]
}

/** A machine where Auauah looks for bots. */
export interface Machine {
  /** Null is Auauah's own machine. */
  host: string | null
  /** Why its bots could not be listed the last time. */
  error: string | null
}

export interface Fleet {
  /** Whether Auauah has looked for bots on every machine at least once. */
  ready: boolean
  machines: Machine[]
  attention: Item[]
  bots: Bot[]
  /** Null when the settings turn it off. */
  github: GitHub | null
  pulls: Pulls | null
}

export const fleetQuery = queryOptions({
  queryKey: ['fleet'],
  queryFn: async ({ signal }): Promise<Fleet> => {
    const response = await fetch('/api/fleet', { signal })
    if (!response.ok) throw new Error(`Auauah answered ${response.status}`)
    return response.json()
  },
  refetchInterval: 5_000,
  retry: false,
})

export type Action = 'start' | 'stop' | 'restart'

/** The bot of an action. A start with an image may be of a new one. */
export interface Wanted {
  name: string
  host: string | null
  /** Get the newest image first. */
  pull?: boolean
  image?: string
}

/** Start, stop or restart a bot. The fleet tells how it goes. */
export function useAction(action: Action) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: async (wanted: Wanted) => {
      const response = await fetch(`/api/fleet/${action}`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify(wanted),
      })
      if (!response.ok) {
        throw new Error((await response.text()) || `Auauah answered ${response.status}`)
      }
      // The button stays busy until the fleet shows what it does.
      await client.invalidateQueries({ queryKey: fleetQuery.queryKey })
    },
  })
}

/** The token that the page of a bot asks for. It is read only when it is shown. */
export const tokenQuery = (bot: string) =>
  queryOptions({
    queryKey: ['token', bot],
    queryFn: async ({ signal }): Promise<string> => {
      const query = new URLSearchParams({ bot })
      const response = await fetch(`/api/fleet/token?${query}`, { signal })
      const text = await response.text()
      if (!response.ok) throw new Error(text || `Auauah answered ${response.status}`)
      return text
    },
    // A bot that was replaced may have another one.
    gcTime: 0,
    retry: false,
  })
