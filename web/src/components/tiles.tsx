import { FOCUS } from '@/components/ui/small-button'
import type { ListId, Tile } from '@/lib/summary'
import { cn } from '@/lib/utils'

export const cardId = (id: ListId) => `card-${id}`

interface Props {
  tiles: Tile[]
  open: ListId | null
  onToggle: (id: ListId) => void
}

/** The numbers, those that ask for the person first. The open one is pressed;
 * a click on it closes its list. */
export function Tiles({ tiles, open, onToggle }: Props) {
  const large = tiles.filter((tile) => !tile.small)
  const small = tiles.filter((tile) => tile.small)
  const button = (tile: Tile) => (
    <TileButton key={tile.id} tile={tile} open={open === tile.id} onToggle={onToggle} />
  )
  return (
    <div className="flex flex-col gap-3 sm:gap-4">
      <div
        className={cn(
          'grid grid-cols-2 gap-3 sm:gap-4',
          large.length === 3 ? 'lg:grid-cols-3' : large.length > 3 && 'lg:grid-cols-4',
          large.length % 2 === 1 && 'max-lg:*:first:col-span-2',
        )}
      >
        {large.map(button)}
      </div>
      {small.length > 0 && (
        <div className="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4">{small.map(button)}</div>
      )}
    </div>
  )
}

function TileButton({
  tile,
  open,
  onToggle,
}: {
  tile: Tile
  open: boolean
  onToggle: (id: ListId) => void
}) {
  const { small } = tile
  const number = (
    <span
      className={cn(
        small ? 'text-base font-semibold' : 'my-1 block text-4xl font-semibold',
        !tile.count && 'text-muted-foreground',
      )}
    >
      {tile.count ?? '–'}
      {tile.more && '+'}
    </span>
  )
  return (
    <button
      id={cardId(tile.id)}
      type="button"
      aria-expanded={open}
      onClick={() => onToggle(tile.id)}
      className={cn(
        'flex cursor-pointer flex-col rounded-lg border border-border text-left hover:border-primary',
        small ? 'px-4 py-2.5' : 'bg-card p-4 text-card-foreground shadow-sm',
        FOCUS,
        open && 'border-primary ring-1 ring-primary',
      )}
    >
      <span className="flex w-full items-center justify-between gap-2 text-body-sm font-medium">
        {tile.label}
        {small && number}
        {tile.urgent && (
          <span className="size-2 shrink-0 rounded-full bg-warning" aria-hidden="true" />
        )}
      </span>
      {!small && number}
      <span className="block min-h-5 text-label font-normal text-muted-foreground">
        {tile.note}
      </span>
    </button>
  )
}
