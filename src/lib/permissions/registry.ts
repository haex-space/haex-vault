// The permissions HaexVault shows, and the features that need them (spec 127, FR-009, data-model.md,
// research R10). Rust knows only the state of a permission; texts and grouping belong here. One list
// for the onboarding, the settings page and the hints.
import type { SystemPermission } from '@bindings/SystemPermission'
import type { SystemPermissionState } from '@bindings/SystemPermissionState'

export type PermissionGroup = 'recommended' | 'optional'

export interface PermissionDescription {
  id: SystemPermission
  group: PermissionGroup
  icon: string
  nameKey: string
  reasonKey: string
}

function row(
  id: SystemPermission,
  group: PermissionGroup,
  icon: string,
): PermissionDescription {
  return {
    id,
    group,
    icon,
    nameKey: `permissions.items.${id}.name`,
    reasonKey: `permissions.items.${id}.reason`,
  }
}

/** In the order of the spec's table, which is the order of the rows. */
export const PERMISSIONS: readonly PermissionDescription[] = [
  row('localNetwork', 'recommended', 'lucide:wifi'),
  row('notifications', 'recommended', 'lucide:bell'),
  row('camera', 'recommended', 'lucide:camera'),
  row('allFiles', 'optional', 'lucide:folder-open'),
  row('microphone', 'optional', 'lucide:mic'),
  row('contacts', 'optional', 'lucide:contact'),
]

export type PermissionFeature =
  | 'contactsSync'
  | 'chatNotifications'
  | 'deviceFiles'
  | 'deviceSync'
  | 'voiceAssistant'

export interface FeatureDescription {
  permissions: readonly SystemPermission[]
  /** The name of the setting, as its own place calls it. */
  settingKey: string
}

export const PERMISSION_FEATURES: Record<
  PermissionFeature,
  FeatureDescription
> = {
  contactsSync: {
    permissions: ['contacts'],
    settingKey: 'contacts.sync.title',
  },
  chatNotifications: {
    permissions: ['notifications'],
    settingKey: 'settings.chat.notifications.label',
  },
  deviceFiles: {
    permissions: ['allFiles'],
    settingKey: 'settings.federation.deviceAccess.title',
  },
  deviceSync: {
    permissions: ['localNetwork'],
    settingKey: 'settings.categories.federation.title',
  },
  voiceAssistant: {
    permissions: ['microphone'],
    settingKey: 'settings.locations.ai.speech.assistant.title',
  },
}

export function permissionFeature(
  value: string | undefined,
): PermissionFeature | undefined {
  return value !== undefined && Object.hasOwn(PERMISSION_FEATURES, value)
    ? (value as PermissionFeature)
    : undefined
}

export type PermissionSectionId = 'needed' | PermissionGroup | 'granted'

export interface PermissionRow {
  description: PermissionDescription
  state: SystemPermissionState
}

export interface PermissionSection {
  id: PermissionSectionId
  rows: PermissionRow[]
}

/** `SystemPermissionEntry` of the bindings, restated because the scripts' Node resolution cannot
 * load bindings that import other bindings. */
interface Entry {
  permission: SystemPermission
  state: SystemPermissionState
}

const SECTION_ORDER: readonly PermissionSectionId[] = [
  'needed',
  'recommended',
  'optional',
  'granted',
]

/**
 * The groups of the list, each only when it has rows. A permission stands in one group only: an
 * allowed one under "allowed", a missing one of the given feature on top, any other in its own
 * group. A permission the system does not have is not listed.
 */
export function permissionSections(
  entries: readonly Entry[],
  feature?: PermissionFeature,
): PermissionSection[] {
  const needed = feature ? PERMISSION_FEATURES[feature].permissions : []
  const sections = new Map<PermissionSectionId, PermissionRow[]>()
  for (const description of PERMISSIONS) {
    const entry = entries.find((e) => e.permission === description.id)
    if (!entry) continue
    const id: PermissionSectionId =
      entry.state === 'granted'
        ? 'granted'
        : needed.includes(description.id)
          ? 'needed'
          : description.group
    const rows = sections.get(id) ?? []
    rows.push({ description, state: entry.state })
    sections.set(id, rows)
  }
  return SECTION_ORDER.flatMap((id) => {
    const rows = sections.get(id)
    return rows ? [{ id, rows }] : []
  })
}

/** What "Allow recommended" asks for: the recommended ones the system would still ask about. */
export function recommendedToAsk(
  entries: readonly Entry[],
): SystemPermission[] {
  return PERMISSIONS.filter((description) => {
    if (description.group !== 'recommended') return false
    const state = entries.find((e) => e.permission === description.id)?.state
    return state === 'undecided' || state === 'refused'
  }).map((description) => description.id)
}

/** Where the dismissal of a feature's hint is kept, in the device scope (research R10). */
export function hintPrefKey(feature: PermissionFeature): string {
  return `permissions.hint.${feature}`
}

/** A value that cannot be read counts as not dismissed. */
function dismissedPermissions(value: string | null): string[] {
  if (value === null) return []
  try {
    const parsed: unknown = JSON.parse(value)
    return Array.isArray(parsed)
      ? parsed.filter((id) => typeof id === 'string')
      : []
  } catch {
    return []
  }
}

/**
 * The permissions the hint of a feature that is on names (FR-015): every missing one, and none at
 * all when each of them was already missing as the person dismissed the hint. A state that could
 * not be read is not called missing.
 */
export function hintPermissions(
  entries: readonly Entry[],
  feature: PermissionFeature,
  dismissed: string | null,
): SystemPermission[] {
  const missing = PERMISSION_FEATURES[feature].permissions.filter((id) => {
    const state = entries.find((e) => e.permission === id)?.state
    return state !== undefined && state !== 'granted' && state !== 'unknown'
  })
  const seen = dismissedPermissions(dismissed)
  return missing.some((id) => !seen.includes(id)) ? missing : []
}
