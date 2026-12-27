import { expect, test } from 'vitest'
import { reasonLabel, relative, stateLabel, version } from './format'

test('times read as a distance from now', () => {
  const now = Date.parse('2026-12-25T12:00:00Z')
  expect(relative(null, now)).toBe('')
  expect(relative('2026-12-25T11:59:30Z', now)).toBe('just now')
  expect(relative('2026-12-25T11:57:00Z', now)).toBe('3 min ago')
  expect(relative('2026-12-25T07:00:00Z', now)).toBe('5 h ago')
  expect(relative('2026-12-23T07:00:00Z', now)).toBe('2 d ago')
})

test('a reason GitHub adds later still reads as words', () => {
  expect(reasonLabel('mention')).toBe('You were mentioned')
  expect(reasonLabel('security_alert')).toBe('Security alert')
  expect(reasonLabel(null)).toBe('')
})

test('states and versions read as words', () => {
  expect(stateLabel('AWAITING_REVIEW')).toBe('Awaiting review')
  expect(version('0.2.0-dev', '9010230abcdef')).toBe('0.2.0-dev (9010230)')
  expect(version('0.1.0', null)).toBe('0.1.0')
})
