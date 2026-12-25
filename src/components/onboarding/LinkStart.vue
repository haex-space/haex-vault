<script setup lang="ts">
/**
 * The first step of linking this device (spec 127, FR-017): the button to scan the code of the main
 * device and, quieter below it, the way to enter the data by hand. No field shows before one of the
 * two was chosen. On a desktop the camera shows in the place of the button.
 */
defineProps<{
  /** Takes a text the camera read; `true` ends the scan. */
  accept: (text: string) => Promise<boolean>
}>()
const emit = defineEmits<{ scan: []; manual: [] }>()
/** The camera preview of a desktop is showing. */
const scannerOpen = defineModel<boolean>('scannerOpen', { required: true })

const { t } = useI18n()
</script>

<template>
  <div class="flex flex-col items-center gap-4 px-6 py-2">
    <p class="w-full text-sm text-muted-foreground">
      {{ t('onboarding.link.intro') }}
    </p>
    <OnboardingLinkScanner
      v-if="scannerOpen"
      class="w-full"
      :accept="accept"
      @close="scannerOpen = false"
    />
    <UiButton
      v-else
      type="button"
      size="lg"
      class="w-full"
      data-testid="link-scan"
      @click="emit('scan')"
    >
      <Icon name="lucide:scan-qr-code" class="size-5" />
      {{ t('onboarding.link.scan') }}
    </UiButton>
    <UiButton
      type="button"
      variant="link"
      size="sm"
      data-testid="link-manual"
      @click="emit('manual')"
    >
      {{ t('onboarding.link.manual') }}
    </UiButton>
  </div>
</template>
