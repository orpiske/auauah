import { expect, test } from 'vitest'
import { reachable } from './links'

test('links to a bot on the same machine use the host of the page', () => {
  expect(reachable('http://127.0.0.1:8766', '192.168.1.20')).toBe('http://192.168.1.20:8766')
  expect(reachable('http://localhost:8766/#/tickets/3', 'mini.local')).toBe(
    'http://mini.local:8766/#/tickets/3',
  )
  expect(reachable('http://[::1]:8766', '[fd00::2]')).toBe('http://[fd00::2]:8766')
  expect(reachable('http://127.0.0.1:8766', '127.0.0.1')).toBe('http://127.0.0.1:8766')
})

test('other links stay as they are', () => {
  for (const url of [
    'http://10.0.0.5:8766',
    'http://localhost.example.com/x',
    'https://github.com/me/app/pull/1',
  ]) {
    expect(reachable(url, '192.168.1.20')).toBe(url)
  }
})
