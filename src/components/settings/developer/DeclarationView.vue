<script setup lang="ts">
/**
 * Whether this vault is a test vault, and what a person may do about it (spec 111, T037): declare it
 * one after the confirmation that says what the self-test does, end the declaration after a
 * confirmation, and mark the device as a reference device. The published test vault is a test vault
 * by what it is, so it offers none of these.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { SelfTestStatus } from '@bindings/SelfTestStatus'
import { offersOf, type Action } from '~/lib/selftest'

const props = defineProps<{ status: SelfTestStatus; running: boolean }>()
const emit = defineEmits<{ changed: [status: SelfTestStatus] }>()

const { t } = useI18n()
const { errString } = useErrorString()

const offers = computed(() => offersOf(props.status))
const asking = ref<Action | null>(null)
const busy = ref(false)

const declaredOn = computed(() =>
  props.status.declaredAtMs === null
    ? ''
    : new Date(props.status.declaredAtMs).toLocaleString(),
)

const COMMANDS: Partial<Record<Action, [string, Record<string, unknown>]>> = {
  declare: ['selftest_declare', {}],
  undeclare: ['selftest_undeclare', {}],
  referenceOn: ['selftest_set_reference', { on: true }],
  referenceOff: ['selftest_set_reference', { on: false }],
}

async function confirmAsync() {
  const action = asking.value
  const command = action ? COMMANDS[action] : undefined
  if (!command || busy.value) return
  busy.value = true
  try {
    emit('changed', await invoke<SelfTestStatus>(command[0], command[1]))
  } catch (error: unknown) {
    toast.error(errString(error))
  } finally {
    busy.value = false
    asking.value = null
  }
}
</script>

<template>
  <SettingsGroup :label="t('settings.selfTest.status.title')">
    <SettingsRow
      :title="
        status.published
          ? t('settings.selfTest.status.published')
          : status.eligibility.kind === 'declared'
            ? t('settings.selfTest.status.declared')
            : t('settings.selfTest.status.notDeclared')
      "
      :description="
        declaredOn && !status.published
          ? t('settings.selfTest.status.declaredAt', { date: declaredOn })
          : undefined
      "
      data-testid="selftest-status"
    >
      <UiButton
        v-if="offers.declare"
        size="sm"
        :disabled="busy"
        data-testid="selftest-declare"
        @click="asking = 'declare'"
      >
        {{ t('settings.selfTest.declaration.declare') }}
      </UiButton>
      <UiButton
        v-if="offers.undeclare"
        size="sm"
        variant="outline"
        :disabled="busy || running || status.activeRun !== null"
        data-testid="selftest-undeclare"
        @click="asking = 'undeclare'"
      >
        {{ t('settings.selfTest.declaration.undeclare') }}
      </UiButton>
    </SettingsRow>
    <SettingsRow
      v-if="offers.reference"
      :title="t('settings.selfTest.declaration.referenceTitle')"
      :description="t('settings.selfTest.declaration.referenceHint')"
      label-for="selftest-reference"
    >
      <ShadcnSwitch
        id="selftest-reference"
        :model-value="status.referenceDevice"
        :disabled="busy"
        data-testid="selftest-reference"
        @update:model-value="
          asking = $event === true ? 'referenceOn' : 'referenceOff'
        "
      />
    </SettingsRow>
  </SettingsGroup>

  <SettingsDeveloperConfirmDialog
    :action="asking"
    :busy="busy"
    @confirm="confirmAsync"
    @cancel="asking = null"
  />
</template>
