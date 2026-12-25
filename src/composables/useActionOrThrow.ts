/**
 * Like `useAction`, for controls that already handle errors with
 * `try`/`catch` (spec 020-tab-navigation, T052): resolves the action's result
 * and, on failure, rethrows the handler's original error (or an `Error` with
 * the outcome message), so existing structured error parsing — such as
 * HuggingFace error keys — keeps working unchanged. An action bound to a tab
 * needs the `tabId` of the tab it is for.
 */
export function useActionOrThrow(id: string, tabId?: string) {
  const wm = useWindowManagerStore()
  return async (input: Record<string, unknown> = {}): Promise<unknown> => {
    const outcome = await wm.runAction(id, input, { kind: 'user' }, tabId)
    if (outcome.ok) return outcome.result
    throw outcome.error !== undefined
      ? outcome.error
      : new Error(outcome.message)
  }
}
