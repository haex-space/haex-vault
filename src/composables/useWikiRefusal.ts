import type { WikiRefusal } from '~/types/bindings/WikiRefusal'

/** Says in words why a page, its text or a statement was not stored. */
export function useWikiRefusal() {
  const { t, te } = useI18n()

  return (refusal: WikiRefusal): string => {
    if (refusal.kind === 'rejected') {
      const check = `wiki.refused.check.${refusal.check}`
      return te(check) ? t(check) : t('wiki.refused.check.other')
    }
    const { kind, ...params } = refusal
    return t(`wiki.refused.${kind}`, params)
  }
}
