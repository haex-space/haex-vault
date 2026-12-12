import { openUrl } from '@tauri-apps/plugin-opener'

import { isOpenableLink } from '~/lib/markdown/policy'

/**
 * A click in rendered markdown: a link never navigates the window. One the policy allows opens
 * in the system, any other is dropped. Returns whether the click was on a link.
 */
export function openMarkdownLink(event: MouseEvent): boolean {
  const link = (event.target as HTMLElement | null)?.closest<HTMLAnchorElement>(
    'a',
  )
  if (!link) return false
  event.preventDefault()
  const href = link.getAttribute('href')
  if (href && isOpenableLink(href)) void openUrl(href)
  return true
}
