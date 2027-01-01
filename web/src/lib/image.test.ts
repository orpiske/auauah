import { expect, test } from 'vitest'
import { botOf } from './image'

test('the name of a bot comes from its image', () => {
  expect(botOf('quay.io/me/amaru-light-midnight-saci:latest')).toBe('midnight-saci')
  expect(botOf('localhost:5000/camel@sha256:0f')).toBe('camel')
  expect(botOf(' camel ')).toBe('camel')
  expect(botOf('quay.io/me/')).toBe('')
  expect(botOf('quay.io/me/My_Bot')).toBe('')
})
