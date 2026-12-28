// What the "Merge duplicates" dialog decides (spec 119, US4): which groups and pairs a click on
// "Merge" sends to the backend. Pure — relative `.ts` imports, so the Node check script
// (`scripts/check-contacts-duplicates.ts`) loads it.
//
// The shapes below are the parts of the generated `DuplicatesOverview` and
// `ContactsDuplicatesMergeArgs` it reads and writes; those bindings import each other without the
// `.ts` extension, which the Node scripts cannot follow, and the real types are assignable to these.

export type DuplicateContact = {
  id: string
  name: string
  phones: string[]
  emails: string[]
}

export type DuplicatesOverview = {
  clear: { winner: DuplicateContact; losers: DuplicateContact[] }[]
  uncertain: { first: DuplicateContact; second: DuplicateContact }[]
  heldBack: boolean
}

export type DuplicatePairArg = { first: string; second: string }

export type DuplicatesMergeArgs = {
  groups: { winner: string; losers: string[] }[]
  pairs: DuplicatePairArg[]
  keepApart: DuplicatePairArg[]
}

/** What the person decides for an uncertain pair: nothing yet, merge it, or "two people". */
export type PairChoice = 'later' | 'merge' | 'apart'

export type DuplicatesSelection = {
  /** Winner ids of the clear groups left ticked. */
  winners: ReadonlySet<string>
  /** The choice per pair, by `pairKey`; a pair without an entry is `later`. */
  pairs: Readonly<Record<string, PairChoice>>
}

export const pairKey = (first: string, second: string): string =>
  `${first}\u0000${second}`

/** Every clear group starts ticked; every pair waits. */
export function initialSelection(
  overview: DuplicatesOverview,
): DuplicatesSelection {
  return {
    winners: new Set(overview.clear.map((group) => group.winner.id)),
    pairs: {},
  }
}

/** The contact as one line: name, numbers and addresses. */
export function describeContact(
  contact: DuplicateContact,
  noName = '',
): string {
  return [contact.name || noName, ...contact.phones, ...contact.emails]
    .filter((part) => part.length > 0)
    .join(' · ')
}

/** How many contacts the overview is about, for the banner. */
export function duplicateCount(overview: DuplicatesOverview): number {
  return (
    overview.clear.reduce((sum, group) => sum + group.losers.length, 0) +
    overview.uncertain.length
  )
}

/** The arguments of `contacts_duplicates_merge`; only ticked groups and pairs set to merge. */
export function mergeArgs(
  overview: DuplicatesOverview,
  selection: DuplicatesSelection,
): DuplicatesMergeArgs {
  return {
    groups: overview.clear
      .filter((group) => selection.winners.has(group.winner.id))
      .map((group) => ({
        winner: group.winner.id,
        losers: group.losers.map((loser) => loser.id),
      })),
    pairs: overview.uncertain
      .filter(
        (pair) =>
          selection.pairs[pairKey(pair.first.id, pair.second.id)] === 'merge',
      )
      .map((pair) => ({ first: pair.first.id, second: pair.second.id })),
    keepApart: keptApart(overview, selection),
  }
}

/** The pairs the person marked as two people, to remember on this device (FR-008). */
export function keptApart(
  overview: DuplicatesOverview,
  selection: DuplicatesSelection,
): DuplicatePairArg[] {
  return overview.uncertain
    .filter(
      (pair) =>
        selection.pairs[pairKey(pair.first.id, pair.second.id)] === 'apart',
    )
    .map((pair) => ({ first: pair.first.id, second: pair.second.id }))
}

/**
 * How many contacts merge away when everything in `args` merges. Overlapping choices form one
 * group with one winner, so a contact counts once.
 */
export function expectedMerges(args: DuplicatesMergeArgs): number {
  const parent = new Map<string, string>()
  const root = (id: string): string => {
    const up = parent.get(id)
    return up === undefined ? id : root(up)
  }
  const join = (a: string, b: string) => {
    const [from, to] = [root(a), root(b)]
    if (from !== to) parent.set(from, to)
  }
  for (const group of args.groups) {
    for (const loser of group.losers) join(loser, group.winner)
  }
  for (const pair of args.pairs) join(pair.second, pair.first)
  return parent.size
}

/** Whether a click on "Merge" would do anything. */
export function hasWork(
  overview: DuplicatesOverview,
  selection: DuplicatesSelection,
): boolean {
  const args = mergeArgs(overview, selection)
  return (
    args.groups.length > 0 || args.pairs.length > 0 || args.keepApart.length > 0
  )
}
