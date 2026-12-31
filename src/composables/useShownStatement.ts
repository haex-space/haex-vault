import { shownStatement, type ClaimContent } from '~/lib/brain/statement'

/** What a claim says, with numbers as the language of the app writes them (`shownStatement`). */
export function useShownStatement() {
  const { locale } = useI18n()
  // The second character of 1.5 as the language writes it.
  const decimal = computed(() =>
    new Intl.NumberFormat(locale.value).format(1.5).charAt(1),
  )
  return (content: ClaimContent | null) =>
    shownStatement(content, decimal.value)
}
