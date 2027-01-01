import type { Bot, Item } from './fleet'

/** What a bot is called over all the machines. */
export const fullName = ({ name, host }: Pick<Bot, 'name' | 'host'>) =>
  host === null ? name : `${name}@${host}`

/** A link to a page of a bot that also signs in there: Auauah adds the bot's
 * token when it is opened. */
export const pageOf = (bot: string, page = '/') => `/open?${new URLSearchParams({ bot, page })}`

/** Where to act on `item`: a page of its bot, or its pull request. */
export function linkOf({ bot, kind, url }: Pick<Item, 'bot' | 'kind' | 'url'>): string | undefined {
  // A bot that cannot be reached has no page.
  if (!url) return undefined
  if (kind === 'review') return url
  const at = url.indexOf('#')
  return pageOf(bot, at < 0 ? undefined : url.slice(at + 1))
}
