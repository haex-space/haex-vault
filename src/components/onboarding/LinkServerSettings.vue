<script setup lang="ts">
/**
 * The servers of the link form (spec 024, spec 085): the Nostr-Relays and iroh-Relays a new
 * installation uses to find the main device. Any change by hand makes servers that came with a link
 * text the person's own. `LinkForm.vue` shows them in its accordion; the state is in `LinkSheet.vue`.
 */
import {
  serverEntries,
  withEnabled,
  withoutServer,
} from '~/lib/sync/serverEntries'

const nostrRelays = defineModel<string[]>('nostrRelays', { required: true })
const irohRelays = defineModel<string[]>('irohRelays', { required: true })
const disabledRelays = defineModel<string[]>('disabledRelays', {
  required: true,
})
/** The servers came with a link text and are still exactly what it brought. */
const fromLink = defineModel<boolean>('fromLink', { required: true })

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
  <div class="contents">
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
  </div>
</template>
