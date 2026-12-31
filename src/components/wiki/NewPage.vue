<script setup lang="ts">
/**
 * Creating a page (spec 133, US2): its title and the wiki it goes to, or the name of a new wiki.
 * The title is not in any path; a title the wiki already has is refused at the field. Afterwards
 * the editor opens.
 */
import { toast } from 'vue-sonner'
import { editPath } from '~/lib/wiki/registry'

const props = defineProps<{
  /** Filled in, for a link to a page that does not exist yet. */
  presetTitle?: string
  /** The wiki it is preset to. */
  presetWiki?: string
}>()
const open = defineModel<boolean>('open', { required: true })

/** The entry of the list that stands for a wiki with a new name; the others are ids. */
const NEW = 'new'

const { t } = useI18n()
const { errString } = useErrorString()
const refusalText = useWikiRefusal()
const fieldLabels = useFieldLabels()
const router = useTabRouter()
const store = useWikiStore()

const title = ref('')
const chosen = ref<string>(NEW)
const newWiki = ref('')
const error = ref('')
const busy = ref(false)
/** Counts openings and closings: an answer counts only for the dialog that asked. */
let session = 0

const options = computed(() => [
  ...store.wikis.map(({ id, name }) => ({ value: id, label: name })),
  { value: NEW, label: t('wiki.new.newWiki') },
])
const wiki = computed(
  () =>
    store.wikis.find(({ id }) => id === chosen.value)?.name ??
    newWiki.value.trim(),
)
const ready = computed(() => title.value.trim() !== '' && wiki.value !== '')

watch(
  open,
  (shown) => {
    session++
    if (!shown) return
    title.value = props.presetTitle ?? ''
    const preset = store.wikis.find(({ name }) => name === props.presetWiki)
    chosen.value = (preset ?? store.wikis[0])?.id ?? NEW
    newWiki.value = ''
    error.value = ''
  },
  { immediate: true },
)
onUnmounted(() => session++)
watch([title, wiki], () => (error.value = ''))

async function createAsync() {
  if (!ready.value || busy.value) return
  busy.value = true
  const asked = session
  try {
    const answer = await store.addPageAsync(wiki.value, title.value.trim())
    if (answer.refused) {
      const said = refusalText(answer.refused)
      if (asked === session) error.value = said
      else toast.error(said)
      return
    }
    // Closed meanwhile: the page is there, and what the user does now goes on.
    if (asked !== session) return
    open.value = false
    router.push(editPath(answer.page.id))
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
    :title="t('wiki.new.title')"
    @update:open="open = $event"
  >
    <template #content>
      <form
        id="wiki-new-page"
        class="flex flex-col gap-4 px-6 py-2"
        data-testid="wiki-new-page"
        @submit.prevent="createAsync"
      >
        <UiInput
          id="wiki-new-title"
          v-model="title"
          type="text"
          :label="t('wiki.new.name')"
          :labels="fieldLabels.input.value"
          :error="error"
          autofocus
          data-testid="wiki-new-title"
        />
        <UiSelect
          v-if="store.wikis.length"
          v-model="chosen"
          :options="options"
          :label="t('wiki.new.wiki')"
          data-testid="wiki-new-wiki"
        />
        <UiInput
          v-if="chosen === NEW"
          id="wiki-new-wiki-name"
          v-model="newWiki"
          type="text"
          :label="t('wiki.new.wikiName')"
          :labels="fieldLabels.input.value"
          data-testid="wiki-new-wiki-name"
        />
      </form>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton type="button" variant="outline" @click="open = false">
          {{ t('wiki.cancel') }}
        </UiButton>
        <UiButton
          type="submit"
          form="wiki-new-page"
          :loading="busy"
          :disabled="!ready"
          data-testid="wiki-new-create"
        >
          {{ t('wiki.new.create') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
