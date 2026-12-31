/**
 * The names of the accounts as the provider list last gave them (spec 128 FR-010), for places that
 * have only an id and cannot wait for a read, an error message say. `useProviders` fills it.
 */
let names = new Map<string, string>()

export function rememberAccountNames(
  providers: readonly { id: string; name: string }[],
): void {
  names = new Map(providers.map((provider) => [provider.id, provider.name]))
}

/** `undefined` for an id no listed provider has. */
export function accountName(id: string | undefined): string | undefined {
  return id === undefined ? undefined : names.get(id)
}
