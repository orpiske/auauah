import { Card } from '@/components/ui/card'
import { FOCUS } from '@/components/ui/small-button'
import { value, type Unit, type Week } from '@/lib/metrics'
import { formatMetrics } from '@/lib/metrics-place'
import { cn } from '@/lib/utils'

/** One number of each week as a bar. A click on a bar opens its week. */
export function WeekBars({
  title,
  weeks,
  open,
  unit,
  read,
}: {
  title: string
  weeks: Week[]
  /** The week that the page shows. */
  open: string | null
  unit: Unit
  read: (week: Week) => number | null
}) {
  const highest = Math.max(...weeks.map((week) => read(week) ?? 0), 0)
  return (
    <Card className="flex break-inside-avoid flex-col gap-4 p-5">
      <h2 className="text-body-sm font-medium">{title}</h2>
      <ol className="flex h-36 items-end gap-2 border-b border-border">
        {weeks.map((week) => {
          const v = read(week)
          const text = value(unit, v)
          const isOpen = week.id === open
          return (
            <li key={week.id} className="group relative h-full min-w-0 flex-1">
              <a
                href={formatMetrics(week.id)}
                aria-label={`${week.label}${week.so_far ? ', so far' : ''}: ${text}`}
                aria-current={isOpen || undefined}
                className={cn('flex h-full flex-col items-center justify-end', FOCUS)}
              >
                <span
                  className={cn(
                    'text-label tabular-nums',
                    isOpen ? 'text-foreground' : 'font-normal text-muted-foreground',
                  )}
                >
                  {text}
                </span>
                <span
                  style={{ height: `${highest ? ((v ?? 0) / highest) * 80 : 0}%` }}
                  className={cn(
                    'mt-1 w-full max-w-8 rounded-t-sm bg-primary group-hover:opacity-100 print:[print-color-adjust:exact]',
                    !isOpen && 'opacity-40',
                  )}
                />
              </a>
            </li>
          )
        })}
      </ol>
      <ol className="-mt-2 flex gap-2 text-caption text-muted-foreground" aria-hidden="true">
        {weeks.map((week) => (
          <li key={week.id} className="min-w-0 flex-1 text-center">
            {week.id.split('-')[1]}
          </li>
        ))}
      </ol>
    </Card>
  )
}
