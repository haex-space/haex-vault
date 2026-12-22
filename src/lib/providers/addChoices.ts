// What the "Add provider" row offers (spec 121 FR-025): the CLI vendors this device lists that are
// not connected yet, then the OpenAI-compatible server (always). Pure, so
// `scripts/check-provider-search.ts` can load it with Node type stripping.

export type AddChoice =
  { kind: 'vendor'; vendor: string } | { kind: 'endpoint' }

/** A vendor is connected when a provider of it is stored and it has credentials (spec 121 stage C). */
export function addChoices(input: {
  /** The vendors the list shows on this device, in list order. */
  vendors: readonly string[]
  connected: (vendor: string) => boolean
}): AddChoice[] {
  return [
    ...input.vendors
      .filter((vendor) => !input.connected(vendor))
      .map((vendor): AddChoice => ({ kind: 'vendor', vendor })),
    { kind: 'endpoint' },
  ]
}
