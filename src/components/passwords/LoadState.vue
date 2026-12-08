<script setup lang="ts">
import { toast } from 'vue-sonner'

/**
 * What a place of the password manager or Wallet shows until the overview has loaded once: a
 * spinner while it loads, and, when the first load failed, a retry button. The reason is a toast,
 * under the id the lists use, so it shows once. Without it a failed first load left the spinner
 * running for good.
 */
defineProps<{
  /** The test id of the spinner. */
  testid?: string
}>()

const { t } = useI18n()
const store = usePasswordsStore()
const failed = computed(
  () => !store.hasLoadedOnce && !store.isLoading && store.lastError !== null,
)
function toastFailure(message: string | null) {
  if (message) toast.error(message, { id: 'passwords-load-failed' })
}
watch(() => store.lastError, toastFailure, { immediate: true })

/** A retry that fails with the same reason leaves `lastError` unchanged, so the watcher stays
 * silent; every failed retry still gets its toast from here (same id, so it shows once). */
async function retryAsync() {
  await store.reloadAsync()
  toastFailure(store.lastError)
}
</script>

<template>
  <div
    v-if="failed"
    class="flex flex-col items-center gap-3 py-10 text-center text-muted-foreground"
    data-testid="passwords-load-failed"
  >
    <UiButton
      variant="outline"
      data-testid="passwords-load-retry"
      @click="retryAsync"
    >
      {{ t('passwords.loadRetry') }}
    </UiButton>
  </div>
  <div
    v-else
    class="flex justify-center py-10 text-muted-foreground"
    role="status"
    :data-testid="testid"
  >
    <Icon name="lucide:loader-circle" class="size-6 animate-spin" />
    <span class="sr-only">{{ t('passwords.loading') }}</span>
  </div>
</template>
