import { expect, test } from 'vitest'
import type { Bot } from './fleet'
import { groups } from './machines'

const bot = (name: string, host: string | null, listed = false) => ({ name, host, listed }) as Bot

test('bots are grouped by machine, also the machines without any', () => {
  const bots = [bot('camel', null), bot('camel', 'mini'), bot('old', null, true)]
  const machines = [
    { host: null, error: null },
    { host: 'mini', error: null },
    { host: 'new', error: null },
    { host: 'gone', error: 'timed out' },
  ]
  const short = groups(bots, machines).map((g) => [g.title, g.note, g.bots.length])
  expect(short).toEqual([
    ['This machine', '1 bot', 1],
    ['mini', '1 bot', 1],
    ['new', 'no bots', 0],
    ['gone', 'cannot be asked for its bots now', 0],
    ['Other bots', 'listed in auauah.yaml', 1],
  ])
})
