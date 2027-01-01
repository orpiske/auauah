import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { FOCUS, SmallButton } from '@/components/ui/small-button'
import { copy } from '@/lib/copy'
import { tokenQuery, type Bot } from '@/lib/fleet'
import { cn } from '@/lib/utils'

/** The token that the page of a bot asks for, shown on a click, and by itself
 * for a bot that was just started from a new image. */
export function WebToken({ bot }: { bot: Bot }) {
  // Null until the person shows or hides it.
  const [chosen, setChosen] = useState<boolean | null>(null)
  const shown = chosen ?? bot.fresh
  return (
    <div className="mt-1 flex flex-col items-start gap-1">
      <button
        type="button"
        aria-expanded={shown}
        aria-label={`${shown ? 'Hide' : 'Show'} the web token of ${bot.name}`}
        onClick={() => setChosen(!shown)}
        className={cn(
          'cursor-pointer text-label font-normal text-primary underline-offset-2 hover:underline pointer-coarse:py-2.5',
          FOCUS,
        )}
      >
        {shown ? 'Hide web token' : 'Web token'}
      </button>
      {shown && <Token bot={bot} />}
    </div>
  )
}

function Token({ bot }: { bot: Bot }) {
  const { data: token, error } = useQuery(tokenQuery(bot))
  const [copied, setCopied] = useState<boolean | null>(null)
  if (error) {
    return (
      <p role="alert" className="text-label font-normal text-destructive">
        {error.message}
      </p>
    )
  }
  if (!token) return <p className="text-label font-normal text-muted-foreground">Reading it</p>
  return (
    <div className="flex flex-wrap items-center gap-2">
      <code className="text-code break-all select-all">{token}</code>
      <SmallButton onClick={() => void copy(token).then(setCopied)}>
        {copied === null ? 'Copy' : copied ? 'Copied' : 'Select it to copy'}
      </SmallButton>
    </div>
  )
}
