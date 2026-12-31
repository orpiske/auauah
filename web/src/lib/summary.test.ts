import { expect, test } from 'vitest'
import type { Fleet, GitHub, Item, Kind, Pull, Pulls, Thread } from './fleet'
import { kinds, tiles } from './summary'

const item = (kind: Kind): Item => ({
  kind,
  bot: 'a',
  reference: null,
  title: null,
  detail: '',
  url: '',
  since: null,
})

const thread = (draft = false): Thread => ({
  reference: 'o/a#1',
  title: 'T',
  url: '',
  author: null,
  draft,
  reason: null,
  updated_at: '2026-12-28T08:00:00Z',
  bot: null,
})

const github: GitHub = {
  ready: true,
  login: 'me',
  errors: [],
  reviews: [thread()],
  reviews_with_bots: 2,
  pulls: [thread(), thread(true)],
  messages: [thread()],
  notifications: null,
  more_notifications: false,
}

const fleet = (attention: Item[], own: GitHub | null, pulls: Pulls | null = null): Fleet => ({
  ready: true,
  discovery_error: null,
  attention,
  bots: [],
  github: own,
  pulls,
})

test('what bots wait for is counted by kind', () => {
  expect(kinds([item('blocked'), item('question'), item('question')])).toBe(
    '2 questions, 1 blocked',
  )
  expect(kinds([])).toBe('')
})

test('each card has the number of its list, or none when it was not read', () => {
  const now = Date.parse('2026-12-28T08:05:00Z')
  const cards = tiles(fleet([], github), null, now).map((t) => [t.id, t.count, t.note])
  expect(cards).toEqual([
    ['attention', 0, 'No bot waits for you'],
    ['reviews', 1, '2 more with your bots'],
    ['messages', 1, 'Newest 5 min ago'],
    ['pulls', 2, '1 draft'],
    ['notifications', null, 'Could not be read'],
  ])
})

test('without GitHub there is one card', () => {
  expect(tiles(fleet([item('setup')], null)).map((t) => t.id)).toEqual(['attention'])
})

const pull = (kind: Pull['kind']): Pull => ({ ...thread(), kind, what: '', waits_for: null })

test('the pull requests have their own page and no card', () => {
  const pulls: Pulls = {
    your_move: [pull('own')],
    waiting: 0,
    stale: [pull('other')],
    stale_days: 14,
    errors: [],
  }
  expect(tiles(fleet([], null, pulls)).map((t) => t.id)).toEqual(['attention'])
})

test('the reviews say how many are your move too', () => {
  const pulls: Pulls = {
    your_move: [pull('ready'), pull('review')],
    waiting: 0,
    stale: [],
    stale_days: 14,
    errors: [],
  }
  const cards = tiles(fleet([], github, pulls))
  const note = (id: string) => cards.find((card) => card.id === id)?.note
  expect(note('reviews')).toBe('1 also in Your move')
})
