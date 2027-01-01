import {
  CircleQuestionMark,
  Eye,
  Hand,
  KeyRound,
  Settings,
  SquarePen,
  Stamp,
  Unplug,
  type LucideIcon,
} from 'lucide-react'
import { ListCard } from '@/components/list-card'
import type { Item, Kind } from '@/lib/fleet'
import { heading, relative } from '@/lib/format'

const ICONS: Record<Kind, LucideIcon> = {
  offline: Unplug,
  setup: Settings,
  sign_in: KeyRound,
  question: CircleQuestionMark,
  approval: Stamp,
  input: SquarePen,
  blocked: Hand,
  review: Eye,
}

export function NeedsYou({ items, onClose }: { items: Item[]; onClose: () => void }) {
  return (
    <ListCard
      title="Needs you"
      empty={items.length === 0 ? 'Nothing waits for you.' : null}
      onClose={onClose}
    >
      {items.map((item) => (
        <Row key={`${item.bot} ${item.kind} ${item.reference} ${item.since}`} item={item} />
      ))}
    </ListCard>
  )
}

function Row({ item }: { item: Item }) {
  const Icon = ICONS[item.kind]
  // The heading already names the agents to sign in.
  const detail = item.kind === 'sign_in' ? 'The bot takes no work until then.' : item.detail
  return (
    <li>
      <a
        // A bot that cannot be reached has no page.
        href={item.url || undefined}
        target="_blank"
        rel="noreferrer"
        className="flex items-start gap-3 px-5 py-3 hover:bg-muted/60"
      >
        <Icon className="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
        <span className="min-w-0 flex-1">
          <span className="block text-body-sm font-medium">
            {heading(item)}
            {item.title && <span className="font-normal">: {item.title}</span>}
          </span>
          {detail && (
            <span className="line-clamp-2 block text-body-sm text-muted-foreground">{detail}</span>
          )}
          <span className="block text-label font-normal text-muted-foreground">
            {[item.bot, item.reference, relative(item.since)].filter(Boolean).join(' · ')}
          </span>
        </span>
      </a>
    </li>
  )
}
