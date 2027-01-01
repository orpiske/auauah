import { expect, test } from 'vitest'
import { fullName, linkOf, pageOf } from './links'

test('links to a bot go through Auauah, which signs in', () => {
  expect(pageOf(fullName({ name: 'camel', host: null }))).toBe('/open?bot=camel&page=%2F')
  const url = 'http://10.0.0.5:8766/#/tickets/3'
  expect(linkOf({ bot: 'camel@mini', kind: 'question', url })).toBe(
    '/open?bot=camel%40mini&page=%2Ftickets%2F3',
  )
  const offline = { bot: 'camel', kind: 'offline', url: 'http://10.0.0.5:8766' } as const
  expect(linkOf(offline)).toBe('/open?bot=camel&page=%2F')
})

test('a review is on GitHub, and a bot without an address has no link', () => {
  const url = 'https://github.com/me/app/pull/1'
  expect(linkOf({ bot: 'camel', kind: 'review', url })).toBe(url)
  expect(linkOf({ bot: 'camel', kind: 'offline', url: '' })).toBeUndefined()
})
