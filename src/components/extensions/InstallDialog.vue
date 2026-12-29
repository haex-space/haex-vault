<script setup lang="ts">
/**
 * Installing an extension from a `.xt` file (spec 017, US1, T048, contracts/permissions.md
 * §Installation): Rust reads and checks the file and shows what it is; every declared permission
 * is listed with a checkbox (on by default; off means "ask when needed"). The extension and its
 * permissions hold in the whole vault, a shell permission only on this device; the dialog says so.
 * An update lists only the new permissions and warns before a downgrade; a bundle of a version the
 * vault already holds with other content replaces it only after a confirmation. Nothing is written
 * before "Installieren". What the backend asks for is shown, and an update that asks for more needs
 * a confirmation (spec 129). A bundle or project haex-vault refuses says why in a toast, and the dialog
 * closes.
 *
 * The permissions are grouped by kind, each group an accordion that starts closed (spec 017 FR-067);
 * a group with a wildcard carries a warning triangle in its header.
 *
 * Tools the extension offers to the agent (spec 018) are a group of their own, by title and effect;
 * ticked, the effect decides when a call needs an approval, unticked every call needs one.
 *
 * With `dev` the same dialog loads a project folder in developer mode (US12, FR-064): unsigned,
 * from its development server, every permission for this device only.
 *
 * With `source` of the kind `marketplace` the bundle is not chosen in a dialog: the host has
 * already downloaded and checked it (spec 069) and keeps it under `source.id`. The preview names
 * the marketplace; closing without installing drops the downloaded bundle.
 *
 * With `source` of the kind `selfTest` the bundle is the test extension the app carries (spec 111
 * T050): checked and confirmed like any other.
 */
import { invoke } from '@tauri-apps/api/core'
import { open as openFile } from '@tauri-apps/plugin-dialog'
import { toast } from 'vue-sonner'
import type { DeclaredPermissionView } from '@bindings/DeclaredPermissionView'
import type { InstallPreview } from '@bindings/InstallPreview'
import type { PermissionChoice } from '@bindings/PermissionChoice'
import type { RunningChoice } from '@bindings/RunningChoice'
import {
  effectLabelKey,
  splitAgentTools,
  toolTitle,
} from '~/lib/extensions/agentTools'
import { groupPermissions } from '~/lib/extensions/permissionGroups'

/** A bundle the host downloaded from a marketplace (`marketplace_download`). */
interface MarketplaceSource {
  kind: 'marketplace'
  /** `PendingBundleRef.id`. */
  id: string
  /** The publisher key the marketplace lists for the entry, to compare with the bundle's own. */
  publisherFingerprint?: string
}

/** The test extension of the self-test, embedded in the app. */
interface SelfTestSource {
  kind: 'selfTest'
}

const open = defineModel<boolean>('open', { required: true })
const props = defineProps<{
  dev?: boolean
  source?: MarketplaceSource | SelfTestSource
}>()
const { t, locale } = useI18n()
const { errString } = useErrorString()
const { pickOneAsync } = usePickedFile()

const path = ref<string | null>(null)
const preview = ref<InstallPreview | null>(null)
const choices = ref<Record<string, { granted: boolean }>>({})
const confirmed = ref(false)
const change = useRunningChange()
const busy = ref(false)
const marketplace = computed(() =>
  props.source?.kind === 'marketplace' ? props.source : undefined,
)

const key = (p: DeclaredPermissionView) => `${p.kind}|${p.action}|${p.target}`
const grantedCount = (rows: readonly DeclaredPermissionView[]) =>
  rows.filter((p) => choices.value[key(p)]?.granted).length

/** On an update only the permissions it adds are put before the user. */
const shown = computed(
  () =>
    preview.value?.existing?.newPermissions ?? preview.value?.declared ?? [],
)
const groups = computed(() => splitAgentTools(shown.value, locale.value))
/** The other permissions by kind, each an accordion (spec 017 FR-067). */
const kindGroups = computed(() => groupPermissions(groups.value.others))
/** A preview that can be confirmed: a valid bundle, or any project haex-vault could read. */
const usable = computed(
  () => preview.value !== null && (props.dev || preview.value.signatureValid),
)
/** The bundle is signed with another key than the marketplace lists for the entry (US2-3). */
const publisherDiffers = computed(
  () =>
    marketplace.value?.publisherFingerprint !== undefined &&
    preview.value?.publisherFingerprint !== undefined &&
    marketplace.value.publisherFingerprint !==
      preview.value.publisherFingerprint,
)
/** A downgrade, a replacement of the same version or a larger backend request: the user confirms. */
const needsConfirmation = computed(
  () =>
    !props.dev &&
    (preview.value?.existing?.isDowngrade === true ||
      preview.value?.replacesSameVersion === true ||
      preview.value?.backend?.raises === true),
)
const blocked = computed(
  () => !usable.value || (needsConfirmation.value && !confirmed.value),
)

function reset() {
  path.value = null
  preview.value = null
  choices.value = {}
  confirmed.value = false
}

/** The source the host reads the bytes from: the chosen file, the downloaded or the embedded bundle. */
function bundleSource(selected: string) {
  if (marketplace.value)
    return { kind: 'marketplace', id: marketplace.value.id }
  if (props.source?.kind === 'selfTest') return { kind: 'selfTest' }
  return { kind: 'file', file: selected }
}

async function chooseAsync() {
  reset()
  // A project folder (development mode, desktop only), a bundle file chosen in the dialog
  // (spec 043: a path or an address, passed on unchanged), or the bundle the host holds.
  const selected = props.source
    ? (marketplace.value?.id ?? props.source.kind)
    : props.dev
      ? await openFile({ multiple: false, directory: true })
      : await pickOneAsync([
          { name: t('extensions.install.fileType'), extensions: ['xt'] },
        ])
  if (typeof selected !== 'string') {
    open.value = false
    return
  }
  busy.value = true
  try {
    path.value = selected
    preview.value = props.dev
      ? await invoke<InstallPreview>('extension_dev_load', {
          projectPath: selected,
        })
      : await invoke<InstallPreview>('extension_install_preview', {
          source: bundleSource(selected),
        })
    for (const permission of shown.value)
      choices.value[key(permission)] = { granted: true }
    // A refused bundle or project: why is a toast, and there is nothing left to decide here.
    if (!usable.value) {
      const refusal = preview.value?.error
      toast.error(
        t(`extensions.install.errors.${refusal?.kind}`),
        refusal?.path ? { description: refusal.path } : undefined,
      )
      open.value = false
    }
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}

async function installAsync() {
  if (!path.value || blocked.value) return
  busy.value = true
  try {
    const accepted: PermissionChoice[] = shown.value.map((p) => ({
      kind: p.kind,
      action: p.action,
      target: p.target,
      granted: choices.value[key(p)]?.granted ?? false,
    }))
    if (props.dev)
      await invoke('extension_dev_confirm', {
        projectPath: path.value,
        accepted,
      })
    else {
      const source = bundleSource(path.value)
      const install = (running?: RunningChoice, changeId?: string) =>
        invoke('extension_install', {
          args: {
            source,
            accepted,
            confirmed: confirmed.value,
            running,
            changeId,
          },
        })
      const id = preview.value?.extensionId
      // An update replaces a running version: ask when its backend still runs a call (spec 110).
      if (id && preview.value?.existing) {
        const result = await change.runAsync(
          id,
          preview.value.displayName ?? preview.value.name ?? id,
          install,
        )
        if (!result.done) return
      } else await install()
    }
    open.value = false
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}

watch(open, (isOpen) => {
  if (isOpen) void chooseAsync()
  else reset()
})
</script>

<template>
  <UiDrawerModal
    v-model:open="open"
    :title="dev ? t('extensions.dev.loadTitle') : t('extensions.install.title')"
  >
    <template #content>
      <div class="flex flex-col gap-4" data-testid="extensions-install-dialog">
        <p v-if="busy && !preview" class="text-sm text-muted-foreground">
          {{ t('extensions.install.checking') }}
        </p>

        <template v-if="preview && usable">
          <p v-if="dev" class="rounded-xl bg-warning/15 px-4 py-3 text-sm">
            {{ t('extensions.dev.loadHint') }}
          </p>
          <div class="flex flex-col gap-1">
            <h3 class="text-base font-semibold">
              {{ preview.displayName ?? preview.name }}
              <span class="font-normal text-muted-foreground">{{
                preview.version
              }}</span>
            </h3>
            <p v-if="preview.description" class="text-sm">
              {{ preview.description }}
            </p>
            <p class="text-xs text-muted-foreground">
              {{
                t('extensions.install.publisher', {
                  author: preview.author ?? '—',
                  fingerprint: preview.publisherFingerprint,
                })
              }}
            </p>
            <p
              v-if="preview.origin"
              class="text-xs text-muted-foreground"
              data-testid="extensions-install-origin"
            >
              {{
                t('extensions.install.fromMarketplace', {
                  name: preview.origin.sourceName,
                })
              }}
            </p>
            <p v-if="!dev" class="text-xs text-muted-foreground">
              {{ t('extensions.install.vaultWide') }}
            </p>
          </div>

          <p
            v-if="publisherDiffers"
            class="rounded-xl bg-warning/15 px-4 py-3 text-sm"
            data-testid="extensions-install-publisher-differs"
          >
            {{
              t('extensions.install.publisherDiffers', {
                bundle: preview.publisherFingerprint,
                listed: marketplace?.publisherFingerprint,
              })
            }}
          </p>

          <p
            v-if="preview.sameNameOtherPublisher"
            class="rounded-xl bg-muted px-4 py-3 text-sm"
          >
            {{ t('extensions.install.sameNameOtherPublisher') }}
          </p>

          <div
            v-if="preview.existing"
            class="rounded-xl bg-muted px-4 py-3 text-sm"
          >
            <p>
              {{
                t('extensions.install.update', {
                  from: preview.existing.version,
                  to: preview.version,
                })
              }}
            </p>
            <label
              v-if="preview.existing.isDowngrade"
              class="mt-2 flex items-center gap-2 text-destructive"
            >
              <ShadcnCheckbox v-model="confirmed" />
              {{ t('extensions.install.confirmDowngrade') }}
            </label>
          </div>

          <div
            v-if="preview.replacesSameVersion && !dev"
            class="rounded-xl bg-muted px-4 py-3 text-sm"
          >
            <p>
              {{
                t('extensions.install.replaceSameVersion', {
                  version: preview.version,
                })
              }}
            </p>
            <label
              v-if="!preview.existing?.isDowngrade"
              class="mt-2 flex items-center gap-2 text-destructive"
            >
              <ShadcnCheckbox v-model="confirmed" />
              {{ t('extensions.install.confirmReplace') }}
            </label>
          </div>

          <ExtensionsBackendResources
            v-if="preview.backend"
            v-model:confirmed="confirmed"
            :request="preview.backend"
            :ask="
              preview.backend.raises &&
              !preview.existing?.isDowngrade &&
              !preview.replacesSameVersion
            "
          />

          <section
            v-if="kindGroups.length > 0 || groups.tools.length > 0"
            class="flex flex-col gap-2"
          >
            <h2 class="px-1 text-sm font-semibold">
              {{ t('extensions.install.permissions') }}
            </h2>
            <ExtensionsPermissionGroup
              v-for="group in kindGroups"
              :key="group.kind"
              :label="
                t(`extensions.permissions.kinds.${group.kind}`, group.kind)
              "
              :granted="grantedCount(group.rows)"
              :total="group.rows.length"
              :warn="group.warn"
            >
              <li
                v-for="permission in group.rows"
                :key="key(permission)"
                class="flex flex-col gap-2 px-4 py-3"
              >
                <label class="flex items-start gap-3">
                  <ShadcnCheckbox
                    v-model="choices[key(permission)]!.granted"
                    class="mt-0.5"
                  />
                  <ExtensionsPermissionSummary
                    hide-kind
                    :kind="permission.kind"
                    :action="permission.action"
                    :target="permission.target"
                    :address-class="permission.addressClass"
                    :all-ports="permission.allPorts"
                  />
                </label>
                <p
                  v-if="permission.deviceScoped && !dev"
                  class="pl-7 text-xs text-muted-foreground"
                >
                  {{ t('extensions.install.deviceOnly') }}
                </p>
              </li>
            </ExtensionsPermissionGroup>

            <template v-if="groups.tools.length > 0">
              <ExtensionsPermissionGroup
                :label="t('extensions.install.agentTools.title')"
                :granted="grantedCount(groups.tools)"
                :total="groups.tools.length"
                data-testid="extensions-install-agent-tools"
              >
                <li
                  v-for="tool in groups.tools"
                  :key="key(tool)"
                  class="px-4 py-3"
                >
                  <label class="flex items-start gap-3">
                    <ShadcnCheckbox
                      v-model="choices[key(tool)]!.granted"
                      class="mt-0.5"
                    />
                    <span class="flex flex-col">
                      <span class="text-sm">
                        {{ toolTitle(tool, locale) }} ({{ tool.target }})
                      </span>
                      <span
                        v-if="tool.supported === false"
                        class="text-xs text-muted-foreground"
                      >
                        {{ t('extensions.install.agentTools.unavailable') }}
                      </span>
                      <span class="text-xs text-muted-foreground">{{
                        t(effectLabelKey(tool.action))
                      }}</span>
                    </span>
                  </label>
                </li>
              </ExtensionsPermissionGroup>
              <p class="px-1 text-xs text-muted-foreground">
                {{ t('extensions.install.agentTools.hint') }}
              </p>
            </template>
          </section>

          <p
            v-if="preview.openers.includes('mail.compose')"
            class="text-xs text-muted-foreground"
            data-testid="extensions-install-opens-mail"
          >
            {{ t('extensions.install.openers.mailCompose') }}
          </p>

          <p
            v-if="preview.unsupportedCategories.length > 0"
            class="text-xs text-muted-foreground"
          >
            {{
              t('extensions.install.unsupported', {
                categories: preview.unsupportedCategories.join(', '),
              })
            }}
          </p>
        </template>

        <div class="flex justify-end gap-2">
          <UiButton
            variant="outline"
            data-testid="extensions-install-cancel"
            @click="open = false"
          >
            {{ t('extensions.install.cancel') }}
          </UiButton>
          <UiButton
            v-if="usable"
            :disabled="busy || blocked"
            data-testid="extensions-install-confirm"
            @click="installAsync"
          >
            {{
              dev ? t('extensions.dev.load') : t('extensions.install.install')
            }}
          </UiButton>
        </div>
      </div>
    </template>
  </UiDrawerModal>
  <ExtensionsRunningChangeDialog :change="change" />
</template>
