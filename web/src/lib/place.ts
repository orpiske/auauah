import { useSyncExternalStore } from 'react'
import type { ListId } from './summary'

/** What the page shows, as the address keeps it: a reload, Back and a bookmark
 * lead there again. */
export interface Place {
  list: ListId | null
  /** The project that "Work to hand out" is limited to. */
  project: string | null
}

const LISTS: Record<ListId, true> = {
  attention: true,
  your_move: true,
  work: true,
  stale: true,
  reviews: true,
  messages: true,
  pulls: true,
  notifications: true,
}

const isList = (name: string): name is ListId => Object.hasOwn(LISTS, name)

/** `#work?project=owner/name` as a place. */
export function parse(hash: string): Place {
  const [name = '', query] = hash.replace(/^#/, '').split('?')
  if (!isList(name)) return { list: null, project: null }
  return { list: name, project: new URLSearchParams(query).get('project') }
}

export function format({ list, project }: Place): string {
  if (!list) return ''
  return project ? `#${list}?${new URLSearchParams({ project })}` : `#${list}`
}

const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  window.addEventListener('popstate', listener)
  return () => {
    listeners.delete(listener)
    window.removeEventListener('popstate', listener)
  }
}

/** Another list is a step for Back; another filter of the same list is not. */
export function goTo(place: Place) {
  const isStep = parse(window.location.hash).list !== place.list
  const url = window.location.pathname + window.location.search + format(place)
  window.history[isStep ? 'pushState' : 'replaceState'](null, '', url)
  for (const listener of listeners) listener()
}

export function usePlace(): Place {
  return parse(useSyncExternalStore(subscribe, () => window.location.hash))
}
