<script setup lang="ts">
/**
 * The vaults whose link was paused when the app closed (spec 106, FR-015, user story 3): the start
 * page lists each as "Linking paused: <name>" with the end of the time it can still go on, and two
 * buttons. "Continue" asks for the vault's own passphrase under a field (the vault is encrypted and
 * stays closed until then); a wrong passphrase reads under the field, not as a toast. "Remove"
 * gives the link up and removes the vault. The list hides while there is none.
 */
import { toast } from 'vue-sonner'
import type { LinkJoinState } from '@bindings/LinkJoinState'
import type { PausedVaultInfo } from '@bindings/PausedVaultInfo'

const props = defineProps<{
  vaults: PausedVaultInfo[]
}>()

const emit = defineEmits<{
  /** The link goes on: the view follows `state` and the events after it. */
  resumed: [state: LinkJoinState]
  /** A vault was removed, so the list is read again. */
  changed: []
  /** A paused link is starting; its status events may arrive before `resumed`. */
  resumeStarted: []
  /** The resume command failed before handing control to the link sheet. */
  resumeFailed: []
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const { password: passwordLabels } = useFieldLabels()
const { resumeAfterRestartAsync, pausedVaultRemoveAsync } = useDeviceLink()

/** The vault whose passphrase field is open. */
const asking = ref<string | null>(null)
const passphrase = ref('')
/** The wrong passphrase, shown under the field. */
const fieldError = ref<string | undefined>(undefined)
const busy = ref(false)

function errorKind(e: unknown): string | undefined {
  if (e && typeof e === 'object' && 'kind' in e) {
    return String((e as { kind: unknown }).kind)
  }
  return undefined
}

function onAsk(name: string) {
  asking.value = asking.value === name ? null : name
  passphrase.value = ''
  fieldError.value = undefined
}

watch(passphrase, () => (fieldError.value = undefined))

async function onContinue(name: string) {
  if (passphrase.value.length === 0 || busy.value) return
  busy.value = true
  emit('resumeStarted')
  try {
    const state = await resumeAfterRestartAsync(name, passphrase.value)
    // Kept only until the vault is open.
    passphrase.value = ''
    asking.value = null
    emit('resumed', state)
  } catch (e) {
    emit('resumeFailed')
    if (errorKind(e) === 'WrongPassphrase')
      fieldError.value = t('errors.wrongPassphrase')
    else toast.error(errString(e), { id: 'link-paused-continue' })
  } finally {
    busy.value = false
  }
}

async function onRemove(name: string) {
  busy.value = true
  try {
    await pausedVaultRemoveAsync(name)
    if (asking.value === name) asking.value = null
  } catch (e) {
    toast.error(errString(e), { id: 'link-paused-remove' })
  } finally {
    busy.value = false
    emit('changed')
  }
}

function until(vault: PausedVaultInfo): string {
  return new Date(vault.expiresAt).toLocaleString()
}

defineExpose({ busy })
</script>

<template>
  <section
    v-if="props.vaults.length > 0"
    class="flex w-full max-w-md flex-col gap-2"
    data-testid="paused-links"
  >
    <h2 class="text-sm font-medium text-muted-foreground">
      {{ t('link.paused.list') }}
    </h2>
    <ul class="flex flex-col gap-2">
      <li
        v-for="vault in props.vaults"
        :key="vault.name"
        class="flex flex-col gap-3 rounded-xl border p-3"
        :data-testid="`paused-vault-${vault.name}`"
      >
        <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
          <div class="min-w-0 flex-1">
            <p class="truncate font-medium">
              {{ t('link.paused.vault', { name: vault.name }) }}
            </p>
            <p class="text-xs text-muted-foreground">
              {{ t('link.paused.until', { time: until(vault) }) }}
            </p>
          </div>
          <UiButton
            size="sm"
            :disabled="busy"
            data-testid="paused-vault-continue"
            @click="onAsk(vault.name)"
          >
            {{ t('link.paused.continue') }}
          </UiButton>
          <UiButton
            size="sm"
            variant="outline"
            :disabled="busy"
            data-testid="paused-vault-remove"
            @click="onRemove(vault.name)"
          >
            {{ t('link.paused.remove') }}
          </UiButton>
        </div>
        <form
          v-if="asking === vault.name"
          class="flex flex-col gap-2"
          @submit.prevent="onContinue(vault.name)"
        >
          <UiInputPassword
            :id="`paused-vault-passphrase-${vault.name}`"
            v-model="passphrase"
            :label="t('link.paused.passphrase')"
            :labels="passwordLabels"
            :error="fieldError"
            autofocus
            data-testid="paused-vault-passphrase"
          />
          <UiButton
            type="submit"
            :disabled="passphrase.length === 0"
            :loading="busy"
            data-testid="paused-vault-submit"
          >
            {{ t('link.paused.continue') }}
          </UiButton>
        </form>
      </li>
    </ul>
  </section>
</template>
