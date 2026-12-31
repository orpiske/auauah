import { expect, test } from 'vitest'
import type { Pull } from './fleet'
import { action, groups, progress, waiting, type BatchItem, type SafePull } from './safe'

const pull = (number: number, over: Partial<SafePull> = {}): SafePull => ({
  reference: `o/a#${number}`,
  title: 'T',
  url: `https://github.com/o/a/pull/${number}`,
  author: 'ann',
  draft: false,
  reason: null,
  updated_at: null,
  bot: null,
  sha: 'a',
  kind: 'minor',
  what: '',
  own: false,
  files: [],
  ...over,
})

test('the updates come before the documentation', () => {
  const [docs, patch] = [pull(1, { kind: 'docs' }), pull(2, { kind: 'patch' })]
  expect(groups([docs, patch]).map(({ list }) => list)).toEqual([[patch], [docs]])
  expect(groups([patch])).toHaveLength(1)
})

test('the button says that only the ones of others get an approval', () => {
  expect(action([pull(1), pull(2, { own: true })])).toBe('Approve and merge 2')
  expect(action([pull(2, { own: true })])).toBe('Merge 1')
})

const item = (stage: BatchItem['stage']): BatchItem => ({ ...pull(1), stage, note: '' })

test('the progress leaves out what there is none of', () => {
  expect(progress([item('skipped'), item('merged'), item('merged')])).toBe('2 merged, 1 skipped')
})

test('a safe one that asks for a review counts once', () => {
  const review = { ...pull(1), kind: 'review', waits_for: null } as Pull
  const safe = {
    pulls: [pull(1), pull(2)],
    left_out: [],
    read_at: null,
    looking: false,
    errors: [],
    batch: null,
  }
  expect(waiting(safe, [review])).toBe(2)
  expect(waiting(null, null)).toBe(0)
})
