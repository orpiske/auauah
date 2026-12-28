import { queryOptions } from '@tanstack/react-query'
import { reachableFleet } from './links'

export type Status =
  'stopped' | 'connecting' | 'offline' | 'needs_setup' | 'needs_sign_in' | 'working' | 'idle'

export type Kind = 'setup' | 'sign_in' | 'question' | 'approval' | 'input' | 'blocked' | 'review'

export interface Ticket {
  id: number
  reference: string
  title: string
  state: string
  issue_url: string
}

export interface Bot {
  name: string
  status: Status
  error: string | null
  url: string | null
  image: string | null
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

export interface Fleet {
  /** Whether Auauah has looked for bots at least once. */
  ready: boolean
  discovery_error: string | null
  attention: Item[]
  bots: Bot[]
  /** Null when the settings turn it off. */
  github: GitHub | null
}

export const fleetQuery = queryOptions({
  queryKey: ['fleet'],
  queryFn: async ({ signal }): Promise<Fleet> => {
    const response = await fetch('/api/fleet', { signal })
    if (!response.ok) throw new Error(`Auauah answered ${response.status}`)
    return reachableFleet(await response.json(), window.location.hostname)
  },
  refetchInterval: 5_000,
  retry: false,
})
