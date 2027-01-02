<script setup lang="ts">
/**
 * "Sprachassistent" under KI → Sprache (spec 066 T045, FR-038): the pause that ends what was said
 * (`assistant.pauseMs`, FR-012), how long the wake word continues the last conversation
 * (`assistant.continueMins`, FR-015) and the language of spoken conversations (`assistant.language`, FR-002a): the interface language
 * unless the user picks another one, for example to practise it. Below, the voices of that language
 * and the speaking rate (`VoiceSetting`; one page with it and no list of what is missing since
 * operator 2026-11-03: a voice that is not here shows its own download), the wake word with its
 * sensitivity (`WakeWordSetting`, FR-011), and the people haex listens to (`SpeakersSetting`,
 * FR-016a).
 * Saved on selection (spec 023 FR-021).
 */
import { toast } from 'vue-sonner'
import {
  assistantLabelKey,
  CONVERSATION_LANGUAGE_KEY,
  CONVERSATION_LANGUAGES,
  ENABLED_KEY,
  parseConversationLanguage,
  spokenLanguage,
  type ConversationLanguage,
  parsePause,
  PAUSE_KEY,
  PAUSE_MS,
  CONTINUE_MINS,
  CONTINUE_MINS_KEY,
  continueMinsChoices,
  parseContinueMins,
} from '~/lib/assistant/settings'
import { useSettingsDevice } from '~/components/settings/deviceContext'

const { t, locale } = useI18n()
const { errString } = useErrorString()
const { getPrefAsync, setPrefAsync } = usePreferences()
const device = useSettingsDevice()

const scope = computed(() => ({
  kind: 'device' as const,
  uuid: device.info.value.vaultDeviceUuid,
}))

const conversationLanguage = ref<ConversationLanguage>('ui')

function languageName(language: string): string {
  const name =
    new Intl.DisplayNames([locale.value], { type: 'language' }).of(language) ??
    language
  return name.charAt(0).toLocaleUpperCase(locale.value) + name.slice(1)
}

/** "Wie die Oberfläche (Deutsch)", then each language in the interface's words. */
const languageOptions = computed(() =>
  CONVERSATION_LANGUAGES.map((value) => ({
    value,
    label:
      value === 'ui'
        ? t('settings.assistantPage.languageUi', {
            language: languageName(spokenLanguage('ui', locale.value)),
          })
        : languageName(value),
  })),
)
const pauseMs = ref<number>(PAUSE_MS.default)
const pauseLabel = computed(() =>
  t('settings.assistantPage.seconds', {
    value: (pauseMs.value / 1000).toLocaleString(locale.value, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    }),
  }),
)
const continueMins = ref<number>(CONTINUE_MINS.default)
const continueOptions = computed(() =>
  continueMinsChoices(continueMins.value).map((mins) => ({
    value: String(mins),
    label:
      mins === 0
        ? t('settings.assistantPage.continueNever')
        : t('settings.assistantPage.minutes', { count: mins }, mins),
  })),
)
const loading = ref(true)
/** Whether the assistant was left on, for the hint about the microphone. */
const assistantOn = ref(false)
/** The settings could not be read (shown as a toast); the page then shows no controls. */
const loadFailed = ref(false)
const saving = ref(false)

async function reloadAsync(quiet = false) {
  if (!quiet) loading.value = true
  loadFailed.value = false
  try {
    const [pause, language, continued, enabled] = await Promise.all([
      getPrefAsync(scope.value, PAUSE_KEY),
      getPrefAsync(scope.value, CONVERSATION_LANGUAGE_KEY),
      getPrefAsync(scope.value, CONTINUE_MINS_KEY),
      getPrefAsync(scope.value, ENABLED_KEY),
    ])
    assistantOn.value = enabled === 'true'
    continueMins.value = parseContinueMins(continued)
    pauseMs.value = parsePause(pause)
    conversationLanguage.value = parseConversationLanguage(language)
  } catch (e) {
    loadFailed.value = true
    toast.error(`${t('errors.prefLoadFailed')}: ${errString(e)}`)
  } finally {
    loading.value = false
  }
}

/** Takes the value from the event: on a key press the slider reports it before it updates the model. */
async function savePauseAsync([value]: number[]) {
  if (value === undefined) return
  pauseMs.value = value
  saving.value = true
  try {
    // action-exempt: how long the assistant waits is this device's own choice; spec 066 gives agents no action for it.
    await setPrefAsync(scope.value, PAUSE_KEY, String(value))
  } catch (e) {
    toast.error(
      t('settings.assistantPage.saveFailed', {
        reason: errString(e),
      }),
    )
  } finally {
    saving.value = false
  }
}

async function saveContinueAsync(value: string) {
  const previous = continueMins.value
  continueMins.value = parseContinueMins(value)
  saving.value = true
  try {
    // action-exempt: how long the wake word continues a conversation on this device is the user's own choice; spec 066 gives agents no action for it.
    await setPrefAsync(
      scope.value,
      CONTINUE_MINS_KEY,
      String(continueMins.value),
    )
  } catch (e) {
    continueMins.value = previous
    toast.error(
      t('settings.assistantPage.saveFailed', {
        reason: errString(e),
      }),
    )
  } finally {
    saving.value = false
  }
}

async function saveLanguageAsync(value: string) {
  const previous = conversationLanguage.value
  conversationLanguage.value = parseConversationLanguage(value)
  saving.value = true
  try {
    // action-exempt: the language of this device's spoken conversations is the user's own choice on the assistant page; spec 066 gives agents no action for it.
    await setPrefAsync(
      scope.value,
      CONVERSATION_LANGUAGE_KEY,
      conversationLanguage.value,
    )
  } catch (e) {
    // The select shows what is stored, not a choice that was never saved.
    conversationLanguage.value = previous
    toast.error(
      t('settings.assistantPage.saveFailed', {
        reason: errString(e),
      }),
    )
  } finally {
    saving.value = false
  }
}

onMounted(() => reloadAsync())
onVaultTablesChanged(['preferences'], () => {
  if (!saving.value) return reloadAsync(true)
})
</script>

<template>
  <section class="flex flex-col gap-6">
    <div v-if="loading" class="text-sm text-muted-foreground">
      {{ t('onboarding.wizard.loadingDeviceInfo') }}
    </div>

    <template v-if="!loading && !loadFailed">
      <PermissionsHint v-if="assistantOn" feature="voiceAssistant" />
      <SettingsGroup>
        <SettingsRow
          :title="t(assistantLabelKey('assistant.language'))"
          :description="t('settings.assistantPage.languageHint')"
          label-for="settings-assistant-language"
        >
          <SettingsSelect
            id="settings-assistant-language"
            :model-value="conversationLanguage"
            :options="languageOptions"
            :disabled="saving"
            data-testid="settings-assistant-language"
            @update:model-value="saveLanguageAsync"
          />
        </SettingsRow>
        <SettingsRow :description="t('settings.assistantPage.pauseHint')">
          <template #title>
            <span id="settings-assistant-pause-label">{{
              t(assistantLabelKey('assistant.pauseMs'))
            }}</span>
          </template>
          <span class="flex items-center gap-3">
            <ShadcnSlider
              :model-value="[pauseMs]"
              :min="PAUSE_MS.min"
              :max="PAUSE_MS.max"
              :step="PAUSE_MS.step"
              aria-labelledby="settings-assistant-pause-label"
              :aria-valuetext="pauseLabel"
              class="w-36"
              data-testid="settings-assistant-pause"
              @update:model-value="pauseMs = $event?.[0] ?? pauseMs"
              @value-commit="savePauseAsync"
            />
            <span class="w-12 text-right text-sm tabular-nums">
              {{ pauseLabel }}
            </span>
          </span>
        </SettingsRow>
        <SettingsRow
          :title="t(assistantLabelKey('assistant.continueMins'))"
          :description="t('settings.assistantPage.continueHint')"
          label-for="settings-assistant-continue"
        >
          <SettingsSelect
            id="settings-assistant-continue"
            :model-value="String(continueMins)"
            :options="continueOptions"
            :disabled="saving"
            data-testid="settings-assistant-continue"
            @update:model-value="saveContinueAsync"
          />
        </SettingsRow>
      </SettingsGroup>

      <SettingsAssistantWakeWordSetting />

      <SettingsAssistantVoiceSetting
        :language="spokenLanguage(conversationLanguage, locale)"
      />

      <SettingsAssistantSpeakersSetting
        :language="spokenLanguage(conversationLanguage, locale)"
      />
    </template>
  </section>
</template>
