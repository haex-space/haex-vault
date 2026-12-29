<script setup lang="ts">
/**
 * What an extension's backend asks for (spec 129, FR-002), shown in the install dialog: run time
 * and memory per call, whether that is more than the default and whether this device gives less.
 * With `ask` the user has to confirm that an update asks for more than before.
 */
import type { BackendRequestView } from '@bindings/BackendRequestView'

const props = defineProps<{ request: BackendRequestView; ask?: boolean }>()
const confirmed = defineModel<boolean>('confirmed', { default: false })
const { t, n } = useI18n()

const rows = computed(() => {
  const { wallClockMs, memoryMib } = props.request
  return [
    ...(wallClockMs === undefined
      ? []
      : [
          t('extensions.install.backend.runTime', { s: n(wallClockMs / 1000) }),
        ]),
    ...(memoryMib === undefined
      ? []
      : [t('extensions.install.backend.memory', { mib: n(memoryMib) })]),
  ]
})
</script>

<template>
  <section class="flex flex-col gap-2" data-testid="extensions-install-backend">
    <h2 class="px-1 text-sm font-semibold">
      {{ t('extensions.install.backend.title') }}
    </h2>
    <div class="flex flex-col gap-1 rounded-xl bg-muted px-4 py-3 text-sm">
      <p v-for="row in rows" :key="row">{{ row }}</p>
      <p v-if="request.aboveDefault" class="text-xs text-muted-foreground">
        {{ t('extensions.install.backend.aboveDefault') }}
      </p>
      <p
        v-if="request.throttled"
        class="text-xs text-muted-foreground"
        data-testid="extensions-install-backend-throttled"
      >
        {{
          t('extensions.install.backend.throttled', {
            mib: n(request.effective.memoryMib),
          })
        }}
      </p>
      <!-- The checkbox of a downgrade or replacement confirms this too; say what else. -->
      <p v-if="request.raises && !ask" class="text-xs text-destructive">
        {{ t('extensions.install.backend.raises') }}
      </p>
      <label v-if="ask" class="mt-2 flex items-center gap-2 text-destructive">
        <ShadcnCheckbox v-model="confirmed" />
        {{ t('extensions.install.backend.confirmRaise') }}
      </label>
    </div>
  </section>
</template>
