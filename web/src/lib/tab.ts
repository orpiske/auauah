const icon = (dot: boolean) => {
  const mark = dot ? '<circle cx="25" cy="7" r="7" fill="#d97706"/>' : ''
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="#176c68"/><path d="M9 24 16 8l7 16M12 18h8" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>${mark}</svg>`
  return `data:image/svg+xml,${encodeURIComponent(svg)}`
}

/** Tell in the browser's tab how much waits for the person. */
export function showInTab(count: number) {
  document.title = count > 0 ? `(${count}) Auauah` : 'Auauah'
  document.querySelector('link[rel="icon"]')?.setAttribute('href', icon(count > 0))
}
