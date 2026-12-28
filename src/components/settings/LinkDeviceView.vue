<script setup lang="ts">
/**
 * "Gerät verknüpfen" on a main device (spec 024, user story 5, FR-023, FR-024, FR-038): shows a
 * one-use code as QR and text, then — once the new device proved it — asks whether it may also
 * become a main device, with "nein" preselected and the warning about the total loss. Nothing
 * crosses before the answer. Leaving the view withdraws a code that is still shown.
 *
 * The backend says whether a link succeeded only through `sync-devices-changed`, which it sends
 * right before the status returns to `null`; a `null` without it means the link ended without a
 * new device. How a link ended is a toast; the view then offers only to start again.
 */
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { LinkCodeInfo } from '@bindings/LinkCodeInfo'
import type { LinkingStatus } from '@bindings/LinkingStatus'
import type { LinkProgress } from '@bindings/LinkProgress'
import type { PausedLink } from '@bindings/PausedLink'
import { pausedText } from '~/lib/sync/linkProgress'

type Phase =
  | 'idle'
  | 'code'
  | 'confirm'
  | 'sending'
  | 'done'
  | 'ended'
  | 'failed'
  | 'declined'

const { t } = useI18n()
const { errString } = useErrorString()
const {
  createCodeAsync,
  cancelCodeAsync,
  confirmAsync,
  rejectAsync,
  pausedCancelAsync,
  onHostState,
} = useDeviceLink()
const { syncStatusAsync } = useSync()

const phase = ref<Phase>('idle')
const code = ref<LinkCodeInfo | null>(null)
const newDeviceName = ref('')
const asMain = ref(false)
const busy = ref(false)
const cancellingPaused = ref(new Set<string>())
/** How far the vault has gone over; `null` until the backend knows how much there is. */
const progress = ref<LinkProgress | null>(null)
/** The new device's endpoint id once it is connected, for the connection info. */
const remoteId = ref<string | null>(null)
const linkId = ref<string | null>(null)
const now = ref(Date.now())
let devicesChanged = false
let transferEvents = 0
/** Links a new device broke off and may continue (spec 106): read from the backend, which keeps
 * them over a restart. */
const pausedLinks = ref<PausedLink[]>([])

// `null` when the text is too long for a QR code that scans reliably (spec 085, research R7).
const qrSource = computed(() =>
  code.value?.qrSvg
    ? `data:image/svg+xml;utf8,${encodeURIComponent(code.value.qrSvg)}`
    : '',
)
const remaining = computed(() => {
  if (!code.value) return ''
  const seconds = Math.max(
    0,
    Math.ceil((code.value.expiresAt - now.value) / 1000),
  )
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
})

let ticker: ReturnType<typeof setInterval> | undefined
const stops: UnlistenFn[] = []

/** Reads the paused links again; a failure is a toast, the list stays as it was. */
async function readPaused(): Promise<PausedLink[] | null> {
  try {
    pausedLinks.value = (await syncStatusAsync()).pausedLinks
  } catch (e) {
    toast.error(errString(e), { id: 'link-paused-read' })
  }
  return pausedLinks.value
}

onMounted(async () => {
  void readPaused()
  ticker = setInterval(() => (now.value = Date.now()), 1000)
  stops.push(
    await onHostState(onStatus),
    await listen('sync-devices-changed', () => {
      if (phase.value === 'sending') devicesChanged = true
    }),
  )
})

onBeforeUnmount(() => {
  clearInterval(ticker)
  for (const stop of stops) stop()
  if (phase.value === 'code' || phase.value === 'confirm') {
    cancelCodeAsync().catch(() => {})
  }
})

/** The backend's view of the link; `null` when no code is live any more. */
function onStatus(status: LinkingStatus | null) {
  const endingLinkId = linkId.value
  remoteId.value = status?.remoteId ?? null
  linkId.value = status?.linkId ?? null
  if (status?.stage === 'awaiting_confirmation') {
    newDeviceName.value = status.newDeviceName ?? ''
    asMain.value = false
    phase.value = 'confirm'
    return
  }
  if (status?.stage === 'transferring') {
    transferEvents += 1
    // Our own answer already moved the view to `sending`. A paused link whose device came back
    // continues without any answer: its transfer shows from here on.
    if (
      phase.value === 'idle' ||
      phase.value === 'ended' ||
      phase.value === 'done' ||
      phase.value === 'failed' ||
      phase.value === 'declined'
    ) {
      devicesChanged = false
      newDeviceName.value = status.newDeviceName ?? ''
      phase.value = 'sending'
    }
    if (phase.value === 'sending') progress.value = status.progress ?? null
    return
  }
  if (status?.stage === 'code_shown') return
  if (phase.value === 'sending') {
    void endSending(endingLinkId)
  } else if (phase.value === 'code' || phase.value === 'confirm') {
    finish('ended')
  } else {
    void readPaused()
  }
}

/**
 * The status went away while the vault was going over: either the link ended, or the connection
 * broke and the link waits to be continued, which is not a failure (the list of paused links shows
 * it).
 */
async function endSending(endingLinkId: string | null) {
  const eventsBeforeRead = transferEvents
  const paused = await readPaused()
  if (paused === null || transferEvents !== eventsBeforeRead) return
  // Before `devicesChanged`: the device list may have changed through another link that finished
  // meanwhile, and a link that is still paused did not.
  if (
    endingLinkId !== null &&
    paused.some((link) => link.linkId === endingLinkId)
  ) {
    phase.value = 'idle'
    return
  }
  if (devicesChanged) return finish('done')
  finish('failed')
}

/** "Paused: <name>, <percent> %", or without the name when the record from before did not keep it. */
function pausedTitle(link: PausedLink): string {
  const text = pausedText(
    link.progress ?? null,
    link.newDeviceName ?? null,
    false,
  )
  if (text.percent === null) {
    return text.name === null
      ? t('link.paused.titleUnnamedUnknown')
      : t('link.paused.titleUnknown', { name: text.name })
  }
  return text.name === null
    ? t('link.paused.titleUnnamed', { percent: text.percent })
    : t('link.paused.title', { name: text.name, percent: text.percent })
}

/** Gives up a paused link; a new device that returns is then refused. */
async function onCancelPaused(link: PausedLink) {
  if (cancellingPaused.value.has(link.linkId)) return
  cancellingPaused.value.add(link.linkId)
  try {
    await pausedCancelAsync(link.linkId)
    await readPaused()
  } catch (e) {
    toast.error(errString(e))
    await readPaused()
  } finally {
    cancellingPaused.value.delete(link.linkId)
  }
}

/** The end of a link: its outcome is a toast, the view keeps only the button to start again. */
function finish(next: 'done' | 'ended' | 'failed' | 'declined') {
  phase.value = next
  if (next === 'done')
    toast.success(t('settings.link.done', { name: newDeviceName.value }))
  // The user's own decision: neither a success nor an error.
  else if (next === 'declined') toast.info(t('settings.link.declined'))
  else toast.error(t(`settings.link.${next}`))
}

async function onShowCode() {
  busy.value = true
  try {
    code.value = await createCodeAsync()
    phase.value = 'code'
  } catch (e) {
    const kind = (e as { kind?: string })?.kind
    toast.error(
      kind === 'NotMainDevice' ? t('settings.link.notMain') : errString(e),
    )
  } finally {
    busy.value = false
  }
}

async function onCancel() {
  phase.value = 'idle'
  code.value = null
  try {
    await cancelCodeAsync()
  } catch (e) {
    toast.error(errString(e))
  }
}

async function onConfirm() {
  busy.value = true
  devicesChanged = false
  progress.value = null
  phase.value = 'sending'
  try {
    await confirmAsync(asMain.value)
  } catch (e) {
    if (phase.value === 'sending') phase.value = 'confirm'
    toast.error(errString(e))
  } finally {
    busy.value = false
  }
}

async function onReject() {
  busy.value = true
  // The backend may emit the cleared status before rejectAsync resolves; mark the choice first so
  // that event cannot be mistaken for an unexpected end of the link.
  phase.value = 'declined'
  try {
    await rejectAsync()
    finish('declined')
  } catch (e) {
    phase.value = 'confirm'
    toast.error(errString(e))
  } finally {
    busy.value = false
  }
}

/** The code alone, or the link with the vault's name and servers (spec 085). */
async function onCopy(whole: boolean) {
  if (!code.value) return
  try {
    await navigator.clipboard.writeText(
      whole ? code.value.text : code.value.code,
    )
    toast.success(t('settings.link.copied'))
  } catch (e) {
    toast.error(errString(e))
  }
}

function onAgain() {
  phase.value = 'idle'
  code.value = null
}
</script>

<template>
  <section class="flex flex-col gap-3" data-testid="link-device-view">
    <SettingsGroup
      v-if="pausedLinks.length > 0 && phase !== 'sending'"
      :label="t('link.paused.list')"
      data-testid="link-paused-list"
    >
      <SettingsRow
        v-for="link in pausedLinks"
        :key="link.linkId"
        icon="lucide:pause"
        :title="pausedTitle(link)"
        :description="
          t('link.paused.until', {
            time: new Date(link.expiresAt).toLocaleString(),
          })
        "
        data-testid="link-paused"
      >
        <UiButton
          variant="outline"
          :disabled="cancellingPaused.has(link.linkId)"
          data-testid="link-paused-cancel"
          @click="onCancelPaused(link)"
        >
          {{ t('link.paused.cancel') }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup v-if="phase === 'idle'">
      <SettingsRow
        icon="lucide:qr-code"
        :title="t('settings.link.startTitle')"
        :description="t('settings.link.startDescription')"
      >
        <UiButton
          :loading="busy"
          data-testid="link-show-code"
          @click="onShowCode"
        >
          {{ t('settings.link.showCode') }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>

    <template v-else-if="phase === 'code' && code">
      <SettingsGroup :label="t('settings.link.codeLabel')">
        <li
          class="flex flex-col items-center gap-3 px-4 py-5 text-center"
          data-testid="link-code-shown"
          :data-link-text="code.text"
        >
          <img
            v-if="qrSource"
            :src="qrSource"
            :alt="t('settings.link.qrAlt')"
            class="size-48 rounded-md bg-background p-2"
          />
          <p
            v-else
            class="text-sm text-muted-foreground"
            data-testid="link-no-qr"
          >
            {{ t('settings.link.noQr') }}
          </p>
          <p
            class="font-mono text-lg tracking-wider select-all"
            data-testid="link-code-text"
          >
            {{ code.code }}
          </p>
          <p class="text-sm text-muted-foreground">
            {{ t('settings.link.codeHint') }}
          </p>
          <p class="text-sm text-muted-foreground">
            {{ t('settings.link.qrHint') }}
          </p>
          <p class="text-sm text-muted-foreground">
            {{ t('settings.link.validFor', { time: remaining }) }}
          </p>
          <div class="flex gap-2">
            <UiButton variant="outline" @click="onCopy(false)">
              {{ t('settings.link.copy') }}
            </UiButton>
            <UiButton
              variant="outline"
              data-testid="link-copy-link"
              @click="onCopy(true)"
            >
              {{ t('settings.link.copyLink') }}
            </UiButton>
            <UiButton variant="outline" @click="onCancel">
              {{ t('settings.link.cancel') }}
            </UiButton>
          </div>
        </li>
      </SettingsGroup>
    </template>

    <template v-else-if="phase === 'confirm'">
      <SettingsGroup
        radio
        :label="t('settings.link.confirmTitle', { name: newDeviceName })"
        :model-value="asMain ? 'main' : 'linked'"
        @update:model-value="asMain = $event === 'main'"
      >
        <SettingsOptionRow
          type="radio"
          value="linked"
          :title="t('settings.link.roleLinked')"
          :description="t('settings.link.roleLinkedDescription')"
          data-testid="link-role-linked"
        />
        <SettingsOptionRow
          type="radio"
          value="main"
          :title="t('settings.link.roleMain')"
          :description="t('settings.link.roleMainDescription')"
          data-testid="link-role-main"
        />
      </SettingsGroup>
      <p class="px-1 text-sm text-destructive" role="note">
        {{ t('settings.link.totalLossWarning') }}
      </p>
      <div class="flex gap-2">
        <UiButton :loading="busy" data-testid="link-confirm" @click="onConfirm">
          {{ t('settings.link.confirm') }}
        </UiButton>
        <UiButton
          variant="outline"
          :disabled="busy"
          data-testid="link-reject"
          @click="onReject"
        >
          {{ t('settings.link.reject') }}
        </UiButton>
      </div>
    </template>

    <div
      v-else
      class="flex flex-col items-center gap-3 py-8 text-center"
      role="status"
      :data-phase="phase"
    >
      <template v-if="phase === 'sending'">
        <LinkTransfer
          :progress="progress"
          :remote-id="remoteId"
          :label="t('settings.link.sending', { name: newDeviceName })"
        />
      </template>
      <UiButton
        v-else
        variant="outline"
        data-testid="link-again"
        @click="onAgain"
      >
        {{
          phase === 'done'
            ? t('settings.link.another')
            : t('settings.link.again')
        }}
      </UiButton>
    </div>
  </section>
</template>
