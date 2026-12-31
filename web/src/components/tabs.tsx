import { FOCUS } from '@/components/ui/small-button'
import { cn } from '@/lib/utils'

export interface Tab {
  id: string
  label: string
  href: string
  /** How many things wait behind the tab. */
  count?: number | undefined
}

/** Links between views, of which one is open. */
export function Tabs({ label, tabs, open }: { label: string; tabs: Tab[]; open: string }) {
  return (
    <nav aria-label={label} className="border-b border-border print:hidden">
      <ul className="-mb-px flex gap-5 overflow-x-auto">
        {tabs.map((tab) => (
          <li key={tab.id} className="shrink-0">
            <a
              href={tab.href}
              aria-current={tab.id === open ? 'page' : undefined}
              className={cn(
                'block rounded-t-sm border-b-2 py-2 text-body-sm whitespace-nowrap focus-visible:-outline-offset-2 pointer-coarse:py-3',
                FOCUS,
                tab.id === open
                  ? 'border-primary font-medium'
                  : 'border-transparent text-muted-foreground hover:text-foreground',
              )}
            >
              {tab.label}
              {tab.count !== undefined && (
                <span className="ml-1.5 text-muted-foreground tabular-nums">{tab.count}</span>
              )}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  )
}
