import { expect, test } from 'vitest'
import { groups, labelFor, setAside, shortName, workTile, type Board, type Item } from './triage'

const item = (repo: string, suggestion: Item['suggestion']): Item => ({
  repo,
  number: 1,
  title: 'T',
  url: '',
  suggestion,
  confidence: 'high',
  reason: 'r',
  missing: [],
  corrected: false,
})

const projects = [
  { repo: 'o/a', implement: 'amaru', analyze: 'amaru:analysis' },
  { repo: 'o/b', implement: 'needs-implementation', analyze: 'needs-analysis' },
]

const board: Board = {
  running: null,
  read_at: '2026-12-30T10:00:00Z',
  errors: [],
  model: 'm',
  projects,
  items: [item('o/a', 'implement'), item('o/a', 'ask')],
  set_aside: {},
  unjudged: 0,
  hidden: 0,
  outdated: 0,
}

test('issues are grouped by suggestion', () => {
  const items = [item('o/a', 'ask'), item('o/a', 'implement'), item('o/b', 'implement')]
  const found = groups(items.map((i) => ({ item: i, done: null })))
  expect(found.map((g) => [g.suggestion, g.list.length])).toEqual([
    ['implement', 2],
    ['ask', 1],
  ])
  expect(labelFor('analyze', 'o/a', projects)).toBe('amaru:analysis')
  expect(labelFor('ask', 'o/a', projects)).toBeNull()
})

const seen = (change: Partial<Board>) => {
  const { count, note } = workTile({ ...board, ...change })
  return [count, note]
}

test('the card tells what is ready, what runs and what is missing', () => {
  expect(seen({})).toEqual([2, '1 ready to implement'])
  expect(seen({ running: { done: 3, total: 9 } })).toEqual([2, 'Judged 3 of 9'])
  expect(seen({ model: null })).toEqual([null, 'No model in the settings'])
  expect(seen({ read_at: null, items: [] })).toEqual([null, 'Not read yet'])
  expect(seen({ read_at: null, items: [], errors: ['x'] })).toEqual([null, 'Could not be read'])
})

test('the rules are named with the most frequent first', () => {
  expect(setAside({ Assigned: 1, 'Has the label `epic`': 7 })).toBe(
    '8 issues set aside: has the label epic (7), assigned (1).',
  )
  expect(setAside({})).toBe('')
})

test('a project goes by its name unless two share it', () => {
  expect(shortName('o/a', projects)).toBe('a')
  expect(shortName('o/a', [...projects, { ...projects[0]!, repo: 'x/a' }])).toBe('o/a')
})
