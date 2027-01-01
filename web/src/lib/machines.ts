import type { Bot, Machine } from './fleet'

/** The bots of one machine. */
export interface Group {
  title: string
  note: string
  bots: Bot[]
}

/**
 * The bots by machine, in the order of the settings. A machine without bots
 * is there too: its owner has to see that Auauah looked.
 */
export function groups(bots: Bot[], machines: Machine[]): Group[] {
  const found = machines.map(({ host, error }) => {
    const own = bots.filter((bot) => !bot.listed && bot.host === host)
    const count = own.length === 1 ? '1 bot' : `${own.length || 'no'} bots`
    return {
      title: host ?? 'This machine',
      note: error ? 'cannot be asked for its bots now' : count,
      bots: own,
    }
  })
  const listed = bots.filter((bot) => bot.listed)
  if (listed.length === 0) return found
  return [...found, { title: 'Other bots', note: 'listed in auauah.yaml', bots: listed }]
}
