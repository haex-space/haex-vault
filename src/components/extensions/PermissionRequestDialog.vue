<script setup lang="ts">
/**
 * The question of an extension for a permission (spec 017, US3, T069, contracts/permissions.md):
 * one at a time, "Erlauben" or "Verweigern", "Merken" to keep the answer, which then holds on every
 * own device, for the shell only on this one. Closing the dialog cancels; it never denies. Mounted once in the
 * desktop, following the controlled dialog of `chat/PermissionPrompt.vue`. For an encrypted folder
 * (spec 048 FR-036) it names the cloud storage and the folder, and "Erlaubnis merken" starts off:
 * without it the answer holds until the extension reloads. For a model (spec 055 US2) the user picks
 * one of the models that fit the job and the highest effort; the answer is about that model, which
 * can also become the extension's default (it starts ticked when there is none; when the default
 * cannot take the job the question says so and it starts unticked). A
 * consent to send a job outside this device (US4) names the provider, its host and place and what
 * would be sent. During a self-test run and in the published test vault no answer is kept (spec 111):
 * "Merken" is not offered there. A web target on this computer or in the own network gets a warning of its own
 * (spec 123), stronger when it names every port.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { SelfTestStatus } from '@bindings/SelfTestStatus'
import { MODEL_DESTINATION_KIND } from '~/lib/extensions/modelConsent'
import { MODEL_KIND, startingEffort } from '~/lib/extensions/modelGrants'

const { t } = useI18n()
const { errString } = useErrorString()
const store = useExtensionPermissionsStore()

/** Whether "remember" starts ticked: not for an encrypted folder (spec 048 FR-036). */
const rememberByDefault = () => store.shown?.kind !== 'encryptedFolder'
const remember = ref(rememberByDefault())
/** Rust keeps no answer now (spec 111 FR-018), so the question offers none to keep. */
const untilClose = ref(false)

async function readUntilCloseAsync() {
  try {
    const status = await invoke<SelfTestStatus>('selftest_status')
    untilClose.value = status.published || status.activeRun !== null
  } catch {
    // Rust enforces it either way.
  }
}
const folderKind = computed(() => store.shown?.kind === 'encryptedFolder')
const modelKind = computed(() => store.shown?.kind === MODEL_KIND)
const destinationKind = computed(
  () => store.shown?.kind === MODEL_DESTINATION_KIND,
)
/** The text of the warning for a web target of this computer or the own network; the host says
 * which class it is, the question never classifies the address itself. */
const classWarning = computed(() => {
  const shown = store.shown
  if (shown?.kind !== 'web' || !shown.addressClass) return null
  return `extensions.permissionRequest.${shown.addressClass}${shown.allPorts ? 'AllPorts' : ''}Warning`
})
const modelId = ref('')
const effort = ref('none')
const makeDefault = ref(false)

/** The effort the question starts with for a model; the user changes it. */
function effortOf(id: string): string {
  const model = store.shown?.models?.find((m) => m.id === id)
  return startingEffort(model?.efforts ?? [])
}

watch(
  () => store.shown?.requestId,
  () => {
    remember.value = rememberByDefault()
    untilClose.value = false
    if (store.shown) void readUntilCloseAsync()
    modelId.value = store.shown?.target ?? ''
    effort.value = effortOf(modelId.value)
    makeDefault.value = !store.shown?.defaultModel
  },
  { immediate: true },
)
// Another model offers other efforts.
watch(modelId, (id) => {
  effort.value = effortOf(id)
})

async function answerAsync(decision: 'allow' | 'deny') {
  const question = store.shown
  if (!question) return
  try {
    const model = modelKind.value
      ? {
          modelId: modelId.value,
          effort: effort.value,
          makeDefault: makeDefault.value,
        }
      : undefined
    await store.answerAsync(question.requestId, decision, remember.value, model)
  } catch (error) {
    toast.error(errString(error))
  }
}

const root = ref<HTMLElement | null>(null)
useControllerDialog({
  root: () => root.value,
  open: () => Boolean(store.shown),
  key: () => store.shown?.requestId,
  // B dismisses without a lasting answer; Deny would be remembered.
  back: () => store.shown && store.cancel(store.shown.requestId),
})
</script>

<template>
  <UiDrawerModal
    v-if="store.shown"
    :open="true"
    :title="
      t('extensions.permissionRequest.title', {
        name: store.shown.displayName,
      })
    "
    :dismissible="false"
  >
    <template #content>
      <div
        ref="root"
        class="space-y-3"
        data-testid="extension-permission-request"
      >
        <template v-if="modelKind && store.shown.models">
          <p
            v-if="store.shown.defaultModel"
            class="rounded-xl bg-muted px-3 py-2 text-sm"
            data-testid="extension-model-default-cannot"
          >
            {{
              t('extensions.permissionRequest.model.defaultCannot', {
                name: store.shown.defaultModel,
              })
            }}
          </p>
          <ExtensionsModelPick
            v-model:model-id="modelId"
            v-model:effort="effort"
            :models="store.shown.models"
          />
          <label class="flex items-center gap-2 text-sm">
            <ShadcnCheckbox
              v-model="makeDefault"
              data-testid="extension-model-make-default"
            />
            {{ t('extensions.permissionRequest.model.makeDefault') }}
          </label>
        </template>
        <ExtensionsModelDestination
          v-else-if="destinationKind && store.shown.destination"
          :destination="store.shown.destination"
          :transfer="store.shown.transfer"
        />
        <ExtensionsPermissionSummary
          v-else
          :kind="store.shown.kind"
          :action="store.shown.action"
          :target="store.shown.target"
          :address-class="store.shown.addressClass"
          :all-ports="store.shown.allPorts"
          :folder="store.shown.encryptedFolder"
        />
        <p
          v-if="store.shown.byAgent"
          class="text-xs text-muted-foreground"
          data-testid="extension-permission-by-agent"
        >
          {{ t('extensions.permissionRequest.byAgent') }}
        </p>
        <p
          v-if="
            !store.shown.declared &&
            !folderKind &&
            !modelKind &&
            !destinationKind
          "
          class="text-xs text-muted-foreground"
        >
          {{ t('extensions.permissionRequest.notDeclared') }}
        </p>
        <p
          v-if="store.shown.targetMissing"
          class="rounded-xl bg-muted px-3 py-2 text-sm"
        >
          {{ t('extensions.permissionRequest.targetMissing') }}
        </p>
        <ExtensionsPermissionWarning
          v-if="store.shown.kind === 'shell'"
          variant="danger"
          data-testid="extension-permission-shell-warning"
        >
          {{ t('extensions.permissionRequest.shellWarning') }}
        </ExtensionsPermissionWarning>
        <ExtensionsPermissionWarning
          v-else-if="classWarning"
          :variant="store.shown.allPorts ? 'danger' : 'caution'"
          data-testid="extension-permission-class-warning"
        >
          {{ t(classWarning) }}
        </ExtensionsPermissionWarning>
        <p v-if="untilClose" class="text-xs text-muted-foreground">
          {{ t('extensions.permissionRequest.untilClose') }}
        </p>
        <label v-else class="flex items-center gap-2 text-sm">
          <ShadcnCheckbox
            v-model="remember"
            data-testid="extension-permission-remember"
          />
          {{
            folderKind
              ? t('extensions.encryptedChooser.remember')
              : t('extensions.permissionRequest.remember')
          }}
        </label>
        <p
          v-if="!untilClose && folderKind && !remember"
          class="text-xs text-muted-foreground"
        >
          {{ t('extensions.encryptedChooser.untilReload') }}
        </p>
        <p v-if="!untilClose && remember" class="text-xs text-muted-foreground">
          {{
            store.shown.deviceScoped
              ? t('extensions.permissionRequest.scopeDevice')
              : t('extensions.permissionRequest.scopeVault')
          }}
        </p>
      </div>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton
          size="sm"
          variant="outline"
          data-testid="extension-permission-deny"
          data-controller-initial
          @click="answerAsync('deny')"
        >
          {{ t('extensions.permissionRequest.deny') }}
        </UiButton>
        <UiButton
          v-if="!store.shown.targetMissing"
          size="sm"
          data-testid="extension-permission-allow"
          @click="answerAsync('allow')"
        >
          {{ t('extensions.permissionRequest.allow') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
