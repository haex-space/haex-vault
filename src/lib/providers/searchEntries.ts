// The providers as hits of the settings search (spec 121 US6, FR-026): the registry holds one
// location with a route parameter, so the provider views cannot be searched from it. The caller
// passes the accounts, the vendors without one and the stored endpoints; each becomes one entry that opens
// `/ai/providers/<key or id>`. Pure, loaded by `scripts/check-provider-search.ts`.

/** The location every provider view is (the registry's `ai.providers.provider`). */
export const PROVIDER_LOCATION_ID = 'ai.providers.provider'

export type SearchExtra = {
  /** The registry location the hit belongs to; it gives the trail and the icon fallback. */
  locationId: string
  path: string
  label: string
  /** More words the query may match besides the label. */
  keywords: string
}

export function providerSearchEntries(input: {
  vendors: readonly { key: string; title: string; keywords: string }[]
  accounts: readonly { id: string; title: string; keywords: string }[]
  endpoints: readonly { id: string; name: string }[]
  endpointKeywords: string
}): SearchExtra[] {
  return [
    ...input.vendors.map((vendor) => ({
      locationId: PROVIDER_LOCATION_ID,
      path: `/ai/providers/${vendor.key}`,
      label: vendor.title,
      keywords: vendor.keywords,
    })),
    ...input.accounts.map((account) => ({
      locationId: PROVIDER_LOCATION_ID,
      path: `/ai/providers/${account.id}`,
      label: account.title,
      keywords: account.keywords,
    })),
    ...input.endpoints.map((endpoint) => ({
      locationId: PROVIDER_LOCATION_ID,
      path: `/ai/providers/${endpoint.id}`,
      label: endpoint.name,
      keywords: input.endpointKeywords,
    })),
  ]
}
