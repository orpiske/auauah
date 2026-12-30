import { expect, test } from 'vitest'
import { format, parse } from './place'

test('the address keeps the open list and its project', () => {
  const place = { list: 'work', project: 'o/a b' } as const
  expect(parse(format(place))).toEqual(place)
  expect(format({ list: 'stale', project: null })).toBe('#stale')
  expect(format({ list: null, project: null })).toBe('')
})

test('an unknown address opens nothing', () => {
  for (const hash of ['', '#', '#nope', '#toString', '#nope?project=o/a']) {
    expect(parse(hash)).toEqual({ list: null, project: null })
  }
})
