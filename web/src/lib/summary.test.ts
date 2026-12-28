import { expect, test } from 'vitest'
import type { Fleet, GitHub, Item, Kind, Thread } from './fleet'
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

const fleet = (attention: Item[], own: GitHub | null): Fleet => ({
  ready: true,
  discovery_error: null,
  attention,
  bots: [],
  github: own,
})

test('what bots wait for is counted by kind', () => {
  expect(kinds([item('blocked'), item('question'), item('question')])).toBe(
    '2 questions, 1 blocked',
  )
  expect(kinds([])).toBe('')
})

test('each card has the number of its list, or none when it was not read', () => {
  const now = Date.parse('2026-12-28T08:05:00Z')
  const cards = tiles(fleet([], github), now).map((t) => [t.id, t.count, t.note])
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
