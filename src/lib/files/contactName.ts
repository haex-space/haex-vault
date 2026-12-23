export interface ContactNameSource {
  vaultPubkey: string
  contactName: string
}

/** Adds a short identity suffix when two contacts have the same visible name. */
export function fileContactName(
  vaultPubkey: string,
  contacts: readonly ContactNameSource[],
  fallback: string | null = null,
): string {
  const current = contacts.find(
    (contact) => contact.vaultPubkey === vaultPubkey,
  )
  const name =
    current?.contactName.trim() || fallback?.trim() || vaultPubkey.slice(0, 8)
  const duplicate = contacts.some(
    (contact) =>
      contact.vaultPubkey !== vaultPubkey &&
      contact.contactName.trim().toLowerCase() === name.toLowerCase(),
  )
  return duplicate ? `${name} (${vaultPubkey.slice(-8)})` : name
}
