<script setup lang="ts">
/**
 * One entry of "Meldungen" opened (spec 117 US2, US4): its full text, a copy of it, a bug ticket
 * drafted from it (`SettingsMessageHistoryTicket`), and what happened around it, the entries of every source from 10 seconds before to 10 seconds after it (research
 * R8), with the entry itself marked. Log and extension texts are technical detail and stand in
 * monospace.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { MessageHistoryEntry } from '@bindings/MessageHistoryEntry'

const props = defineProps<{ entry: MessageHistoryEntry | null }>()
const open = defineModel<boolean>('open', { required: true })

const AROUND_ERROR_TOAST = 'message-history-around'

const { t } = useI18n()
const { errString } = useErrorString()

const neighbours = ref<MessageHistoryEntry[]>([])
const loading = ref(false)
let request = 0

const identity = (entry: MessageHistoryEntry) => `${entry.source}:${entry.key}`

const technical = computed(() => props.entry?.source !== 'toast')

const kindLabel = (entry: MessageHistoryEntry) =>
  entry.level ?? t(`settings.messageHistory.kinds.${entry.kind}`)

/** The entry as plain text: what "Kopieren" puts on the clipboard. */
function plain(entry: MessageHistoryEntry): string {
  const head = [
    new Date(entry.at).toISOString(),
    kindLabel(entry),
    entry.origin,
  ]
    .filter(Boolean)
    .join(' ')
  return [head, entry.title, entry.text].filter(Boolean).join('\n')
}

async function loadAsync(entry: MessageHistoryEntry) {
  const current = ++request
  loading.value = true
  neighbours.value = []
  try {
    const found = await invoke<MessageHistoryEntry[]>(
      'message_history_around',
      { at: entry.at, source: entry.source, key: entry.key },
    )
    if (current === request) neighbours.value = found
  } catch (error) {
    if (current === request)
      toast.error(errString(error), { id: AROUND_ERROR_TOAST })
  } finally {
    if (current === request) loading.value = false
  }
}

watch(
  () => [open.value, props.entry] as const,
  ([isOpen, entry]) => {
    if (isOpen && entry) void loadAsync(entry)
    else request++
  },
  { immediate: true },
)

function copyLegacy(text: string) {
  const textarea = document.createElement('textarea')
  textarea.value = text
  textarea.style.position = 'fixed'
  textarea.style.opacity = '0'
  document.body.append(textarea)
  textarea.select()
  let copied: boolean
  try {
    copied = document.execCommand('copy')
  } finally {
    textarea.remove()
  }
  if (!copied) throw new Error('Clipboard copy failed')
}

async function copyText(text: string) {
  if (!navigator.clipboard?.writeText) return copyLegacy(text)
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    return copyLegacy(text)
  }
}

async function copyAsync() {
  if (!props.entry) return
  try {
    await copyText(plain(props.entry))
    toast.success(t('settings.messageHistory.sheet.copied'))
  } catch (error) {
    toast.error(errString(error))
  }
}
</script>

<template>
  <ShadcnSheet v-model:open="open">
    <ShadcnSheetContent
      class="w-full overflow-y-auto sm:max-w-2xl"
      data-testid="message-history-sheet"
    >
      <template v-if="entry">
        <ShadcnSheetHeader>
          <ShadcnSheetTitle class="break-words whitespace-pre-wrap">
            {{ entry.title }}
          </ShadcnSheetTitle>
          <ShadcnSheetDescription>
            {{ kindLabel(entry) }} · {{ new Date(entry.at).toLocaleString() }}
            <template v-if="entry.origin"> · {{ entry.origin }}</template>
          </ShadcnSheetDescription>
        </ShadcnSheetHeader>

        <div class="flex flex-col gap-4 px-4 pb-4">
          <pre
            v-if="entry.text"
            class="text-sm break-words whitespace-pre-wrap"
            :class="{ 'font-mono text-xs': technical }"
            data-testid="message-history-sheet-text"
            >{{ entry.text }}</pre>
          <div>
            <UiButton
              size="sm"
              variant="outline"
              type="button"
              data-testid="message-history-copy"
              @click="copyAsync"
            >
              {{ t('settings.messageHistory.sheet.copy') }}
            </UiButton>
          </div>

          <SettingsMessageHistoryTicket :entry="entry" :copy="copyText" />

          <SettingsGroup
            :label="t('settings.messageHistory.sheet.around')"
            data-testid="message-history-around"
          >
            <li v-if="loading" class="px-4 py-3 text-sm text-muted-foreground">
              {{ t('settings.messageHistory.loading') }}
            </li>
            <SettingsLogEntry
              v-for="near in neighbours"
              :key="identity(near)"
              :kind="near.kind"
              :level-label="kindLabel(near)"
              :at="near.at"
              :origin="near.origin"
              :title="near.title"
              :text="near.text"
              :repeats="near.repeats"
              :class="{ 'bg-muted': identity(near) === identity(entry) }"
              :aria-current="identity(near) === identity(entry) || undefined"
              :data-source="near.source"
              :data-current="identity(near) === identity(entry) || undefined"
              data-testid="message-history-neighbour"
            />
          </SettingsGroup>
        </div>
      </template>
    </ShadcnSheetContent>
  </ShadcnSheet>
</template>
