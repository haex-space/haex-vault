<script setup lang="ts">
/**
 * Why HaexVault wants to use the local network, before the system asks (spec 106, FR-021). Mounted
 * once in `app.vue`; `useLocalNetwork().ensureAskedAsync()` opens it. "Not now" and closing the
 * sheet go on without the permission (FR-022).
 */
import { toast } from 'vue-sonner'

const { t } = useI18n()
const { errString } = useErrorString()
const { open, requestAsync, finish } = useLocalNetwork()

const asking = ref(false)

// action-exempt: the answer to a system permission is the person's own, never an agent's.
async function onAllow() {
  asking.value = true
  try {
    await requestAsync()
  } catch (error) {
    toast.error(errString(error), { id: 'local-network-request' })
  } finally {
    asking.value = false
    finish()
  }
}

function onOpenChange(next: boolean) {
  if (!next && !asking.value) finish()
}
</script>

<template>
  <UiDrawerModal
    :open="open"
    :title="t('permissions.localNetwork.title')"
    @update:open="onOpenChange"
  >
    <template #content>
      <p
        class="px-6 py-2 text-sm text-muted-foreground"
        data-testid="local-network-sheet"
      >
        {{ t('permissions.localNetwork.text') }}
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-col gap-2">
        <UiButton
          type="button"
          :loading="asking"
          class="w-full"
          data-testid="local-network-allow"
          @click="onAllow"
        >
          {{ t('permissions.localNetwork.allow') }}
        </UiButton>
        <UiButton
          type="button"
          variant="ghost"
          :disabled="asking"
          class="w-full"
          data-testid="local-network-later"
          @click="finish"
        >
          {{ t('permissions.localNetwork.later') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
