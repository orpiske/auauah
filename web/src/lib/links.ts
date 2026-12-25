import type { Fleet } from './fleet'

const LOOPBACK = /^(https?:\/\/)(127\.\d+\.\d+\.\d+|localhost|\[::1\])(?=[:/]|$)/

/**
 * An address on Auauah's own machine, as a browser that opened the page at
 * `host` reaches it. `127.0.0.1` there is not the reader's machine.
 */
export function reachable(url: string, host: string): string {
  return url.replace(LOOPBACK, (_, scheme: string) => scheme + host)
}

/** The fleet with every link to a bot reachable from `host`. */
export function reachableFleet(fleet: Fleet, host: string): Fleet {
  return {
    ...fleet,
    attention: fleet.attention.map((item) => ({ ...item, url: reachable(item.url, host) })),
    bots: fleet.bots.map((bot) => ({ ...bot, url: bot.url && reachable(bot.url, host) })),
  }
}
