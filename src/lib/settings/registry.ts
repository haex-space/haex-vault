// Settings registry (spec 023-settings-app, research R1–R3, data-model.md, contracts §1): the
// categories of the sidebar and every location of the settings app. One source for the route
// patterns, sidebar, overview rows, header and location titles. Pure — the Vue side attaches the
// components in `components/wm/appRoutes.ts`.
import { normalizePath, type TabHistory } from '../wm/navigation.ts'
import { matchRoute } from '../wm/routeMatch.ts'
import { PERMISSIONS } from '../permissions/registry.ts'

export type SettingsCategoryId =
  | 'general'
  | 'ai'
  | 'storage'
  | 'chat'
  | 'extensions'
  | 'federation'
  | 'developer'

/** Headings of an overview that groups its rows by task. */
export type SettingsGroupId = 'chat' | 'speech' | 'agents'

/** What this device has, as far as the settings differ by it. */
export type DeviceFacts = {
  /** Permissions the system lets a person grant (spec 127). */
  systemPermissions?: boolean
}

export function offeredOn(
  location: SettingsLocation,
  facts: DeviceFacts,
): boolean {
  return !location.requires || facts[location.requires] === true
}

export type SettingsCategory = {
  id: SettingsCategoryId
  /** The category's own location. */
  path: string
  icon: string
  titleKey: string
}

export type SettingsLocation = {
  id: string
  /** Route pattern relative to `/` (`''` is `/` itself). */
  pattern: string
  category: SettingsCategoryId
  /** Target of the header back arrow; only sub-views have one. */
  parent?: string
  /** Only locations shown as an overview row. */
  icon?: string
  /** The heading an overview row is listed under; rows without one stand alone. */
  group?: SettingsGroupId
  /** Title in the header and the history list; may use the route params. */
  titleKey: string
  /** One line under the title where the location appears as a row (overview, search entry). The
   * header shows no description (operator decision 2026-09-26). */
  descriptionKey?: string
  overviewRow: boolean
  /** What a device must have for the location to be offered; its route exists everywhere. */
  requires?: keyof DeviceFacts
  /** Synonyms the settings search matches besides title and description (FR-023); only locations
   * without route params are searchable. */
  keywordsKey?: string
  /** Labels of the single settings on this location's view, each its own search hit (FR-023). */
  settingKeys?: readonly string[]
}

function category(
  id: SettingsCategoryId,
  path: string,
  icon: string,
): SettingsCategory {
  return {
    id,
    path,
    icon,
    titleKey: `settings.categories.${id}.title`,
  }
}

/** In sidebar order (FR-005). */
export const SETTINGS_CATEGORIES: readonly SettingsCategory[] = [
  category('general', '/', 'lucide:sliders-horizontal'),
  category('ai', '/ai', 'lucide:sparkles'),
  category('storage', '/storage', 'lucide:cloud'),
  category('chat', '/chat', 'lucide:message-circle'),
  category('extensions', '/extensions', 'lucide:puzzle'),
  category('federation', '/federation', 'lucide:share-2'),
  // Spec 111: only while developer mode is on (`categoriesFor`).
  category('developer', '/developer', 'lucide:flask-conical'),
]

/** The categories of the sidebar: the developer category only while developer mode is on. */
export function categoriesFor(
  developerMode: boolean,
): readonly SettingsCategory[] {
  return SETTINGS_CATEGORIES.filter(
    (category) => developerMode || category.id !== 'developer',
  )
}

function categoryLocation(
  id: SettingsCategoryId,
  settingKeys?: readonly string[],
): SettingsLocation {
  return {
    id,
    pattern: SETTINGS_CATEGORIES.find((c) => c.id === id)!.path.slice(1),
    category: id,
    titleKey: `settings.categories.${id}.title`,
    overviewRow: false,
    keywordsKey: `settings.categories.${id}.keywords`,
    settingKeys,
  }
}

function subView(
  id: string,
  pattern: string,
  parent: string,
  options: {
    icon?: string
    group?: SettingsGroupId
    overviewRow?: boolean
    row?: boolean
    requires?: keyof DeviceFacts
    settingKeys?: readonly string[]
  } = {},
): SettingsLocation {
  const shownAsRow = (options.overviewRow ?? false) || (options.row ?? false)
  return {
    id,
    pattern,
    category: parent.split('.')[0] as SettingsCategoryId,
    parent,
    icon: options.icon,
    group: options.group,
    titleKey: `settings.locations.${id}.title`,
    descriptionKey: shownAsRow
      ? `settings.locations.${id}.description`
      : undefined,
    overviewRow: options.overviewRow ?? false,
    keywordsKey: pattern.includes(':')
      ? undefined
      : `settings.locations.${id}.keywords`,
    settingKeys: options.settingKeys,
    requires: options.requires,
  }
}

/** Overview rows appear in this order. */
export const SETTINGS_LOCATIONS: readonly SettingsLocation[] = [
  // Spec 042: "Allgemein" is an overview of "Grundeinstellung" and "Erscheinungsbild".
  categoryLocation('general'),
  subView('general.basic', 'general/basic', 'general', {
    icon: 'lucide:settings-2',
    overviewRow: true,
    settingKeys: [
      'settings.language.label',
      'settings.sessionRestore.title',
      'settings.screenCapture.title',
      'settings.diagnosticLog.title',
    ],
  }),
  subView('general.about', 'general/about', 'general', {
    icon: 'lucide:info',
    overviewRow: true,
    settingKeys: ['settings.alias.label', 'settings.appVersion.title'],
  }),
  // Spec 117: every toast shown in this vault, to read again later.
  subView('general.messages', 'general/messages', 'general', {
    icon: 'lucide:message-square-warning',
    overviewRow: true,
  }),
  // Spec 127: what the system lets HaexVault do, where it has such permissions.
  subView('general.permissions', 'general/permissions', 'general', {
    icon: 'lucide:shield-check',
    overviewRow: true,
    requires: 'systemPermissions',
    settingKeys: PERMISSIONS.map((permission) => permission.nameKey),
  }),
  // The same page with one setting's permissions on top; a hint leads here.
  subView(
    'general.permissions.for',
    'general/permissions/for/:feature',
    'general.permissions',
    { requires: 'systemPermissions' },
  ),
  // Reached from its row in "Grundeinstellung"; an agent opens it with `wm.app.open` (FR-014).
  subView('general.basic.password', 'general/basic/password', 'general.basic', {
    icon: 'lucide:key-round',
    row: true,
  }),
  subView('general.appearance', 'general/appearance', 'general', {
    icon: 'lucide:palette',
    overviewRow: true,
    settingKeys: [
      'settings.colorScheme.label',
      'settings.background.label',
      'settings.iconSet.label',
      'settings.appearance.primary',
      'settings.appearance.secondary',
      'settings.appearance.tertiary',
      'settings.appearance.window',
      'settings.appearance.container',
      'settings.appearance.text',
      'settings.appearance.component',
      'settings.appearance.windowHint',
    ],
  }),
  // Spec 045: the dock's placement on this device and its entries for the vault.
  subView('general.dock', 'general/dock', 'general', {
    icon: 'lucide:panel-bottom',
    overviewRow: true,
    settingKeys: [
      'settings.dock.style',
      'settings.dock.edge',
      'settings.dock.align',
      'settings.dock.mode',
      'settings.dock.items',
    ],
  }),
  // Spec 053: the licenses of the bundled icon sets.
  subView('general.licenses', 'general/licenses', 'general', {
    icon: 'lucide:scale',
    overviewRow: true,
  }),
  // Spec 112: what stays on this device, by kind and size.
  subView('general.localData', 'general/local-data', 'general', {
    icon: 'lucide:hard-drive',
    overviewRow: true,
  }),
  // "KI" gathers the models and the agents, grouped by task in the overview.
  categoryLocation('ai'),
  // "Anbieter": Claude, Codex and OpenAI-compatible endpoints (spec 055 US5) on one page; an
  // endpoint's page is reached from its row. Its views have a route parameter, so the search gets
  // them as data (`useProviderSearchEntries`, spec 121 US6); an agent opens one with `wm.app.open`.
  subView('ai.providers', 'ai/providers', 'ai', {
    icon: 'lucide:plug',
    group: 'chat',
    overviewRow: true,
  }),
  subView('ai.providers.provider', 'ai/providers/:providerId', 'ai.providers'),
  // "Lokale Modelle": the models on this device and the way to get more. Not a row of the overview:
  // it is a row of the providers page (spec 121), and a search finds it.
  subView('ai.local', 'ai/local', 'ai', {
    icon: 'lucide:hard-drive',
  }),
  subView('ai.local.search', 'ai/local/search', 'ai.local', {
    icon: 'lucide:search',
    row: true,
  }),
  subView('ai.local.repo', 'ai/local/repo/:owner/:name', 'ai.local.search'),
  subView('ai.speech', 'ai/speech', 'ai', {
    icon: 'lucide:mic',
    group: 'speech',
    overviewRow: true,
  }),
  // Spec 066 T161: the pause that ends what was said; FR-015: how long the wake word continues a
  // conversation; FR-002a: the language of conversations; US8: the voice
  // per language and the speaking rate (one page with "Stimme" since operator 2026-11-03).
  subView('ai.speech.assistant', 'ai/speech/assistant', 'ai', {
    icon: 'lucide:audio-waveform',
    group: 'speech',
    overviewRow: true,
    settingKeys: [
      'settings.assistant.labels.language',
      'settings.assistant.labels.pauseMs',
      'settings.assistant.labels.continueMins',
      'settings.assistant.labels.voice',
      'settings.assistant.labels.speechRate',
    ],
  }),
  // Spec 066 US8: the assistant's tones, their volume and a sample of each.
  subView('ai.speech.tones', 'ai/speech/tones', 'ai', {
    icon: 'lucide:bell-ring',
    group: 'speech',
    overviewRow: true,
    settingKeys: [
      'settings.assistant.labels.tonesEnabled',
      'settings.assistant.labels.tonesVolume',
    ],
  }),
  // Spec 083: agent profiles, one set of rights for every kind of access, for every agent in it.
  // The tool rounds one chat answer may use sit on the same page.
  subView('ai.profiles', 'ai/profiles', 'ai', {
    icon: 'lucide:users',
    group: 'agents',
    overviewRow: true,
    settingKeys: ['agentProfiles.toolRounds.label'],
  }),
  subView('ai.profiles.profile', 'ai/profiles/:profileId', 'ai.profiles'),
  // Spec 097: the pages of the agents' shared memory; the user reads, searches and edits them here.
  subView('ai.memory', 'ai/memory', 'ai', {
    icon: 'lucide:brain',
    group: 'agents',
    overviewRow: true,
  }),
  subView('ai.memory.page', 'ai/memory/:pageId', 'ai.memory'),
  // Spec 021 + 083 PR M2: the switch of the MCP access on this device, the setup snippets, and the
  // registered external agents with their log and revoking them.
  subView('ai.access', 'ai/access', 'ai', {
    icon: 'lucide:plug',
    group: 'agents',
    overviewRow: true,
  }),
  subView('ai.access.log', 'ai/access/:agentId/log', 'ai.access'),
  // Spec 065: the agent browser, its browser, trackers and cookies.
  subView('ai.browser', 'ai/browser', 'ai', {
    icon: 'lucide:globe',
    group: 'agents',
    overviewRow: true,
  }),
  // Spec 065 FR-046: the cookies of the agent browser's profile, by website; reached from the
  // agent browser's page, never searched for.
  subView('ai.browser.cookies', 'ai/browser/cookies', 'ai.browser'),
  // haex-brain T069: the knowledge base's settings, one set for the whole vault; which sources it
  // may fetch from (FR-028) is the user's choice.
  subView('ai.knowledge', 'ai/knowledge', 'ai', {
    icon: 'lucide:library',
    group: 'agents',
    overviewRow: true,
    settingKeys: [
      'settings.knowledge.revisions.title',
      'settings.knowledge.archiveAge.title',
    ],
  }),
  // Spec 130: the permitted sources and the validity per claim type, linked from that page.
  subView('ai.knowledge.sources', 'ai/knowledge/sources', 'ai.knowledge', {
    row: true,
    settingKeys: ['settings.knowledge.sources.title'],
  }),
  subView('ai.knowledge.validity', 'ai/knowledge/validity', 'ai.knowledge', {
    row: true,
    settingKeys: ['settings.knowledge.freshness.title'],
  }),
  // Spec 038: storage connections (S3) and the storages on them. The forms and the removal are
  // reached from the list, never searched for.
  categoryLocation('storage'),
  subView('storage.connection', 'storage/connections/:connectionId', 'storage'),
  subView(
    'storage.storage',
    'storage/connections/:connectionId/storages/:storageId',
    'storage',
  ),
  subView('storage.remove', 'storage/remove/:kind/:id', 'storage'),
  // Spec 072 FR-080: the settings of the chat with contacts; the Blossom-Server comes first.
  categoryLocation('chat'),
  // Spec 017: installed extensions, installing from a file.
  categoryLocation('extensions'),
  // Reached from an extension's row in the list, never searched for.
  // Spec 049: the External Bridge for browser extensions, a row of its own in the list.
  subView(
    'extensions.browserBridge',
    'extensions/browser-bridge',
    'extensions',
    {
      icon: 'lucide:globe',
      row: true,
    },
  ),
  // Spec 069: the marketplaces of the vault, a row of its own in the list; `new` creates one.
  subView('extensions.marketplaces', 'extensions/marketplaces', 'extensions', {
    icon: 'lucide:store',
    row: true,
  }),
  // Spec 110 FR-031: what extensions keep running without a window, a row of its own in the list.
  subView('extensions.background', 'extensions/background', 'extensions', {
    icon: 'lucide:activity',
    row: true,
  }),
  subView(
    'extensions.marketplaces.edit',
    'extensions/marketplaces/:id',
    'extensions.marketplaces',
  ),
  subView('extensions.detail', 'extensions/:extensionId', 'extensions'),
  categoryLocation('federation', ['settings.federation.deviceAccess.title']),
  subView('federation.link', 'federation/devices/link', 'federation', {
    icon: 'lucide:qr-code',
    row: true,
  }),
  // Reached from a device's row in the list, never searched for (spec 024, FR-026).
  subView(
    'federation.remove',
    'federation/devices/:devicePubkey/remove',
    'federation',
  ),
  // Spec 111: the self-test of this device, run from here by a person.
  categoryLocation('developer'),
  subView('developer.selfTest', 'developer/self-test', 'developer', {
    icon: 'lucide:clipboard-check',
    overviewRow: true,
  }),
]

/** A `RoutePattern` that also names its location, so `appRoutes.ts` can attach the view. */
export type SettingsRoutePattern = {
  path: string
  titleKey?: string
  locationId?: string
  children?: readonly SettingsRoutePattern[]
}

/** A root `/` with one flat child per location, so an overview is never rendered together with
 * one of its sub-views (research R1). */
export function settingsRoutePatterns(): SettingsRoutePattern[] {
  return [
    {
      path: '/',
      children: SETTINGS_LOCATIONS.map((location) => ({
        path: location.pattern,
        titleKey: location.titleKey,
        locationId: location.id,
      })),
    },
  ]
}

export function locationFor(
  path: string,
): { location: SettingsLocation; params: Record<string, string> } | undefined {
  const match = matchRoute(settingsRoutePatterns(), path)
  const id = match?.chain[1]?.locationId
  const location = SETTINGS_LOCATIONS.find((candidate) => candidate.id === id)
  return location && match ? { location, params: match.params } : undefined
}

export function categoryOf(path: string): SettingsCategoryId | undefined {
  return locationFor(path)?.location.category
}

export function overviewRows(
  categoryId: SettingsCategoryId,
  facts: DeviceFacts = {},
): SettingsLocation[] {
  return SETTINGS_LOCATIONS.filter(
    (location) =>
      location.category === categoryId &&
      location.overviewRow &&
      offeredOn(location, facts),
  )
}

/** The overview rows of a category under their headings, in registry order; `group` is
 * `undefined` for rows without one. Rows of one group stay together at the group's first row. */
export function overviewGroups(
  categoryId: SettingsCategoryId,
  facts: DeviceFacts = {},
): { group: SettingsGroupId | undefined; rows: SettingsLocation[] }[] {
  const groups: {
    group: SettingsGroupId | undefined
    rows: SettingsLocation[]
  }[] = []
  for (const row of overviewRows(categoryId, facts)) {
    const existing = row.group && groups.find((g) => g.group === row.group)
    if (existing) existing.rows.push(row)
    else groups.push({ group: row.group, rows: [row] })
  }
  return groups
}

/** The path of a location without route params (every parent is one). */
export function locationPath(location: SettingsLocation): string {
  return normalizePath(`/${location.pattern}`)
}

/** The parent's path of a sub-view, `undefined` for a category. */
export function parentPathOf(location: SettingsLocation): string | undefined {
  const parent = SETTINGS_LOCATIONS.find(
    (candidate) => candidate.id === location.parent,
  )
  return parent ? locationPath(parent) : undefined
}

export type HeaderBack =
  { kind: 'back'; path: string } | { kind: 'push'; path: string }

/** FR-009: where the header arrow of the current location leads. Back to the previous station
 * when it lies in the same category (so KI → Lokale Modelle → Suche
 * returns to Lokale Modelle, and the search keeps its query), as a tab back without a
 * second entry; otherwise — after a deep link, a sidebar or search jump from another category —
 * to the registry parent. `undefined` for a category start page, which has no arrow. */
export function headerBack(history: TabHistory): HeaderBack | undefined {
  const current = history.entries[history.index]
  const here = current ? locationFor(current.location.path) : undefined
  const parentPath = here ? parentPathOf(here.location) : undefined
  if (!here || !parentPath) return undefined
  const previous = history.entries[history.index - 1]
  if (
    previous &&
    categoryOf(previous.location.path) === here.location.category
  ) {
    return { kind: 'back', path: normalizePath(previous.location.path) }
  }
  return { kind: 'push', path: normalizePath(parentPath) }
}
