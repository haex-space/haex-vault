<script setup lang="ts">
/**
 * The servers devices find each other through (spec 024, FR-008): Nostr-Relays for the presence
 * meetings and iroh-Relays for the connections. Each change is saved at once, without a save button
 * (spec 023 FR-021). The built-in public servers are always listed and can be switched off, not
 * removed; added ones can be switched off or removed. Both kinds apply at once, also when the
 * change comes from another device (spec 105).
 */
import { toast } from 'vue-sonner'
import type { SyncServers } from '@bindings/SyncServers'
import type { ServersGrace } from '@bindings/ServersGrace'
import {
  phasedOutEntries,
  serverEntries,
  withEnabled,
  withoutServer,
} from '~/lib/sync/serverEntries'

const { t } = useI18n()
const { errString } = useErrorString()
const {
  syncServersGetAsync,
  syncServersDefaultsAsync,
  syncServersGraceGetAsync,
} = useSync()
const setServers = useActionOrThrow('settings.sync.servers.set')
const endGrace = useActionOrThrow('settings.sync.servers.endGrace')

const servers = ref<SyncServers>({
  nostrRelays: [],
  irohRelays: [],
  disabled: [],
})
const defaults = ref<SyncServers>({
  nostrRelays: [],
  irohRelays: [],
  disabled: [],
})
const grace = ref<ServersGrace | null>(null)
const loaded = ref(false)
const busy = ref(false)

/** The longest delay a timer takes; a grace period of 30 days is longer, so the timer re-arms. */
const MAX_TIMER_MS = 2_147_483_647
let endTimer: ReturnType<typeof setTimeout> | undefined

async function loadAsync() {
  clearTimeout(endTimer)
  endTimer = undefined
  try {
    ;[servers.value, defaults.value, grace.value] = await Promise.all([
      syncServersGetAsync(),
      syncServersDefaultsAsync(),
      syncServersGraceGetAsync(),
    ])
    loaded.value = true
  } catch (e) {
    toast.error(errString(e))
    return
  }
  armEndTimer()
}

/** Loads again when the grace period ends by date, so the rows disappear without a reload. */
function armEndTimer() {
  clearTimeout(endTimer)
  if (grace.value === null) return
  const wait = Math.max(grace.value.endsAtMs - Date.now(), 1_000)
  endTimer = setTimeout(
    () => {
      endTimer = undefined
      void loadAsync()
    },
    Math.min(wait, MAX_TIMER_MS),
  )
}

onBeforeUnmount(() => clearTimeout(endTimer))
onMounted(loadAsync)
// The servers are vault preferences: a change made on another device shows here at once.
onVaultTablesChanged(['preferences'], () => {
  if (!busy.value) return loadAsync()
})

type Kind = 'nostrRelays' | 'irohRelays'

async function save(next: SyncServers): Promise<boolean> {
  busy.value = true
  try {
    await setServers({ ...next })
    servers.value = next
    return true
  } catch (e) {
    const reason = (e as { reason?: string })?.reason
    toast.error(reason ?? errString(e))
    return false
  } finally {
    busy.value = false
  }
}

function addAsync(kind: Kind, url: string): Promise<boolean> {
  return save({
    ...servers.value,
    [kind]: [...servers.value[kind], url],
  })
}

async function onToggle(url: string, enabled: boolean) {
  if (busy.value) return
  await save({
    ...servers.value,
    disabled: withEnabled(servers.value.disabled, url, enabled),
  })
}

async function onRemove(kind: Kind, url: string) {
  if (busy.value) return
  const rest = withoutServer(servers.value[kind], servers.value.disabled, url)
  await save({ ...servers.value, [kind]: rest.added, disabled: rest.disabled })
}

async function onEndGrace(kind: Kind, url: string) {
  if (busy.value) return
  busy.value = true
  try {
    await endGrace({ kind: kind === 'nostrRelays' ? 'nostr' : 'iroh', url })
    await loadAsync()
  } catch (e) {
    const reason = (e as { reason?: string })?.reason
    toast.error(reason ?? errString(e))
  } finally {
    busy.value = false
  }
}

const groups = computed(() => [
  {
    kind: 'nostrRelays' as const,
    label: t('settings.federation.servers.nostr'),
    description: t('settings.federation.servers.nostrDescription'),
    placeholder: 'wss://',
    noneNote: t('settings.federation.servers.nostrNone'),
  },
  {
    kind: 'irohRelays' as const,
    label: t('settings.federation.servers.iroh'),
    description: t('settings.federation.servers.irohDescription'),
    placeholder: 'https://',
    noneNote: t('settings.federation.servers.irohNone'),
  },
])
</script>

<template>
  <section v-if="loaded" class="flex flex-col gap-3">
    <SettingsServerList
      v-for="group in groups"
      :key="group.kind"
      :label="group.label"
      :description="group.description"
      :entries="
        serverEntries(
          defaults[group.kind],
          servers[group.kind],
          servers.disabled,
        )
      "
      :placeholder="group.placeholder"
      :none-note="group.noneNote"
      :test-id="`settings-servers-${group.kind}`"
      :busy="busy"
      :phased-out="
        phasedOutEntries(
          grace,
          group.kind,
          serverEntries(
            defaults[group.kind],
            servers[group.kind],
            servers.disabled,
          ),
        )
      "
      :add-async="(url: string) => addAsync(group.kind, url)"
      @toggle="onToggle"
      @remove="onRemove(group.kind, $event)"
      @end-grace="onEndGrace(group.kind, $event)"
    />
  </section>
</template>
