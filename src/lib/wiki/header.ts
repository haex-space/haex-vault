// What the wiki puts into its window's header (spec 093-app-headers): the sidebar button and the
// search, and the commands its events stand for. Pure, like `lib/contacts/header.ts`.
import type { WmHeaderDescription } from '../../types/bindings/WmHeaderDescription.ts'
import type { WmHeaderEvent } from '../../types/bindings/WmHeaderEvent.ts'
import { sidebarToggle } from '../wm/headerParts.ts'

export type WikiHeaderCommand =
  { kind: 'sidebar' } | { kind: 'search'; text: string } | { kind: 'add' }

export function wikiHeader(
  state: { sidebarVisible: boolean; query: string },
  t: (key: string) => string,
): WmHeaderDescription {
  return {
    start: [
      sidebarToggle({
        visible: state.sidebarVisible,
        hideLabel: t('wiki.sidebar.hide'),
        showLabel: t('wiki.sidebar.show'),
        testId: 'wiki-sidebar-toggle',
      }),
    ],
    center: [
      {
        type: 'search',
        id: 'q',
        label: t('wiki.search.label'),
        placeholder: t('wiki.search.placeholder'),
        value: state.query,
        testId: 'wiki-search',
        collapse: { order: 10, form: 'shrink' },
      },
    ],
    end: [
      {
        type: 'button',
        id: 'add',
        label: t('wiki.new.title'),
        icon: 'lucide:plus',
        testId: 'wiki-add',
        collapse: { order: 40 },
      },
    ],
  }
}

/** The command an event stands for; `null` for an event the app does not act on. */
export function wikiHeaderCommand(
  event: WmHeaderEvent,
): WikiHeaderCommand | null {
  if (event.id === 'sidebar' && event.kind === 'toggle') {
    return { kind: 'sidebar' }
  }
  if (event.id === 'q' && event.kind === 'input') {
    return { kind: 'search', text: String(event.value ?? '') }
  }
  if (event.id === 'add' && event.kind === 'click') return { kind: 'add' }
  return null
}
