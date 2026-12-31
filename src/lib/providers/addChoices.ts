// What the "Add provider" row offers (spec 121 FR-025, amended by spec 128 FR-009): every CLI vendor
// this device lists, connected or not, then the OpenAI-compatible server. Pure, so
// `scripts/check-provider-search.ts` can load it with Node type stripping.

export type AddChoice =
  { kind: 'vendor'; vendor: string } | { kind: 'endpoint' }

/** The vendors to offer: none on a device that cannot run them, where synced accounts are listed. */
export function addableVendors(
  entries: readonly { kind: string; key: string; vendor?: string }[],
  delegatesBlocked: boolean,
): string[] {
  if (delegatesBlocked) return []
  const vendors = entries.flatMap((entry) => {
    if (entry.kind === 'vendor') return [entry.key]
    return entry.vendor === undefined ? [] : [entry.vendor]
  })
  return [...new Set(vendors)]
}

export function addChoices(input: {
  /** The vendors the list shows on this device, in list order. */
  vendors: readonly string[]
}): AddChoice[] {
  return [
    ...input.vendors.map((vendor): AddChoice => ({ kind: 'vendor', vendor })),
    { kind: 'endpoint' },
  ]
}
