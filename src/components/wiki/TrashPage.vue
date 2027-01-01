<script setup lang="ts">
/**
 * The confirmation before a page goes to the trash (spec 133, FR-011): what rests with it, what
 * stays, and that it can be restored.
 */
import { toast } from 'vue-sonner'
import type { WikiPageRef } from '~/lib/wiki/types'

const props = defineProps<{
  page: WikiPageRef
  /** How many claims rest with it. */
  claims: number
  /** Whether it has a draft, which only lasts until the vault is closed. */
  unsaved: boolean
}>()
const open = defineModel<boolean>('open', { required: true })

const { t } = useI18n()
const { errString } = useErrorString()
const store = useWikiStore()
const busy = ref(false)

async function confirmAsync() {
  if (busy.value) return
  busy.value = true
  try {
    await store.setTrashedAsync(props.page.id, true)
    open.value = false
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <ShadcnAlertDialog
    :open="open"
    @update:open="(value: boolean) => !busy && (open = value)"
  >
    <ShadcnAlertDialogContent data-testid="wiki-trash-dialog">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle class="break-words">{{
          t('wiki.trash.ask', { title: page.title })
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription data-testid="wiki-trash-claims">
          {{ t('wiki.trash.claims', { count: claims }, claims) }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <div class="flex flex-col gap-2 text-sm">
        <p>{{ t('wiki.trash.links') }}</p>
        <p v-if="unsaved" data-testid="wiki-trash-unsaved">
          {{ t('wiki.trash.unsaved') }}
        </p>
      </div>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">{{
          t('wiki.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          type="button"
          variant="destructive"
          :loading="busy"
          data-testid="wiki-trash-confirm"
          @click="confirmAsync"
        >
          {{ t('wiki.trash.move') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
