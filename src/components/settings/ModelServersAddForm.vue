<script setup lang="ts">
/**
 * The form that adds an OpenAI-compatible server (spec 055 US5, T056): a name, an address and an
 * optional key; haex-vault reads the server's models at once. A failed read keeps the server and
 * says why in a toast; with a wrong key the user removes it and adds it again. The list of the
 * servers is part of the providers list now (spec 121); this form stays below it until the
 * "Add provider" entry replaces it (stage F). Writes run the catalog actions.
 */
import { toast } from 'vue-sonner'
import { addressProblem } from '~/lib/models/servers'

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
    name.value = ''
    address.value = ''
    key.value = ''
    tried.value = false
    if (added.refreshError !== undefined) {
      toast.error(
        t('settings.modelServers.readFailed', {
          name: addedName,
          reason: added.refreshError,
        }),
      )
    } else {
      await router.push(`/ai/providers/${added.providerId}`)
    }
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <section class="flex flex-col gap-3" data-testid="model-servers">
    <SettingsGroup :label="t('settings.modelServers.add')">
      <div class="flex flex-col gap-4 p-4">
        <UiInput
          id="model-server-name"
          v-model="name"
          :label="t('settings.modelServers.name')"
          :labels="inputFieldLabels"
          label-bg="var(--muted)"
          maxlength="80"
          data-testid="model-server-name"
        />
        <div class="flex flex-col gap-1">
          <UiInput
            id="model-server-address"
            v-model="address"
            :label="t('settings.modelServers.address')"
            :labels="inputFieldLabels"
            label-bg="var(--muted)"
            type="url"
            autocomplete="off"
            placeholder="http://192.168.1.20:11434/v1"
            data-testid="model-server-address"
          />
          <p
            v-if="tried && problem"
            class="text-xs text-destructive"
            role="alert"
          >
            {{ t(`settings.modelServers.addressProblem.${problem}`) }}
          </p>
          <p v-else class="text-xs text-muted-foreground">
            {{ t('settings.modelServers.addressHint') }}
          </p>
        </div>
        <div class="flex flex-col gap-1">
          <UiInputPassword
            id="model-server-key"
            v-model="key"
            :label="t('settings.modelServers.key')"
            :labels="passwordFieldLabels"
            autocomplete="off"
            data-testid="model-server-key"
          />
          <p class="text-xs text-muted-foreground">
            {{ t('settings.modelServers.keyHint') }}
          </p>
        </div>
        <div class="flex justify-end">
          <UiButton
            type="button"
            :disabled="busy"
            data-testid="model-server-add"
            @click="addAsync"
          >
            {{
              busy
                ? t('settings.modelServers.adding')
                : t('settings.modelServers.addButton')
            }}
          </UiButton>
        </div>
      </div>
    </SettingsGroup>
  </section>
</template>
