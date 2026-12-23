<script setup lang="ts">
/**
 * The confirmation before a version that is not on the tested list is installed (spec 122 FR-008):
 * what is not known about it, whether the one in use can be restored, and the tested version as
 * the middle path when a newer one exists.
 */
const props = defineProps<{
  open: boolean
  name: string
  version: string
  installed: string | null
  tested: string | null
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  install: []
  installTested: []
}>()

const { t } = useI18n()

function choose(event: 'install' | 'installTested') {
  emit('update:open', false)
  if (event === 'install') emit('install')
  else emit('installTested')
}
</script>

<template>
  <ShadcnAlertDialog
    :open="props.open"
    @update:open="(value: boolean) => emit('update:open', value)"
  >
    <ShadcnAlertDialogContent data-testid="cli-tool-untested-dialog">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          t('settings.cliTools.untestedDialog.title', { name, version })
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription>
          {{ t('settings.cliTools.untestedDialog.body') }}
          {{
            installed
              ? t('settings.cliTools.untestedDialog.restorable', {
                  previous: installed,
                })
              : t('settings.cliTools.untestedDialog.notRestorable')
          }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter class="flex-wrap">
        <ShadcnAlertDialogCancel data-testid="cli-tool-untested-keep">{{
          installed
            ? t('settings.cliTools.untestedDialog.keep', { version: installed })
            : t('settings.cliTools.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          v-if="tested"
          variant="outline"
          data-testid="cli-tool-untested-tested"
          @click="choose('installTested')"
        >
          {{
            t('settings.cliTools.untestedDialog.installTested', {
              version: tested,
            })
          }}
        </UiButton>
        <UiButton
          data-testid="cli-tool-untested-install"
          @click="choose('install')"
        >
          {{ t('settings.cliTools.untestedDialog.install', { version }) }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
