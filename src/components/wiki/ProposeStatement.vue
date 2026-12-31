<script setup lang="ts">
/**
 * Offering a statement as knowledge (spec 133, US2): it goes through the intake of haex-brain with
 * the quote it rests on, which is looked up in the source. A refusal keeps the form as it is; one
 * about the quote or the source stands at its field.
 */
import { toast } from 'vue-sonner'
import { pagePath } from '~/lib/wiki/registry'
import { parsePartialDate, STATEMENT_TYPES } from '~/lib/wiki/claims'
import type { WikiPageRef } from '~/lib/wiki/types'
import type { WikiRefusal } from '~/types/bindings/WikiRefusal'

const props = defineProps<{ wiki: string; page: WikiPageRef }>()
const open = defineModel<boolean>('open', { required: true })

const { t, locale } = useI18n()
const { errString } = useErrorString()
const refusalText = useWikiRefusal()
const fieldLabels = useFieldLabels()
const router = useTabRouter()
const store = useWikiStore()

const empty = () => ({
  text: '',
  type: 'assessment',
  source: '',
  quote: '',
  holder: '',
  givenOn: '',
  language: locale.value === 'de' ? 'de' : 'en',
})
const form = reactive(empty())
const errors = reactive({ source: '', quote: '' })
const busy = ref(false)
let left = false
onUnmounted(() => (left = true))

const types = computed(() =>
  STATEMENT_TYPES.map((value) => ({
    value,
    label: t(`settings.knowledge.claimTypes.${value}`),
  })),
)
const languages = computed(() =>
  ['de', 'en'].map((value) => ({
    value,
    label: t(`wiki.propose.languages.${value}`),
  })),
)
const givenOn = computed(() => form.givenOn.trim())
const dateError = computed(() =>
  givenOn.value && !parsePartialDate(givenOn.value)
    ? t('wiki.propose.dateForm')
    : '',
)
/** An assessment holds as of a date (haex-brain FR-060). */
const needsDate = computed(() => form.type === 'assessment')
const ready = computed(
  () =>
    [form.text, form.source, form.quote, form.holder].every((text) =>
      text.trim(),
    ) &&
    !dateError.value &&
    (!needsDate.value || givenOn.value !== ''),
)

watch(form, () => Object.assign(errors, { source: '', quote: '' }))

/** `atField`: whether the form still shows what was refused. */
function refuse(refusal: WikiRefusal, atField: boolean) {
  const said = refusalText(refusal)
  const about = refusal.kind === 'rejected' ? refusal.check : refusal.kind
  if (!atField) toast.error(said)
  else if (about === 'source' || about === 'source_not_permitted')
    errors.source = said
  else if (about === 'quote') errors.quote = said
  else toast.error(said)
}

async function proposeAsync() {
  if (!ready.value || busy.value) return
  busy.value = true
  const proposedOn = props.page.id
  const from = router.route.path
  const sent = JSON.stringify(form)
  try {
    const answer = await store.proposeAsync({
      wiki: props.wiki,
      page: props.page.title,
      type: form.type,
      text: form.text.trim(),
      source: form.source.trim(),
      quote: form.quote.trim(),
      language: form.language,
      holder: form.holder.trim(),
      givenOn: parsePartialDate(givenOn.value),
    })
    if (answer.refused) {
      refuse(
        answer.refused,
        !left && open.value && JSON.stringify(form) === sent,
      )
      return
    }
    // The next statement, typed while this one was checked, stays.
    const typedOn = JSON.stringify(form) !== sent
    if (!typedOn) {
      Object.assign(form, empty())
      open.value = false
    }
    // Its own page shows the claim; one that stands elsewhere already is shown there.
    if (!answer.page) {
      toast.info(t('wiki.propose.unread'))
    } else if (answer.page.id !== proposedOn) {
      toast.info(t('wiki.propose.elsewhere', { title: answer.page.title }))
      if (!typedOn && router.route.path === from)
        router.push(pagePath(answer.page.id))
    }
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
    :title="t('wiki.propose.title')"
    :description="t('wiki.propose.what')"
    @update:open="open = $event"
  >
    <template #content>
      <form
        id="wiki-propose"
        class="flex flex-col gap-4 px-6 py-2"
        data-testid="wiki-propose"
        @submit.prevent="proposeAsync"
      >
        <UiTextarea
          id="wiki-propose-text"
          v-model="form.text"
          rows="2"
          :label="t('wiki.propose.text')"
          data-testid="wiki-propose-text"
        />
        <UiSelect
          v-model="form.type"
          :options="types"
          :label="t('wiki.propose.type')"
        />
        <UiInput
          id="wiki-propose-holder"
          v-model="form.holder"
          type="text"
          :label="t('wiki.propose.holder')"
          :labels="fieldLabels.input.value"
          data-testid="wiki-propose-holder"
        />
        <UiInput
          id="wiki-propose-date"
          v-model="form.givenOn"
          type="text"
          :label="
            t(needsDate ? 'wiki.propose.date' : 'wiki.propose.dateOptional')
          "
          :labels="fieldLabels.input.value"
          :error="dateError"
          data-testid="wiki-propose-date"
        />
        <UiInput
          id="wiki-propose-source"
          v-model="form.source"
          type="text"
          :label="t('wiki.propose.source')"
          :labels="fieldLabels.input.value"
          :error="errors.source"
          data-testid="wiki-propose-source"
        />
        <UiTextarea
          id="wiki-propose-quote"
          v-model="form.quote"
          rows="3"
          :label="t('wiki.propose.quote')"
          :error="errors.quote"
          data-testid="wiki-propose-quote"
        />
        <UiSelect
          v-model="form.language"
          :options="languages"
          :label="t('wiki.propose.language')"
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
          form="wiki-propose"
          :loading="busy"
          :disabled="!ready"
          data-testid="wiki-propose-send"
        >
          {{ t('wiki.propose.send') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
