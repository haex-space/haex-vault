<script setup lang="ts">
/**
 * Giving a page another title (spec 133, FR-010). No text changes: links with the earlier title
 * keep leading to it. A title that is not free is refused at the field.
 */
import { toast } from 'vue-sonner'
import type { WikiPageRef } from '~/lib/wiki/types'

const props = defineProps<{ page: WikiPageRef }>()
const open = defineModel<boolean>('open', { required: true })

const { t } = useI18n()
const { errString } = useErrorString()
const refusalText = useWikiRefusal()
const fieldLabels = useFieldLabels()
const store = useWikiStore()

const title = ref('')
const error = ref('')
const busy = ref(false)
/** Counts openings and closings: an answer counts only for the dialog that asked. */
let session = 0

const ready = computed(
  () => title.value.trim() !== '' && title.value.trim() !== props.page.title,
)

watch(
  open,
  (shown) => {
    session++
    if (!shown) return
    title.value = props.page.title
    error.value = ''
  },
  { immediate: true },
)
onUnmounted(() => session++)
watch(title, () => (error.value = ''))

async function renameAsync() {
  if (!ready.value || busy.value) return
  busy.value = true
  const asked = session
  try {
    const answer = await store.renamePageAsync(
      props.page.id,
      title.value.trim(),
    )
    if (answer.refused) {
      const said = refusalText(answer.refused)
      if (asked === session) error.value = said
      else toast.error(said)
      return
    }
    if (asked === session) open.value = false
  } catch (cause) {
    toast.error(errString(cause))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <UiDrawerModal
    v-if="open"
    :open="open"
    :title="t('wiki.rename.title')"
    @update:open="open = $event"
  >
    <template #content>
      <form
        id="wiki-rename-page"
        class="flex flex-col gap-4 px-6 py-2"
        data-testid="wiki-rename-page"
        @submit.prevent="renameAsync"
      >
        <UiInput
          id="wiki-rename-title"
          v-model="title"
          type="text"
          :label="t('wiki.new.name')"
          :labels="fieldLabels.input.value"
          :error="error"
          autofocus
          data-testid="wiki-rename-title"
        />
        <p class="text-sm text-muted-foreground">
          {{ t('wiki.rename.links') }}
        </p>
      </form>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton type="button" variant="outline" @click="open = false">
          {{ t('wiki.cancel') }}
        </UiButton>
        <UiButton
          type="submit"
          form="wiki-rename-page"
          :loading="busy"
          :disabled="!ready"
          data-testid="wiki-rename-confirm"
        >
          {{ t('wiki.rename.action') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
