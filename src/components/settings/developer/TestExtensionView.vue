<script setup lang="ts">
/**
 * The test extension of the self-test (spec 111 T050, FR-011): while none delivering suites is
 * installed, the page says so and offers the one the app carries. It goes through the normal install
 * dialog, so the person sees what it is and decides on its permissions like for any other extension.
 * The app's suites run without it.
 */
import type { SelfTestStatus } from '@bindings/SelfTestStatus'

const props = defineProps<{ status: SelfTestStatus }>()
const emit = defineEmits<{ installed: [] }>()

const { t } = useI18n()

const installing = ref(false)

/** The dialog closed: an install changed what the status lists, a cancel changed nothing. */
watch(installing, (open, wasOpen) => {
  if (wasOpen && !open) emit('installed')
})
</script>

<template>
  <SettingsGroup
    v-if="props.status.testExtensions?.length === 0"
    :label="t('settings.selfTest.testExtension.title')"
  >
    <li
      class="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
      data-testid="selftest-test-extension-missing"
    >
      <p class="text-sm text-muted-foreground">
        {{ t('settings.selfTest.testExtension.missing') }}
      </p>
      <UiButton
        variant="outline"
        data-testid="selftest-test-extension-install"
        @click="installing = true"
      >
        <Icon name="lucide:download" class="size-4" />
        {{ t('settings.selfTest.testExtension.install') }}
      </UiButton>
    </li>
  </SettingsGroup>
  <ExtensionsInstallDialog
    v-model:open="installing"
    :source="{ kind: 'selfTest' }"
  />
</template>
