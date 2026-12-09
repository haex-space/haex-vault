<script setup lang="ts">
/**
 * The vault address of the own contact, with copy: the key the others name this vault by. It is no
 * value of the contact (spec 060 FR-005), so it is read from the vault, not from the contact.
 */
import { toast } from 'vue-sonner'

const { t } = useI18n()
const { errString } = useErrorString()
const { kindName } = useContactLabels()
const { vaultPublicIdentityAsync } = useSync()

const npub = ref<string | null>(null)
onMounted(async () => {
  try {
    npub.value = (await vaultPublicIdentityAsync()).npub
  } catch (cause) {
    toast.error(errString(cause))
  }
})
</script>

<template>
  <SettingsGroup
    v-if="npub"
    :label="t('contacts.haexAddresses.title')"
    data-testid="contacts-own-vault"
  >
    <SettingsRow
      :title="npub"
      :description="kindName('haex_vault')"
      data-testid="contacts-own-vault-npub"
    >
      <ContactsValueActions
        kind="haex_vault"
        :value="npub"
        :label="kindName('haex_vault')"
      />
    </SettingsRow>
  </SettingsGroup>
</template>
