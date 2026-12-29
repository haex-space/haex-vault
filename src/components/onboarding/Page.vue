<script setup lang="ts">
/**
 * One page of the first start (spec 127, contracts/ui.md): progress and the way back on top, one
 * topic with a title and a short text, and at the bottom one main button with at most one quiet
 * second way. Only what lies between scrolls, so the buttons stay in reach with the keyboard open
 * and a large font.
 */
const props = defineProps<{
  page: string
  title: string
  description?: string
  /** Left out while the number of pages is not known. */
  position?: { step: number; total: number } | null
  /** A page before this one can be reached. */
  back?: boolean
}>()
const emit = defineEmits<{ back: [] }>()

const { t } = useI18n()
const titleId = useId()
const { isAndroid, readyAsync } = useDeviceCapabilities()
const content = useTemplateRef<HTMLElement>('content')

const progressText = computed(() =>
  props.position ? t('onboarding.page.progress', { ...props.position }) : '',
)

// The first field has the focus on a desktop; on a phone the keyboard would cover the page.
onMounted(async () => {
  await readyAsync()
  if (!isAndroid.value) content.value?.querySelector('input')?.focus()
})
</script>

<template>
  <section
    class="mx-auto flex h-full min-h-0 w-full max-w-md flex-col"
    :aria-labelledby="titleId"
    data-testid="onboarding-page"
    :data-page="props.page"
  >
    <header class="flex flex-col gap-2 px-6 pt-4">
      <UiButton
        v-if="props.back"
        type="button"
        variant="ghost"
        class="-ml-3 self-start"
        data-testid="onboarding-back"
        @click="emit('back')"
      >
        <Icon name="lucide:arrow-left" class="size-4" />
        {{ t('onboarding.page.back') }}
      </UiButton>
      <div
        v-if="props.position"
        class="flex flex-col gap-1"
        data-testid="onboarding-progress"
      >
        <UiProgress
          :value="(props.position.step / props.position.total) * 100"
          :label="progressText"
        />
        <p class="text-sm text-muted-foreground">{{ progressText }}</p>
      </div>
    </header>
    <div
      ref="content"
      class="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 py-4"
    >
      <h1 :id="titleId" class="text-2xl font-semibold">{{ props.title }}</h1>
      <p v-if="props.description" class="text-sm text-muted-foreground">
        {{ props.description }}
      </p>
      <slot />
    </div>
    <footer class="flex flex-col gap-2 px-6 pb-4 pt-2">
      <div class="flex flex-col" data-testid="onboarding-next">
        <slot name="main" />
      </div>
      <slot name="second" />
    </footer>
  </section>
</template>
