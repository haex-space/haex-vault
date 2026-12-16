// The icon of a provider in the model picker's rail (spec 120 FR-004, research R4). Lucide for the generic
// ones, the logos in `src/assets/brand-icons` (collection `haex-brand`, see its NOTICE) for the vendors
// that have one; both are bundled for offline use. A vendor without a fixed icon gets the first letter of
// its name. Icon names are string literals so the icon bundle scan reads them from this `.ts` file.

export const FAVORITES_ICON = 'lucide:star'
export const SETTINGS_ICON = 'lucide:plus'

export type ProviderIcon = { icon: string } | { letter: string }

const VENDOR_ICONS: Record<string, string> = {
  local: 'lucide:cpu',
  claude: 'haex-brand:claude',
  codex: 'haex-brand:openai',
  // Abacus.AI is in no open icon catalogue: `abacusai.svg` wraps the 192 px favicon of abacus.ai (a raster
  // image, so it keeps its own dark tile and does not follow the text colour).
  abacusai: 'haex-brand:abacusai',
}

/** The fixed icon of a known vendor, else the upper-case first letter of `providerName` (`?` when empty). */
export function providerIcon(
  vendor: string | undefined,
  providerName: string,
): ProviderIcon {
  if (vendor !== undefined && Object.hasOwn(VENDOR_ICONS, vendor)) {
    return { icon: VENDOR_ICONS[vendor]! }
  }
  const first = Array.from(providerName.trim())[0]
  return { letter: first === undefined ? '?' : first.toUpperCase() }
}
