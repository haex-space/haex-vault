<script setup lang="ts">
/**
 * Renders the route record matched at its own nesting depth for the current
 * tab location (spec 020-tab-navigation, T019, research R4,
 * contracts/tab-navigation-contract.md §3). The root instance lives in
 * `wm/TabPanel.vue`; an app places a nested one where its child views
 * appear. The component at a depth only changes when the matched record does,
 * so a root component stays mounted while its children change.
 *
 * At the root, an unknown location falls back to the app's start `/` with an
 * unobtrusive hint (FR-014).
 */
import { computed, inject, provide, watch } from 'vue'
import { toast } from 'vue-sonner'
import { getAppRoutes } from '~/components/wm/appRoutes'
import { useWmTab } from '~/composables/useWmTab'
import { ROUTER_DEPTH_KEY, useTabRouter } from '~/composables/useTabRouter'
import { coveredForAgent } from '~/lib/desktop/cover'
import { matchRoute } from '~/lib/wm/routeMatch'

const depth = inject(ROUTER_DEPTH_KEY, 0)
provide(ROUTER_DEPTH_KEY, depth + 1)

const tab = useWmTab()
const router = useTabRouter()
const { t } = useI18n()

const match = computed(() =>
  matchRoute(getAppRoutes(tab.appId) ?? [], router.route.path),
)
const component = computed(() => match.value?.chain[depth]?.component)

// Spec 126 FR-017: the password and wallet windows stay covered while an agent without that right sees the
// screen. The page under the cover stays mounted, so nothing typed is lost.
const { session } = useDesktopSession()
const covered = computed(
  () =>
    depth === 0 &&
    coveredForAgent(tab.appId) &&
    session.value?.hidesPasswords === true,
)

if (depth === 0) {
  watch(
    () => [match.value, router.route.path] as const,
    ([matched, path]) => {
      if (matched || path === '/') return
      router.replace('/')
      toast(t('wm.nav.unknownLocation'))
    },
    { immediate: true },
  )
}
</script>

<template>
  <component :is="component" v-if="component" />
  <div
    v-if="covered"
    class="bg-background text-muted-foreground absolute inset-0 z-50 flex items-center justify-center p-6 text-center"
    data-testid="desktop-cover"
  >
    {{ t('desktop.cover') }}
  </div>
</template>
