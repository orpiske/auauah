import type { Fleet, GitHub, Item, Kind, Pulls, Thread } from './fleet'
import { relative } from './format'

/** The lists behind the cards. The pull requests have a page of their own. */
export type ListId = 'attention' | 'work' | 'reviews' | 'messages' | 'pulls' | 'notifications'

/** A card of the dashboard: a number, and the list behind it. */
export interface Tile {
  id: ListId
  label: string
  /** Null while it is not known. */
  count: number | null
  /** There are more than were counted. */
  more?: boolean
  note: string
  /** Bots wait for the person. */
  urgent?: boolean
  /** A plain list of GitHub: a smaller card. */
  small?: boolean
}

const KINDS: Record<Kind, [one: string, many: string]> = {
  offline: ['not answering', 'not answering'],
  setup: ['setup', 'setups'],
  sign_in: ['sign-in', 'sign-ins'],
  question: ['question', 'questions'],
  approval: ['approval', 'approvals'],
  input: ['form', 'forms'],
  blocked: ['blocked', 'blocked'],
  review: ['review', 'reviews'],
}

/** "2 questions, 1 blocked", the most frequent first. */
export function kinds(items: Item[]): string {
  const counts = new Map<Kind, number>()
  for (const { kind } of items) counts.set(kind, (counts.get(kind) ?? 0) + 1)
  return [...counts]
    .toSorted(([, a], [, b]) => b - a)
    .map(([kind, n]) => `${n} ${KINDS[kind][n === 1 ? 0 : 1]}`)
    .join(', ')
}

/** The cards, in order. Without GitHub, only what the bots wait for. `work`
 * goes with what there is to do. */
export function tiles(fleet: Fleet, work: Tile | null = null, now: number = Date.now()): Tile[] {
  const { attention, github, pulls } = fleet
  const own: Tile = {
    id: 'attention',
    label: 'Needs you',
    count: attention.length,
    note: kinds(attention) || 'No bot waits for you',
    urgent: attention.length > 0,
  }
  const cards = [own, work, ...(github ? githubTiles(github, pulls, now) : [])]
  return cards.filter((card) => card !== null)
}

function githubTiles(github: GitHub, own: Pulls | null, now: number): Tile[] {
  const { reviews, messages, pulls, notifications, more_notifications: more } = github
  const tile = (id: ListId, label: string, list: Thread[] | null, note: string): Tile => ({
    id,
    label,
    count: list && list.length,
    note: list ? note : github.ready ? 'Could not be read' : 'Reading GitHub',
    small: true,
  })
  const withBots = github.reviews_with_bots
  const moves = new Set(own?.your_move?.map((pull) => pull.url))
  const both = reviews?.filter((review) => moves.has(review.url)).length ?? 0
  const note = both
    ? `${both} also in Your move`
    : withBots
      ? `${withBots} more with your bots`
      : ''
  const newest = messages?.[0]?.updated_at ?? null
  const drafts = pulls?.filter((pull) => pull.draft).length ?? 0
  return [
    tile('reviews', 'Reviews', reviews, note),
    tile('messages', 'Mentions', messages, newest ? `Newest ${relative(newest, now)}` : ''),
    tile(
      'pulls',
      'Your pull requests',
      pulls,
      drafts ? `${drafts} draft${drafts > 1 ? 's' : ''}` : '',
    ),
    { ...tile('notifications', 'Notifications', notifications, 'Unread'), more },
  ]
}
