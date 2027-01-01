import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { SmallButton } from '@/components/ui/small-button'
import { copy } from '@/lib/copy'
import { tokenQuery, type Bot } from '@/lib/fleet'
import { fullName } from '@/lib/links'

export function TokenButton({
  bot,
  shown,
  onToggle,
}: {
  bot: Bot
  shown: boolean
  onToggle: () => void
}) {
  return (
    <SmallButton
      onClick={onToggle}
      expanded={shown}
      label={`${shown ? 'Hide' : 'Show'} the web token of ${bot.name}`}
    >
      {shown ? 'Hide token' : 'Token'}
    </SmallButton>
  )
}

/** The token that the page of a bot asks for. */
export function WebToken({ bot }: { bot: Bot }) {
  const { data: token, error } = useQuery(tokenQuery(fullName(bot)))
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
