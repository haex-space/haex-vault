// What the "Add provider" row offers (spec 121 FR-025, amended by spec 128 FR-009): every CLI vendor
// this device lists, connected or not, then the OpenAI-compatible server. Pure, so
// `scripts/check-provider-search.ts` can load it with Node type stripping.

export type AddChoice =
  { kind: 'vendor'; vendor: string } | { kind: 'endpoint' }

export function addChoices(input: {
  /** The vendors the list shows on this device, in list order. */
  vendors: readonly string[]
}): AddChoice[] {
  return [
    ...input.vendors.map((vendor): AddChoice => ({ kind: 'vendor', vendor })),
    { kind: 'endpoint' },
  ]
}
