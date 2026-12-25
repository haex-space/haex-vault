<script setup lang="ts">
/**
 * The transfer bar (spec 044 FR-019, FR-021): every running or failed transfer with its progress,
 * pause, cancel, and for a failed one "try again"; the reason shows as a toast. A copy whose source
 * device is out of reach says whom it waits for and goes on by itself (spec 125 FR-012). A name conflict,
 * or files about to leave an encrypted folder (spec 048 FR-019), opens its question in the tab
 * that started the transfer; any other tab offers a button for it. With `ownOnly` it shows only the
 * transfers its own tab started (a conversation, spec 125 R9).
 */
import { toast } from 'vue-sonner'
import type { TransferAnswer } from '@bindings/TransferAnswer'
import type { TransferView } from '~/stores/filesTransfers'
import { formatFileSize } from '~/lib/passwords/format'

const props = defineProps<{ tabId: string; ownOnly?: boolean }>()

const { t } = useI18n()
const { errString } = useErrorString()
const store = useFilesTransfersStore()

const transfers = computed(() =>
  props.ownOnly
    ? store.transfers.filter((transfer) => transfer.tabId === props.tabId)
    : store.transfers,
)

/** A conflict the user asked to answer here, though another tab started the transfer. */
const answering = ref<number | null>(null)

function waits(transfer: TransferView): boolean {
  return transfer.conflict !== null || transfer.leaving !== null
}

const asking = computed(() =>
  transfers.value.find(
    (transfer) =>
      waits(transfer) &&
      (transfer.tabId === props.tabId || transfer.key === answering.value),
  ),
)

function label(transfer: TransferView): string {
  return t(`files.transfer.${transfer.op}`)
}

function icon(transfer: TransferView): string {
  if (transfer.state === 'failed') return 'lucide:circle-alert'
  if (transfer.state === 'waiting') return 'lucide:hourglass'
  return transfer.state === 'paused' ? 'lucide:pause' : 'lucide:loader'
}

function pauseLabel(transfer: TransferView): string {
  return t(
    transfer.state === 'paused'
      ? 'files.transfer.resume'
      : 'files.transfer.pause',
  )
}

function share(transfer: TransferView): number {
  const progress = transfer.progress
  if (!progress) return 0
  if (progress.bytesTotal > 0) return progress.bytesDone / progress.bytesTotal
  return progress.itemsTotal > 0 ? progress.itemsDone / progress.itemsTotal : 0
}

function detail(transfer: TransferView): string {
  const progress = transfer.progress
  const items = progress && `${progress.itemsDone} / ${progress.itemsTotal}`
  const text =
    progress && progress.bytesTotal > 0
      ? `${items} · ${formatFileSize(progress.bytesDone)} / ${formatFileSize(progress.bytesTotal)}`
      : items
  const notes = [
    transfer.state === 'paused' && t('files.transfer.paused'),
    transfer.state === 'waiting' &&
      (transfer.waitsFor
        ? t('files.transfer.waiting', { device: transfer.waitsFor })
        : t('files.transfer.waitingUnnamed')),
    transfer.restarted && t('files.transfer.restarted'),
    text,
  ]
  return notes.filter(Boolean).join(' · ')
}

function failure(transfer: TransferView): string {
  const code = transfer.error?.code
  // Only the source can have changed: a taken name on this device asks.
  if (code === 'conflict' && transfer.remote)
    return t('files.transfer.sourceChanged')
  return code ? t(`files.error.${code}`) : (transfer.error?.message ?? '')
}

// A failed transfer shows its reason as a toast once; its row keeps "try again" and cancel.
watch(
  () => transfers.value.map((transfer) => transfer.error),
  () => {
    for (const transfer of transfers.value) {
      const error = transfer.error ? toRaw(transfer.error) : null
      if (transfer.state !== 'failed' || !error || toasted.has(error)) continue
      toasted.add(error)
      toast.error(failure(transfer))
    }
  },
  { immediate: true },
)

async function run(work: () => Promise<void>) {
  try {
    await work()
  } catch (cause) {
    toast.error(errString(cause))
  }
}

function answer(choice: TransferAnswer, forAll: boolean) {
  const transfer = asking.value
  if (!transfer) return
  answering.value = null
  void run(() => store.answerAsync(transfer.key, choice, forAll))
}

function cancelAsking() {
  const transfer = asking.value
  answering.value = null
  if (transfer) void run(() => store.cancelAsync(transfer.key))
}
</script>

<script lang="ts">
/** The failures already shown as a toast, shared by the bars of all tabs (each failure is a new object). */
const toasted = new WeakSet<object>()
</script>

<template>
  <div
    v-if="transfers.length"
    class="flex shrink-0 flex-col gap-1 border-t bg-background px-3 py-2"
    data-testid="files-transfers"
  >
    <div
      v-for="transfer in transfers"
      :key="transfer.key"
      class="flex items-center gap-3 text-sm"
      :data-testid="`files-transfer-${transfer.state}`"
    >
      <Icon
        :name="icon(transfer)"
        class="size-4 shrink-0"
        :class="
          transfer.state === 'failed'
            ? 'text-destructive'
            : transfer.state === 'running'
              ? 'animate-spin text-muted-foreground'
              : 'text-muted-foreground'
        "
      />
      <div class="flex min-w-0 flex-1 flex-col gap-1">
        <div class="flex min-w-0 items-baseline gap-2">
          <span class="shrink-0 font-medium">{{ label(transfer) }}</span>
          <span
            v-if="transfer.state !== 'failed'"
            class="truncate text-xs text-muted-foreground"
            >{{ detail(transfer) }}</span
          >
        </div>
        <div
          v-if="transfer.state !== 'failed'"
          class="h-1 overflow-hidden rounded bg-muted"
        >
          <div
            class="h-full bg-primary transition-[width]"
            :style="{ width: `${Math.round(share(transfer) * 100)}%` }"
          />
        </div>
      </div>
      <UiButton
        v-if="waits(transfer) && transfer.tabId !== tabId"
        size="sm"
        variant="outline"
        @click="answering = transfer.key"
      >
        {{ t('files.conflict.answer') }}
      </UiButton>
      <UiButton
        v-if="transfer.state === 'failed'"
        size="sm"
        variant="outline"
        data-testid="files-transfer-retry"
        @click="run(() => store.retryAsync(transfer.key))"
      >
        {{ t('files.transfer.retry') }}
      </UiButton>
      <UiButtonIcon
        v-if="
          (transfer.state === 'running' || transfer.state === 'paused') &&
          transfer.op !== 'delete'
        "
        :label="pauseLabel(transfer)"
        data-testid="files-transfer-pause"
        @click="
          run(() =>
            store.pauseAsync(transfer.key, transfer.state === 'running'),
          )
        "
        ><Icon
          :name="transfer.state === 'paused' ? 'lucide:play' : 'lucide:pause'"
          class="size-4"
      /></UiButtonIcon>
      <UiButtonClose
        :label="t('files.transfer.cancel')"
        data-testid="files-transfer-cancel"
        @click="run(() => store.cancelAsync(transfer.key))"
      />
    </div>
    <FilesConflictDialog
      :open="!!asking"
      :name="asking?.conflict ?? ''"
      :leaving="asking?.leaving ?? null"
      @answer="answer"
      @cancel="cancelAsking"
    />
  </div>
</template>
