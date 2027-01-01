/** Whether to get the newest image before the start. */
export function PullFirst({
  on,
  onChange,
  label,
  note,
}: {
  on: boolean
  onChange: (on: boolean) => void
  /** What a screen reader says, when the text alone is not clear. */
  label?: string
  note?: string
}) {
  return (
    <label
      title="Download the newest image before the bot starts"
      className="flex cursor-pointer items-center gap-1.5 text-label font-normal text-muted-foreground pointer-coarse:py-2.5"
    >
      <input
        type="checkbox"
        checked={on}
        onChange={(event) => onChange(event.target.checked)}
        aria-label={label}
        className="size-4 shrink-0 cursor-pointer accent-primary"
      />
      Pull first{note && `. ${note}.`}
    </label>
  )
}
