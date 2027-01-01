import { useState } from 'react'
import { PullFirst } from '@/components/pull-first'
import { Dialog } from '@/components/ui/dialog'
import { SmallButton } from '@/components/ui/small-button'
import { TokenButton, WebToken } from '@/components/web-token'
import { useAction, type Bot } from '@/lib/fleet'

/** What to do with a bot that runs, under its name. */
export function BotControls({ bot }: { bot: Bot }) {
  const [asked, setAsked] = useState<'stop' | 'restart' | null>(null)
  // Null until the person shows or hides it. It shows by itself for a bot
  // that was just started from a new image.
  const [chosen, setChosen] = useState<boolean | null>(null)
  const shown = chosen ?? bot.fresh
  return (
    <div className="mt-1.5 flex flex-col items-start gap-1.5">
      <div className="flex flex-wrap items-center gap-1.5">
        {/* Nobody knows the machine of a listed bot. */}
        {!bot.listed && (
          <>
            <SmallButton onClick={() => setAsked('restart')} label={`Restart ${bot.name}`}>
              Restart
            </SmallButton>
            <SmallButton onClick={() => setAsked('stop')} label={`Stop ${bot.name}`}>
              Stop
            </SmallButton>
          </>
        )}
        <TokenButton bot={bot} shown={shown} onToggle={() => setChosen(!shown)} />
      </div>
      {shown && <WebToken bot={bot} />}
      {bot.problem && <Problem text={bot.problem} />}
      {asked && <Ask action={asked} bot={bot} onClose={() => setAsked(null)} />}
    </div>
  )
}

/** Why an action did not work, in the words of `amaru-bot`. */
export function Problem({ text }: { text: string }) {
  return (
    <p role="alert" className="text-label font-normal whitespace-pre-line text-destructive">
      {text}
    </p>
  )
}

/** Both interrupt what the bot does, so they ask first. */
function Ask({
  action,
  bot,
  onClose,
}: {
  action: 'stop' | 'restart'
  bot: Bot
  onClose: () => void
}) {
  const act = useAction(action)
  const [pull, setPull] = useState(false)
  const { name, host } = bot
  const verb = action === 'stop' ? 'Stop' : 'Restart'
  const count = bot.working.length
  const work = count === 1 ? '1 ticket' : `${count} tickets`
  return (
    <Dialog
      title={`${verb} ${name}?`}
      note={
        count > 0 ? `It works on ${work} now, and this interrupts it.` : 'It works on nothing now.'
      }
      submit={verb}
      busy={act.isPending}
      error={act.error}
      onSubmit={(close) =>
        act.mutate(action === 'stop' ? { name, host } : { name, host, pull }, { onSuccess: close })
      }
      onClose={onClose}
    >
      {action === 'restart' && <PullFirst on={pull} onChange={setPull} />}
    </Dialog>
  )
}
