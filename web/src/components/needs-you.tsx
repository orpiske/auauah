import {
  CircleQuestionMark,
  Eye,
  Hand,
  KeyRound,
  Settings,
  SquarePen,
  Stamp,
  type LucideIcon,
} from 'lucide-react'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import type { Item, Kind } from '@/lib/fleet'
import { heading, relative } from '@/lib/format'

const ICONS: Record<Kind, LucideIcon> = {
  setup: Settings,
  sign_in: KeyRound,
  question: CircleQuestionMark,
  approval: Stamp,
  input: SquarePen,
  blocked: Hand,
  review: Eye,
}

export function NeedsYou({ items }: { items: Item[] }) {
  return (
    <Card>
      <CardHeader className="pb-4">
        <CardTitle>Needs you{items.length > 0 && ` (${items.length})`}</CardTitle>
      </CardHeader>
      {items.length === 0 ? (
        <p className="border-t border-border p-5 text-body-sm text-muted-foreground">
          Nothing waits for you.
        </p>
      ) : (
        <ul className="divide-y divide-border border-t border-border">
          {items.map((item) => (
            <Row key={`${item.bot} ${item.kind} ${item.reference} ${item.since}`} item={item} />
          ))}
        </ul>
      )}
    </Card>
  )
}

function Row({ item }: { item: Item }) {
  const Icon = ICONS[item.kind]
  // The heading already names the agents to sign in.
  const detail = item.kind === 'sign_in' ? 'The bot takes no work until then.' : item.detail
  return (
    <li>
      <a
        href={item.url}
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
