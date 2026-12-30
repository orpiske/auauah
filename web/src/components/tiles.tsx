import type { ListId, Tile } from '@/lib/summary'
import { cn } from '@/lib/utils'

export const cardId = (id: ListId) => `card-${id}`

/** The row of numbers. The open one is pressed; a click on it closes its list. */
export function Tiles({
  tiles,
  open,
  onToggle,
}: {
  tiles: Tile[]
  open: ListId | null
  onToggle: (id: ListId) => void
}) {
  return (
    <div
      className={cn(
        'grid grid-cols-2 gap-3 sm:gap-4',
        tiles.length > 5 ? 'lg:grid-cols-4' : 'lg:grid-cols-5',
        tiles.length % 2 === 1 && 'max-lg:*:first:col-span-2',
      )}
    >
      {tiles.map((tile) => (
        <button
          key={tile.id}
          id={cardId(tile.id)}
          type="button"
          aria-expanded={open === tile.id}
          onClick={() => onToggle(tile.id)}
          className={cn(
            'flex cursor-pointer flex-col rounded-lg border border-border bg-card p-4 text-left text-card-foreground shadow-sm hover:border-primary',
            'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring',
            open === tile.id && 'border-primary ring-1 ring-primary',
          )}
        >
          <span className="flex w-full items-center justify-between gap-2 text-body-sm font-medium">
            {tile.label}
            {tile.urgent && (
              <span className="size-2 shrink-0 rounded-full bg-warning" aria-hidden="true" />
            )}
          </span>
          <span
            className={cn(
              'my-1 block text-4xl font-semibold',
              !tile.count && 'text-muted-foreground',
            )}
          >
            {tile.count ?? '–'}
            {tile.more && '+'}
          </span>
          <span className="block min-h-5 text-label font-normal text-muted-foreground">
            {tile.note}
          </span>
        </button>
      ))}
    </div>
  )
}
