import type { Item, Suggestion } from './triage'

/** What the person did with a suggestion. */
export type Done = 'applied' | 'later' | 'nothing' | Suggestion

/** An issue that keeps its place in the list after the person handled it, so
 * that no other one moves under the pointer. */
export interface Handled {
  item: Item
  done: Done
  /** The issues before it in its group, the nearest first. */
  after: string[]
}

export interface Entry {
  item: Item
  /** Null while it waits for the person. */
  done: Done | null
}

export const keyOf = ({ repo, number }: Item) => `${repo}#${number}`

const isMove = (done: Done) => done !== 'applied' && done !== 'later' && done !== 'nothing'

/** The issues of the server with the handled ones in their old places. A
 * corrected one is also in its new group. */
export function entries(items: Item[], handled: Handled[]): Entry[] {
  const byKey = new Map(handled.map((h) => [keyOf(h.item), h]))
  const waits = (item: Item) => {
    const known = byKey.get(keyOf(item))
    return !known || (isMove(known.done) && item.suggestion === known.done)
  }
  const list: Entry[] = items.filter(waits).map((item) => ({ item, done: null }))
  for (const { item, done, after } of handled) {
    const isHere = (entry: Entry, key: string) =>
      keyOf(entry.item) === key && entry.item.suggestion === item.suggestion
    const near = after.find((key) => list.some((entry) => isHere(entry, key)))
    const place = near ? list.findIndex((entry) => isHere(entry, near)) + 1 : 0
    list.splice(place, 0, { item, done })
  }
  return list
}

/** `handled` with one more; an issue is in it once. */
export function handle(handled: Handled[], list: Entry[], item: Item, done: Done): Handled[] {
  const group = list.filter((entry) => entry.item.suggestion === item.suggestion)
  const index = group.findIndex((entry) => entry.done === null && keyOf(entry.item) === keyOf(item))
  const before = group.slice(0, Math.max(index, 0)).map((entry) => keyOf(entry.item))
  return [...without(handled, item), { item, done, after: before.toReversed() }]
}

export const without = (handled: Handled[], item: Item) =>
  handled.filter((h) => keyOf(h.item) !== keyOf(item))

/** The first entries, up to `count` that wait for the person. */
export function first(list: Entry[], count: number): Entry[] {
  let waiting = 0
  const end = list.findIndex((entry) => entry.done === null && ++waiting > count)
  return end < 0 ? list : list.slice(0, end)
}
