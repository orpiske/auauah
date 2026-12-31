import { expect, test } from 'vitest'
import { format, isPullList, NOWHERE, parse } from './place'

test('the address keeps the open list and its project', () => {
  const place = { list: 'work', project: 'o/a b', suggestion: 'ask' } as const
  expect(parse(format(place))).toEqual(place)
  expect(format({ ...NOWHERE, list: 'stale' })).toBe('#stale')
  expect(format(NOWHERE)).toBe('')
})

test('the old addresses of the pull requests open their page', () => {
  for (const hash of ['#safe', '#your_move', '#stale']) {
    expect(isPullList(parse(hash).list ?? '')).toBe(true)
  }
  expect(isPullList('pulls')).toBe(false)
})

test('an unknown address opens nothing', () => {
  for (const hash of ['', '#', '#nope', '#toString', '#nope?project=o/a']) {
    expect(parse(hash)).toEqual(NOWHERE)
  }
})

test('an unknown suggestion does not empty the list', () => {
  expect(parse('#work?suggestion=nope')).toEqual({ ...NOWHERE, list: 'work' })
})
