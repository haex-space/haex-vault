// Rewriting Markdown before it is rendered without touching its code: what the app adds to a text
// (links of memory pages, links and claim marks of wiki pages) is written as HTML into the
// Markdown, and inside code it must stay as typed. Pure, so the check scripts load it.

export function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

/** `line` with `change` applied to every part that is no code span. */
function mapLine(line: string, change: (part: string) => string): string {
  const ticks = [...line.matchAll(/`+/g)]
  let output = ''
  let outsideStart = 0
  let cursor = 0
  while (cursor < ticks.length) {
    const opening = ticks[cursor]!
    const length = opening[0].length
    let closingIndex = cursor + 1
    while (
      closingIndex < ticks.length &&
      ticks[closingIndex]![0].length !== length
    )
      closingIndex++
    if (closingIndex === ticks.length) {
      cursor++
      continue
    }
    const closing = ticks[closingIndex]!
    const openingAt = opening.index ?? 0
    const closingAt = closing.index ?? openingAt
    output += change(line.slice(outsideStart, openingAt))
    output += line.slice(openingAt, closingAt + closing[0].length)
    outsideStart = closingAt + closing[0].length
    cursor = closingIndex + 1
  }
  return output + change(line.slice(outsideStart))
}

/** `markdown` with `change` applied to everything but fenced code and code spans, line by line. */
export function mapOutsideCode(
  markdown: string,
  change: (part: string) => string,
): string {
  let fence: { marker: string; length: number } | null = null
  return markdown
    .split('\n')
    .map((line) => {
      const trimmed = line.trimStart()
      const marker = trimmed[0] ?? ''
      let length = 0
      if (marker === '`' || marker === '~') {
        while (trimmed[length] === marker) length++
      }
      if (length >= 3) {
        if (
          fence &&
          fence.marker === marker &&
          length >= fence.length &&
          trimmed.slice(length).trim() === ''
        )
          fence = null
        else if (!fence) fence = { marker, length }
        return line
      }
      return fence ? line : mapLine(line, change)
    })
    .join('\n')
}
