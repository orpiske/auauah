import { expect, test } from 'vitest'
import { change, value, type Row } from './metrics'
import { formatMetrics, parseMetrics } from './metrics-place'

const row = (over: Partial<Row>): Row => ({
  id: 'x',
  label: 'X',
  unit: 'time',
  good: 'less',
  now: 3_600,
  before: null,
  usual: 7_200,
  note: '',
  ...over,
})

test('numbers read as in the report', () => {
  expect([20, 120, 26_280, 432_000].map((v) => value('time', v))).toEqual([
    'under 1 min',
    '2 min',
    '7.3 h',
    '5.0 days',
  ])
  expect([value('percent', 0.8), value('usd', 1.5), value('ratio', null)]).toEqual([
    '80%',
    '$1.50',
    '–',
  ])
})

test('a change is good or bad by the metric', () => {
  expect(change(row({}), false)).toEqual({ text: '▼ usually 2.0 h', tone: 'better' })
  expect(change(row({ good: 'more' }), false)?.tone).toBe('worse')
  expect(change(row({ good: 'any' }), false)?.tone).toBe('same')
  expect(change(row({ usual: 3_610 }), false)?.text).toBe('as usual')
  expect(change(row({ usual: null }), false)).toBeNull()
})

test('the counts of a week that is not over are not compared', () => {
  expect(change(row({ unit: 'count' }), true)).toBeNull()
  expect(change(row({}), true)).not.toBeNull()
})

test('the address keeps the week and the tab', () => {
  const place = { week: '2026-W52', view: 'projects' } as const
  expect(parseMetrics(formatMetrics(place.week, place.view))).toEqual(place)
  expect(formatMetrics(null)).toBe('#metrics')
  expect(parseMetrics('#metrics?week=nope&view=nope')).toEqual({ week: null, view: 'overview' })
  expect(parseMetrics('#work')).toBeNull()
})
