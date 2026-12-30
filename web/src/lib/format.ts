import type { Item } from './fleet'

/** "3 min ago" for a time in the past. */
export function relative(iso: string | null, now: number = Date.now()): string {
  if (!iso) return ''
  const seconds = Math.round((now - new Date(iso).getTime()) / 1000)
  if (seconds < 60) return 'just now'
  if (seconds < 3_600) return `${Math.floor(seconds / 60)} min ago`
  if (seconds < 86_400) return `${Math.floor(seconds / 3_600)} h ago`
  return `${Math.floor(seconds / 86_400)} d ago`
}

/** "41 days" since a time in the past. */
export function days(iso: string, now: number = Date.now()): string {
  const count = Math.floor((now - new Date(iso).getTime()) / 86_400_000)
  return `${count} day${count === 1 ? '' : 's'}`
}

/** AWAITING_REVIEW as "Awaiting review". */
export function stateLabel(state: string): string {
  const words = state.toLowerCase().replaceAll('_', ' ')
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** Why GitHub sent a notification, in words. */
export function reasonLabel(reason: string | null): string {
  if (!reason) return ''
  return REASONS[reason] ?? stateLabel(reason)
}

const REASONS: Record<string, string> = {
  assign: 'Assigned to you',
  author: 'You opened it',
  ci_activity: 'Workflow run',
  comment: 'You commented on it',
  manual: 'You subscribed to it',
  mention: 'You were mentioned',
  state_change: 'You changed its state',
  subscribed: 'You watch the repository',
  team_mention: 'Your team was mentioned',
}

/** What the item asks for, in one line. */
export function heading(item: Item): string {
  switch (item.kind) {
    case 'offline':
      return 'The bot is not answering'
    case 'setup':
      return 'Finish the setup'
    case 'sign_in':
      return `Sign in to ${item.detail}`
    case 'question':
      return 'Answer a question'
    case 'approval':
      return 'Approve or reject'
    case 'input':
      return 'Fill in a form'
    case 'blocked':
      return 'Blocked'
    case 'review':
      return 'Review a pull request'
  }
}

/** The version, with the commit that tells two development builds apart. */
export function version(release: string | null, revision: string | null): string {
  if (!release) return ''
  return revision ? `${release} (${revision.slice(0, 7)})` : release
}
