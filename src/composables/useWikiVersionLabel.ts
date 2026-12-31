import type { WikiHead } from '~/lib/wiki/types'

/** Who wrote a version of a page's text, and when. */
export function useWikiVersionLabel() {
  const { t, d } = useI18n()
  return ({ author, at }: Pick<WikiHead, 'author' | 'at'>): string =>
    t('wiki.page.version', {
      author: t(`wiki.page.author.${author.kind}`),
      at: d(new Date(at), { dateStyle: 'medium', timeStyle: 'short' }),
    })
}
