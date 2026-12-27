import { computed, ref } from 'vue'
import { defineStore } from 'pinia'
import type { FilesError } from '@bindings/FilesError'
import type { InterruptedCopy } from '@bindings/InterruptedCopy'
import type { SourceRef } from '@bindings/SourceRef'
import type { TransferAnswer } from '@bindings/TransferAnswer'
import type { TransferEvent } from '@bindings/TransferEvent'
import type { TransferOp } from '@bindings/TransferOp'
import type { TransferProgress } from '@bindings/TransferProgress'
import type { TransferTarget } from '@bindings/TransferTarget'
import type { FilesClipboard } from '~/lib/files/clipboard'
import { deviceNameOf, isRemoteStorage } from '~/lib/files/registry'
import { asFilesError } from '~/composables/useFiles'

/** A transfer as the transfer bar shows it (FR-019). */
export type TransferView = {
  /** Known before the command answers: its events may come first (they are bound to this view). */
  key: number
  id: string | null
  op: TransferOp
  /** The tab that started it; its file browser asks about conflicts. */
  tabId: string
  progress: TransferProgress | null
  /** A name at the target the transfer waits on. */
  conflict: string | null
  /** How many files leave an encrypted folder for an ordinary one; the transfer waits for the
   * answer before it starts (spec 048 FR-019). */
  leaving: number | null
  /** `waiting`: the device it copies from is out of reach; it goes on by itself (spec 125 FR-012). */
  state: 'running' | 'waiting' | 'paused' | 'failed'
  /** The storage id of the other device or share it reads from; `null` for any other source. */
  remote: string | null
  /** Whether that device is out of reach, also while the transfer is paused. */
  away: boolean
  /** Whose device it waits for, once known. */
  waitsFor: string | null
  /** The source did not allow to go on after a break, so the file started again from zero. */
  restarted: boolean
  error: FilesError | null
}

/**
 * haex-vault's clipboard of files and the running transfers (spec 044 FR-018, FR-019, T050). All file
 * browser tabs share them (one webview); a transfer runs on in Rust when its tab closes, and the
 * vault's close ends it (FR-026). Neither is restored with the session, but a copy from another device
 * is listed as interrupted (spec 125 US4).
 */
export const useFilesTransfersStore = defineStore('filesTransfers', () => {
  const clipboard = ref<FilesClipboard | null>(null)
  const transfers = ref<TransferView[]>([])
  /** Copies an earlier session left in the middle (spec 125 FR-016). */
  const interrupted = ref<InterruptedCopy[]>([])
  /** The interrupted copies the user just continues or discards: one action at a time for each. */
  const settling = ref<string[]>([])
  /** How many continued copies are through: the open folders load again, as not all are watched. */
  const continued = ref(0)
  const running = computed(() => transfers.value.length > 0)
  let nextKey = 0
  /** The interrupted copies are asked for once: a session only makes new ones when it ends, or
   * when partial data cannot be deleted. */
  let listed = false
  /** The newest question for them, and the copies that went from the list since it was asked. */
  let asked = 0
  let gone = new Set<string>()
  /** Resolves a view's id once the command answered. */
  const ids = new Map<number, Promise<string | null>>()

  const files = useFiles()

  function view(key: number) {
    return transfers.value.find((transfer) => transfer.key === key)
  }

  function drop(key: number) {
    transfers.value = transfers.value.filter((transfer) => transfer.key !== key)
    ids.delete(key)
  }

  function onEvent(key: number, event: TransferEvent, onDone?: () => void) {
    const transfer = view(key)
    if (!transfer) return
    switch (event.kind) {
      case 'progress':
        transfer.progress = event.progress
        break
      case 'conflict':
        if ('leavesEncryption' in event)
          transfer.leaving = event.leavesEncryption.count
        else transfer.conflict = event.name
        break
      case 'paused':
        // A failure that came first stays: the transfer is not running any more.
        if (transfer.state !== 'failed')
          transfer.state = event.paused
            ? 'paused'
            : transfer.away
              ? 'waiting'
              : 'running'
        break
      case 'waiting':
        transfer.away = event.waiting
        if (event.waiting) void nameDeviceAsync(key)
        if (event.waiting && transfer.state === 'running')
          transfer.state = 'waiting'
        else if (!event.waiting && transfer.state === 'waiting')
          transfer.state = 'running'
        break
      case 'restarted':
        transfer.restarted = true
        break
      case 'done':
        drop(key)
        onDone?.()
        break
      case 'cancelled':
        drop(key)
        break
      case 'failed':
        transfer.state = 'failed'
        transfer.conflict = null
        transfer.leaving = null
        transfer.error = event.error
        break
    }
  }

  /** Names the device a transfer waits for; without an answer the bar speaks of "the other device". */
  async function nameDeviceAsync(key: number): Promise<void> {
    const remote = view(key)?.remote
    if (!remote) return
    const sources = await files.sourcesAsync().catch(() => null)
    const transfer = view(key)
    if (sources && transfer) transfer.waitsFor = deviceNameOf(sources, remote)
  }

  /** Shows a transfer from its start on; `begin` invokes the command with the view's events. */
  async function track(
    op: TransferOp,
    tabId: string,
    begin: (onEvent: (event: TransferEvent) => void) => Promise<string>,
    onDone?: () => void,
    from?: SourceRef,
  ): Promise<void> {
    const key = nextKey++
    const remote =
      from?.kind === 'storage' && isRemoteStorage(from.storageId)
        ? from.storageId
        : null
    transfers.value.push({
      key,
      id: null,
      op,
      tabId,
      progress: null,
      conflict: null,
      leaving: null,
      state: 'running',
      remote,
      away: false,
      waitsFor: null,
      restarted: false,
      error: null,
    })
    const started = begin((event) => {
      onEvent(key, event, onDone)
      const ended = event.kind === 'cancelled' || event.kind === 'failed'
      // Cancelled: now its worker has ended. The panel asks again if this fails.
      if (remote && ended && !view(key)) relistAsync().catch(() => {})
    })
    ids.set(
      key,
      started.catch(() => null),
    )
    try {
      const id = await started
      const transfer = view(key)
      if (transfer) transfer.id = id
    } catch (error) {
      drop(key)
      throw error
    }
  }

  /**
   * Starts a transfer; refusals before the start (`intoItself`, `noSpace`, …) reject, so the
   * caller shows them. `onDone` runs once it finished.
   */
  function startAsync(
    op: TransferOp,
    from: SourceRef,
    paths: string[],
    to: TransferTarget | null,
    tabId: string,
    onDone?: () => void,
  ): Promise<void> {
    return track(
      op,
      tabId,
      (onEvent) => files.transferStartAsync(op, from, paths, to, onEvent),
      onDone,
      // Only a copy into a folder of this device waits.
      to?.source.kind === 'device' ? from : undefined,
    )
  }

  /** Copies paths dropped from the system into a folder (FR-024). */
  function importAsync(
    paths: string[],
    to: TransferTarget,
    tabId: string,
  ): Promise<void> {
    return track('copy', tabId, (onEvent) =>
      files.importDroppedAsync(paths, to, onEvent),
    )
  }

  async function answerAsync(
    key: number,
    choice: TransferAnswer,
    forAll: boolean,
  ): Promise<void> {
    const transfer = view(key)
    if (transfer) {
      transfer.conflict = null
      transfer.leaving = null
    }
    const id = await ids.get(key)
    if (id) await files.transferAnswerAsync(id, choice, forAll)
  }

  /** Cancels a running transfer, or dismisses a failed one. */
  async function cancelAsync(key: number): Promise<void> {
    const id = await ids.get(key)
    const transfer = view(key)
    // Partial data that could not be deleted makes the copy an interrupted one again.
    // A running one tells its end later.
    const mayStay = transfer?.state === 'failed' && transfer.remote !== null
    drop(key)
    if (id) await files.transferCancelAsync(id)
    if (mayStay) await relistAsync()
  }

  /** Holds a running transfer, or lets a paused one go on (the event moves the state). */
  async function pauseAsync(key: number, paused: boolean): Promise<void> {
    const id = await ids.get(key)
    if (id) await files.transferPauseAsync(id, paused)
  }

  async function retryAsync(key: number): Promise<void> {
    const transfer = view(key)
    const id = await ids.get(key)
    if (!transfer || !id) return
    transfer.state = 'running'
    transfer.error = null
    transfer.progress = null
    transfer.away = false
    transfer.restarted = false
    try {
      await files.transferRetryAsync(id)
    } catch (error) {
      // Not started again: the bar shows why, and the transfer can only be dismissed.
      transfer.state = 'failed'
      transfer.error = asFilesError(error) ?? {
        code: 'unsupported',
        message: String(error),
      }
    }
  }

  /** Lists what an earlier session left in the middle; a failure is asked again the next time. */
  async function loadInterruptedAsync(): Promise<void> {
    if (listed) return
    listed = true
    const question = ++asked
    gone = new Set()
    try {
      const copies = await files.interruptedAsync()
      // The answer can be older than what was continued or discarded meanwhile.
      if (question === asked)
        interrupted.value = copies.filter(({ id }) => !gone.has(id))
    } catch (error) {
      if (question === asked) listed = false
      throw error
    }
  }

  /** Lists them again, after a copy of this session may have left partial data behind. */
  function relistAsync(): Promise<void> {
    listed = false
    return loadInterruptedAsync()
  }

  /** Runs `act` on an interrupted copy, unless another action on it is still under way. */
  async function settle(
    { id }: InterruptedCopy,
    act: () => Promise<void>,
  ): Promise<void> {
    if (settling.value.includes(id)) return
    settling.value.push(id)
    try {
      await act()
    } finally {
      settling.value = settling.value.filter((other) => other !== id)
    }
  }

  /** Goes on with an interrupted copy as a transfer of `tabId`; a refusal rejects and it stays. */
  function continueAsync(copy: InterruptedCopy, tabId: string): Promise<void> {
    return settle(copy, async () => {
      await track(
        'copy',
        tabId,
        (onEvent) => files.interruptedContinueAsync(copy.id, onEvent),
        () => (continued.value += 1),
        { kind: 'storage', storageId: copy.sourceId },
      )
      forget(copy)
    })
  }

  /** Deletes the partial data of an interrupted copy and forgets it. */
  function discardAsync(copy: InterruptedCopy): Promise<void> {
    return settle(copy, async () => {
      await files.interruptedDiscardAsync(copy.id)
      forget(copy)
    })
  }

  function forget(copy: InterruptedCopy) {
    gone.add(copy.id)
    interrupted.value = interrupted.value.filter(({ id }) => id !== copy.id)
  }

  return {
    clipboard,
    transfers,
    interrupted,
    settling,
    continued,
    running,
    startAsync,
    importAsync,
    answerAsync,
    cancelAsync,
    pauseAsync,
    retryAsync,
    loadInterruptedAsync,
    continueAsync,
    discardAsync,
  }
})
