import { useSyncExternalStore } from 'react'
import type { ListId } from './summary'
import { SUGGESTIONS, type Suggestion } from './triage'

/** The lists of the page "Pull requests". */
export type PullListId = 'safe' | 'your_move' | 'stale'

/** What the page shows, as the address keeps it: a reload, Back and a bookmark
 * lead there again. */
export interface Place {
  list: ListId | PullListId | null
  /** The project that "Work to hand out" is limited to. */
  project: string | null
  /** The suggestion that it is limited to. */
  suggestion: Suggestion | null
}

const PULL_LISTS: Record<PullListId, true> = { safe: true, your_move: true, stale: true }

const LISTS: Record<ListId | PullListId, true> = {
  ...PULL_LISTS,
  attention: true,
  work: true,
  reviews: true,
  messages: true,
  pulls: true,
  notifications: true,
}

export const NOWHERE: Place = { list: null, project: null, suggestion: null }

export const isPullList = (name: string): name is PullListId => Object.hasOwn(PULL_LISTS, name)
const isList = (name: string): name is ListId | PullListId => Object.hasOwn(LISTS, name)
const isSuggestion = (name: string): name is Suggestion => Object.hasOwn(SUGGESTIONS, name)

/** `#work?project=owner/name` as a place. */
export function parse(hash: string): Place {
  const [name = '', query] = hash.replace(/^#/, '').split('?')
  if (!isList(name)) return NOWHERE
  const params = new URLSearchParams(query)
  const suggestion = params.get('suggestion') ?? ''
  return {
    list: name,
    project: params.get('project'),
    suggestion: isSuggestion(suggestion) ? suggestion : null,
  }
}

export function format({ list, project, suggestion }: Place): string {
  if (!list) return ''
  const params = new URLSearchParams()
  if (project) params.set('project', project)
  if (suggestion) params.set('suggestion', suggestion)
  return params.size ? `#${list}?${params}` : `#${list}`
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
