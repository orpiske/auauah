/** The bot that an image is likely for: `quay.io/me/amaru-light-camel:1` is
 * for `camel`. Empty when its name is none that a bot can have. */
export function botOf(image: string): string {
  const last = image.trim().split('/').at(-1) ?? ''
  const name = last.replace(/[:@].*$/, '').replace(/^amaru-light-/, '')
  return /^[a-z0-9]+(-[a-z0-9]+)*$/.test(name) ? name : ''
}
