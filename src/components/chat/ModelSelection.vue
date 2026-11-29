<script setup lang="ts">
/**
 * The chat page's "nothing installed/configured yet" state, rendered
 * inline inside the message area — never blocking the composer or thread
 * sidebar, so the chat window itself is reachable the instant the page
 * opens. Only shown when literally no model exists anywhere (parent gates
 * on `noModelsInstalled`).
 *
 * First-time setup happens in one place only: the AI settings page, where
 * local models are downloaded and API providers are added. This state
 * therefore offers a single button that opens it, instead of duplicating
 * the model catalog here. Picking among models that DO exist happens
 * exclusively through the composer's own model control
 * (`ChatComposerSettingsPopover`) — see `[instance].vue`.
 */
const { t } = useI18n()
const openSettings = useAction('wm.app.open')

function openAiSettings() {
  void openSettings({ appId: 'system.settings', at: '/ai' })
}
</script>

<template>
  <div class="mx-auto w-full max-w-2xl py-6">
    <h2 class="text-lg font-semibold mb-4">
      {{ t('chat.empty.noModelsTitle') }}
    </h2>
    <p class="text-sm text-muted-foreground mb-6">
      {{ t('chat.empty.noModelsDescription') }}
    </p>
    <UiButton type="button" @click="openAiSettings">
      {{ t('chat.empty.openAiSettings') }}
    </UiButton>
  </div>
</template>
