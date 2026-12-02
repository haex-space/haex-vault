<script setup lang="ts">
/**
 * The servers of the link form (spec 024, spec 085): the Nostr-Relays and iroh-Relays a new
 * installation uses to find the main device. When a link text brought them, they fold to one line
 * until the person opens them; any change by hand makes them the person's own. Moved out of
 * `LinkSheet.vue` unchanged (spec 106), which keeps the state in the form and passes it in.
 */
import {
  serverEntries,
  withEnabled,
  withoutServer,
} from '~/lib/sync/serverEntries'

defineProps<{
  /** How many servers the link text brought, for the one line that replaces the lists. */
  takenOver: number
}>()

const nostrRelays = defineModel<string[]>('nostrRelays', { required: true })
const irohRelays = defineModel<string[]>('irohRelays', { required: true })
const disabledRelays = defineModel<string[]>('disabledRelays', {
  required: true,
})
/** The servers came with a link text and are still exactly what it brought. */
const fromLink = defineModel<boolean>('fromLink', { required: true })
/** The lists are open although the servers came with a link text. */
const open = defineModel<boolean>('open', { required: true })

const { t } = useI18n()

type Kind = 'nostr' | 'iroh'

function addedOf(kind: Kind): string[] {
  return kind === 'nostr' ? nostrRelays.value : irohRelays.value
}

function setAdded(kind: Kind, urls: string[]) {
  if (kind === 'nostr') nostrRelays.value = urls
  else irohRelays.value = urls
}

async function addRelayAsync(kind: Kind, url: string): Promise<boolean> {
  fromLink.value = false
  setAdded(kind, [...addedOf(kind), url])
  fromLink.value = false
  return true
}

function onToggleRelay(url: string, enabled: boolean) {
  fromLink.value = false
  disabledRelays.value = withEnabled(disabledRelays.value, url, enabled)
  fromLink.value = false
}

function onRemoveRelay(kind: Kind, url: string) {
  fromLink.value = false
  const rest = withoutServer(addedOf(kind), disabledRelays.value, url)
  setAdded(kind, rest.added)
  disabledRelays.value = rest.disabled
  fromLink.value = false
}
</script>

<template>
  <div
    v-if="fromLink && !open"
    class="flex items-center justify-between gap-3 rounded-md border px-4 py-3 text-sm"
    data-testid="link-servers-summary"
  >
    <span class="text-muted-foreground">
      {{ t('onboarding.link.serversTaken', { count: takenOver }) }}
    </span>
    <UiButton
      type="button"
      variant="ghost"
      size="sm"
      data-testid="link-servers-open"
      @click="open = true"
    >
      {{ t('onboarding.link.serversShow') }}
    </UiButton>
  </div>
  <template v-else>
    <SettingsServerList
      :label="t('onboarding.link.nostr')"
      :description="t('onboarding.link.nostrDescription')"
      :entries="serverEntries([], nostrRelays, disabledRelays)"
      placeholder="wss://"
      test-id="link-servers-nostr"
      :add-async="(url: string) => addRelayAsync('nostr', url)"
      @toggle="onToggleRelay"
      @remove="onRemoveRelay('nostr', $event)"
    />
    <SettingsServerList
      :label="t('onboarding.link.iroh')"
      :description="t('onboarding.link.irohDescription')"
      :entries="serverEntries([], irohRelays, disabledRelays)"
      placeholder="https://"
      test-id="link-servers-iroh"
      :add-async="(url: string) => addRelayAsync('iroh', url)"
      @toggle="onToggleRelay"
      @remove="onRemoveRelay('iroh', $event)"
    />
  </template>
</template>
