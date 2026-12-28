// Part of `pnpm check:settings`: removing and downloading models, picking colours and changing the
// passphrase keep to what the user asked for, also while earlier requests are still running.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { setImmediate } from 'node:timers/promises'
import * as vue from 'vue'

import { deferred } from './lib/deferred.ts'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

const toast = { toast: { error: () => {}, success: () => {} } }

test('a model is removed only after the confirmation', async () => {
  const deleted: unknown[] = []
  const view = loadScriptSetup<{
    confirmingDelete: vue.Ref<{ id: string } | null>
    deleteConfirmed: () => void
  }>(
    'src/components/settings/InstalledModels.vue',
    ['confirmingDelete', 'deleteConfirmed'],
    {
      useActionOrThrow: (id) => async (input: unknown) => {
        if (id === 'settings.models.delete') deleted.push(input)
      },
      useAction: () => async () => {},
      useModelDownloadsStore: () => ({}),
      useModelsStore: () => ({
        installedModels: vue.ref([]),
        activeLocalModelId: vue.ref(null),
        refreshInstalledAndCatalog: async () => {},
        refreshActiveLocalModel: async () => {},
      }),
      imports: {
        'vue-sonner': toast,
        '~/lib/models/format': { humanBytes: String },
      },
      autoImports: { storeToRefs: (store: unknown) => store },
    },
  )

  view.confirmingDelete.value = { id: 'a' }
  assert.deepEqual(deleted, [])
  view.deleteConfirmed()
  await setImmediate()
  assert.deepEqual(deleted, [{ modelId: 'a' }])
  assert.equal(view.confirmingDelete.value, null)
})

test('each catalog download keeps its own Cancel button', async () => {
  const downloads = new Map<string, ReturnType<typeof deferred<undefined>>>()
  const view = loadScriptSetup<{
    busyModelIds: vue.Ref<Set<string>>
    downloadAsync: (entry: { id: string }) => Promise<void>
  }>(
    'src/components/settings/DownloadModels.vue',
    ['busyModelIds', 'downloadAsync'],
    {
      useActionOrThrow: () => (input: { entryId: string }) => {
        const running = deferred<undefined>()
        downloads.set(input.entryId, running)
        return running.promise
      },
      useModelDownloadsStore: () => ({ clearDownload: () => {} }),
      useModelsStore: () => ({
        installedModels: vue.ref([]),
        catalogEntries: vue.ref([]),
        refreshInstalledAndCatalog: async () => {},
      }),
      imports: { 'vue-sonner': toast },
      autoImports: { storeToRefs: (store: unknown) => store },
    },
  )

  const first = view.downloadAsync({ id: 'a' })
  void view.downloadAsync({ id: 'b' })
  assert.deepEqual([...view.busyModelIds.value], ['a', 'b'])
  downloads.get('a')!.resolve(undefined)
  await first
  assert.deepEqual([...view.busyModelIds.value], ['b'])
})

test('the preview of an earlier file selection does not replace the later one', async () => {
  const previews = new Map<string, ReturnType<typeof deferred<unknown>>>()
  const view = loadScriptSetup<{
    preview: vue.Ref<{ name: string } | null>
    loadingPreview: vue.Ref<boolean>
    selectFileAsync: (file: { filename: string }) => Promise<void>
  }>(
    'src/components/models/HuggingFaceFilePicker.vue',
    ['preview', 'loadingPreview', 'selectFileAsync'],
    {
      useTabRouter: () => ({ route: { params: {}, query: {} } }),
      useActionOrThrow: () => async () => {},
      useModelDownloadsStore: () => ({}),
      imports: {
        'vue-sonner': toast,
        '~/lib/models/format': { humanBytes: String },
      },
      autoImports: {
        useFieldLabels: () => ({}),
        useHuggingFace: () => ({
          previewInstallAsync: (args: { filename: string }) => {
            const running = deferred<unknown>()
            previews.set(args.filename, running)
            return running.promise
          },
        }),
      },
      useFieldLabels: () => ({}),
    },
  )

  const first = view.selectFileAsync({ filename: 'a' })
  const second = view.selectFileAsync({ filename: 'b' })
  previews.get('b')!.resolve({ name: 'b' })
  await second
  previews.get('a')!.resolve({ name: 'a' })
  await first
  assert.equal(view.preview.value?.name, 'b')
  assert.equal(view.loadingPreview.value, false)
})

test('a colour picked while the previous one is being written is written too', async () => {
  const writes: unknown[] = []
  const row = loadScriptSetup<{
    selectAsync: (next: unknown) => Promise<void>
  }>('src/components/settings/AppearanceColorRow.vue', ['selectAsync'], {
    props: { control: 'primary' },
    useErrorString: () => ({ errString: String }),
    useActionOrThrow: () => (patch: unknown) => {
      writes.push(patch)
      return new Promise(() => {})
    },
    autoImports: { useAppearance: () => ({}) },
  })

  void row.selectAsync({ custom: '#111111' })
  void row.selectAsync({ custom: '#222222' })
  assert.deepEqual(writes, [
    { primary: { custom: '#111111' } },
    { primary: { custom: '#222222' } },
  ])
})

test('each wrong passphrase input is explained under its own field', () => {
  const view = loadScriptSetup<{
    current: vue.Ref<string>
    next: vue.Ref<string>
    repeat: vue.Ref<string>
    nextError: vue.Ref<string | undefined>
    repeatError: vue.Ref<string | undefined>
  }>(
    'src/components/settings/PasswordChangeView.vue',
    ['current', 'next', 'repeat', 'nextError', 'repeatError'],
    {
      useErrorString: () => ({ errString: String }),
      useFieldLabels: () => ({}),
      useInstance: () => ({}),
      imports: { 'vue-sonner': toast },
    },
  )

  view.current.value = 'current passphrase'
  view.next.value = 'short'
  view.repeat.value = 'other'
  assert.equal(view.nextError.value, 'settings.password.tooShort')
  assert.equal(view.repeatError.value, 'settings.password.mismatch')
})
