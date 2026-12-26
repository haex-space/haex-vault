/** Waits for `answer`; `moved` says that the panel shows another place by then. */
export async function stayingAsync<T>(
  source: { readonly value: unknown },
  path: { readonly value: string | null },
  answer: Promise<T>,
) {
  const from = source.value
  const folder = path.value
  const value = await answer
  return { value, moved: source.value !== from || path.value !== folder }
}
