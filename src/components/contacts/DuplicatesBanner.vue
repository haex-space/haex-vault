<script setup lang="ts">
/**
 * The note above the address book when there are possible duplicates (spec 119, US4): how many,
 * and a button that opens "Merge duplicates". It looks again after every change to the contact
 * tables, so it follows a sync or a merge.
 */
import { duplicateCount } from '~/lib/contacts/duplicates'

const emit = defineEmits<{ review: [] }>()

const { t } = useI18n()
const duplicates = useContactsDuplicates()
const count = ref(0)

async function refreshAsync() {
  try {
    count.value = duplicateCount(await duplicates.listAsync())
  } catch {
    // A failed look is not worth a message: the banner stays as it was and the menu entry still works.
  }
}

onMounted(() => void refreshAsync())
onVaultTablesChanged(['haex_contacts*'], refreshAsync)
</script>

<template>
  <div
    v-if="count > 0"
    class="flex items-center justify-between gap-3 border-b bg-muted px-4 py-2 text-sm"
    data-testid="contacts-duplicates-banner"
  >
    <span>{{ t('contacts.duplicates.banner', { count }, count) }}</span>
    <UiButton
      type="button"
      variant="outline"
      size="sm"
      data-testid="contacts-duplicates-review"
      @click="emit('review')"
    >
      {{ t('contacts.duplicates.review') }}
    </UiButton>
  </div>
</template>
