// The update policy of a vendor in `catalog.json` (spec 122 FR-020): the oldest version its
// adapter works with and the ranges of broken ones. The Rust side validates the written file.
import type { Catalog } from './entry.ts'

export interface Policy {
  minimum?: string
  block?: { from: string; to: string; reason: string }
}

export function setPolicy(
  catalog: Catalog,
  vendorId: string,
  policy: Policy,
): Catalog {
  const next = structuredClone(catalog)
  const vendor = next.vendors.find((v) => v.vendor === vendorId)
  const updates = vendor?.updates as
    { minimum: string; blocked?: unknown[] } | undefined
  if (!updates) throw new Error(`${vendorId} has no update source`)
  if (policy.minimum) updates.minimum = policy.minimum
  if (policy.block) (updates.blocked ??= []).push(policy.block)
  return next
}
