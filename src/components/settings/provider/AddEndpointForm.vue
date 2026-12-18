<script setup lang="ts">
/**
 * The short form that adds an OpenAI-compatible server (spec 055 US5, spec 121 US5): a name, an
 * address and an optional key; nothing exists before the person confirms. HaexVault reads the
 * server's models at once. A failed read keeps the server and says why in a toast; the new
 * provider's view opens in both cases. A
 * wrong address stays under its field. The write runs the catalog action `settings.servers.add`.
 */
import { toast } from 'vue-sonner'
import { addressProblem } from '~/lib/models/servers'

const emit = defineEmits<{ done: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const { input: inputFieldLabels, password: passwordFieldLabels } =
  useFieldLabels()
const router = useTabRouter()
const addServer = useActionOrThrow('settings.servers.add')

const name = ref('')
const address = ref('')
const key = ref('')
const busy = ref(false)
const tried = ref(false)

const problem = computed(() => addressProblem(address.value))
const canAdd = computed(
  () => name.value.trim() !== '' && problem.value === null && !busy.value,
)

async function addAsync() {
  tried.value = true
  if (!canAdd.value) return
  busy.value = true
  const addedName = name.value.trim()
  try {
    const added = (await addServer({
      name: addedName,
      baseUrl: address.value.trim(),
      ...(key.value.trim() === '' ? {} : { apiKey: key.value.trim() }),
    })) as { providerId: string; refreshError?: string }
    emit('done')
    // The provider exists either way: its view opens, and after a failed read it is where the
    // address and the key are corrected, so the toast names the reason and the view follows.
    if (added.refreshError !== undefined) {
      toast.error(
        t('settings.modelServers.readFailed', {
          name: addedName,
          reason: added.refreshError,
        }),
      )
    }
    await router.push(`/ai/providers/${added.providerId}`)
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <li class="flex flex-col gap-4 p-4" data-testid="provider-add-endpoint">
    <p class="text-sm text-muted-foreground">
      {{ t('settings.modelServers.intro') }}
    </p>
    <UiInput
      id="provider-add-name"
      v-model="name"
      :label="t('settings.modelServers.name')"
      :labels="inputFieldLabels"
      label-bg="var(--muted)"
      maxlength="80"
      data-testid="provider-add-name"
    />
    <div class="flex flex-col gap-1">
      <UiInput
        id="provider-add-address"
        v-model="address"
        :label="t('settings.modelServers.address')"
        :labels="inputFieldLabels"
        label-bg="var(--muted)"
        type="url"
        autocomplete="off"
        placeholder="http://192.168.1.20:11434/v1"
        data-testid="provider-add-address"
      />
      <p v-if="tried && problem" class="text-xs text-destructive" role="alert">
        {{ t(`settings.modelServers.addressProblem.${problem}`) }}
      </p>
      <p v-else class="text-xs text-muted-foreground">
        {{ t('settings.modelServers.addressHint') }}
      </p>
    </div>
    <div class="flex flex-col gap-1">
      <UiInputPassword
        id="provider-add-key"
        v-model="key"
        :label="t('settings.modelServers.key')"
        :labels="passwordFieldLabels"
        autocomplete="off"
        data-testid="provider-add-key"
      />
      <p class="text-xs text-muted-foreground">
        {{ t('settings.modelServers.keyHint') }}
      </p>
    </div>
    <div class="flex justify-end gap-2">
      <UiButton
        type="button"
        variant="outline"
        :disabled="busy"
        data-testid="provider-add-cancel"
        @click="emit('done')"
      >
        {{ t('settings.providers.add.cancel') }}
      </UiButton>
      <UiButton
        type="button"
        :disabled="busy"
        data-testid="provider-add-submit"
        @click="addAsync"
      >
        {{
          busy
            ? t('settings.modelServers.adding')
            : t('settings.modelServers.addButton')
        }}
      </UiButton>
    </div>
  </li>
</template>
