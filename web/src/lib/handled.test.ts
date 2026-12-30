import { expect, test } from 'vitest'
import { entries, first, handle, without, type Handled } from './handled'
import type { Item } from './triage'

const item = (number: number, suggestion: Item['suggestion'] = 'implement'): Item => ({
  repo: 'o/a',
  number,
  title: 'T',
  url: '',
  suggestion,
  confidence: 'high',
  reason: 'r',
  missing: [],
  corrected: false,
})

const show = (items: Item[], handled: Handled[]) =>
  entries(items, handled).map(({ item: i, done }) => `${i.number} ${i.suggestion} ${done ?? '-'}`)

test('handled issues keep their places, in any order', () => {
  const all = [item(1), item(2), item(3), item(4)]
  let handled = handle([], entries(all, []), item(3), 'later')
  // The server still has it until the next read.
  expect(show(all, handled)[2]).toBe('3 implement later')
  handled = handle(handled, entries([item(1), item(2), item(4)], handled), item(2), 'applied')
  const expected = ['1 implement -', '2 implement applied', '3 implement later', '4 implement -']
  expect(show([item(1), item(4)], handled)).toEqual(expected)
  handled = handle(handled, entries([item(1), item(4)], handled), item(1), 'nothing')
  expect(show([item(4)], handled).map((line) => line[0])).toEqual(['1', '2', '3', '4'])
  expect(show([item(3), item(4)], without(handled, item(3)))).toContain('3 implement -')
})

test('a corrected issue is in both groups, until it is handled again', () => {
  const all = [item(1), item(2)]
  const moved = [item(1), item(2, 'ask')]
  let handled = handle([], entries(all, []), item(2), 'ask')
  expect(show(moved, handled)).toEqual(['1 implement -', '2 implement ask', '2 ask -'])
  handled = handle(handled, entries(moved, handled), item(2, 'ask'), 'later')
  expect(show([item(1)], handled)).toEqual(['2 ask later', '1 implement -'])
})

test('the first ones are counted without the handled', () => {
  const list = entries([item(2), item(3), item(4)], [{ item: item(1), done: 'later', after: [] }])
  expect(first(list, 2).map((entry) => entry.item.number)).toEqual([1, 2, 3])
  expect(first(list, 3)).toHaveLength(4)
})
