import { lineText, type Msg, type RowState } from '~/lib/providers/rowState'

/**
 * Turns the pieces of a provider's state (`lib/providers/rowState.ts`) into the words of the
 * current language: a key with its parameters, a plural by count, or text as it is.
 */
export function useProviderText() {
  const { t } = useI18n()

  function render(msg: Msg): string {
    if ('text' in msg) return msg.text
    if (msg.count !== undefined) return t(msg.key, msg.count)
    return t(msg.key, msg.params ?? {})
  }

  /** The whole line of a row, the way the title attribute and the check read it. */
  function line(state: Pick<RowState, 'lead' | 'tail'>): string {
    return lineText(state, render)
  }

  return { render, line }
}
