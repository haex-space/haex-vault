/**
 * What a progress report of a sign-in means to the view that started it (spec 128 research R1),
 * also while that view is closed. Pure, so `scripts/check-provider-rows.ts` can load it.
 */
export type SignInEnd =
  /** The sign-in of this account, or a failed one for a new account: nothing runs any more. */
  | { kind: 'ended' }
  /** A sign-in for a new account succeeded and wrote this one. */
  | { kind: 'added'; id: string }

export function signInEnd(
  event: { status: string; providerId?: string | null },
  /** The account signed in; none for a new one. */
  accountId: string | undefined,
  /** The accounts there were when the sign-in for a new one began. */
  before: readonly string[],
): SignInEnd | null {
  const id = event.providerId ?? undefined
  if (event.status === 'error') {
    return id === accountId ? { kind: 'ended' } : null
  }
  if (event.status !== 'success') return null
  if (accountId !== undefined) {
    return id === accountId ? { kind: 'ended' } : null
  }
  // An account that was there before is a late report of an earlier sign-in.
  return id !== undefined && !before.includes(id) ? { kind: 'added', id } : null
}
