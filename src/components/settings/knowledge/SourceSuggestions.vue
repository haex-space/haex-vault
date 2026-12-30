<script setup lang="ts">
/**
 * The suggested sources of haex-brain by topic (spec 130 US2): each with its address pattern,
 * added one by one or a topic at once. One that is permitted shows as added.
 */
import type { SourceTopic } from '~/types/bindings/SourceTopic'
import type { SuggestedSource } from '~/types/bindings/SuggestedSource'

const props = defineProps<{ topics: SourceTopic[]; permitted: string[] }>()
const emit = defineEmits<{ add: [addresses: string[]] }>()

const { t, te, locale } = useI18n()

const languages = computed(
  () => new Intl.DisplayNames([locale.value], { type: 'language' }),
)

const added = (source: SuggestedSource) =>
  props.permitted.includes(source.address)

const topicName = (topic: SourceTopic) =>
  locale.value.startsWith('de') ? topic.nameDe : topic.nameEn

function about(source: SuggestedSource) {
  const kind = `settings.knowledge.sources.kinds.${source.publisherKind}`
  return [
    languages.value.of(source.language),
    te(kind) ? t(kind) : source.publisherKind,
    t('settings.knowledge.sources.license', {
      license: source.license ?? t('settings.knowledge.sources.licenseUnknown'),
    }),
  ].join(' · ')
}
</script>

<template>
  <div class="flex flex-col gap-3" data-testid="knowledge-suggestions">
    <SettingsGroup
      v-for="topic in topics"
      :key="topic.id"
      :label="topicName(topic)"
    >
      <SettingsRow
        v-for="source in topic.sources"
        :key="source.address"
        :title="source.name"
        :data-testid="`knowledge-suggestion-${topic.id}`"
      >
        <template #description>
          <span class="block break-all">{{ source.address }}</span>
          <span class="block">{{ about(source) }}</span>
        </template>
        <span v-if="added(source)" class="text-sm text-muted-foreground">
          {{ t('settings.knowledge.sources.added') }}
        </span>
        <UiButton
          v-else
          type="button"
          :aria-label="
            t('settings.knowledge.sources.addSuggestion', {
              name: source.name,
            })
          "
          data-testid="knowledge-suggestion-add"
          @click="emit('add', [source.address])"
        >
          {{ t('settings.knowledge.sources.addButton') }}
        </UiButton>
      </SettingsRow>
      <SettingsRow
        v-if="topic.sources.filter((source) => !added(source)).length > 1"
        :title="t('settings.knowledge.sources.addTopic')"
      >
        <UiButton
          type="button"
          :aria-label="
            t('settings.knowledge.sources.addTopicNamed', {
              topic: topicName(topic),
            })
          "
          :data-testid="`knowledge-topic-add-${topic.id}`"
          @click="
            emit(
              'add',
              topic.sources.map((source) => source.address),
            )
          "
        >
          {{ t('settings.knowledge.sources.addButton') }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>
  </div>
</template>
