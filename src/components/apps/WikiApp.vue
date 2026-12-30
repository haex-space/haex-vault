<script setup lang="ts">
/**
 * The wiki frame (spec 133), laid out like the address book: the sidebar button and the search are
 * in the window's header (spec 093), below it the sidebar with every wiki and its pages, and the
 * content. Every place is a tab location (spec 020); only ids go into the path.
 */
import { toast } from 'vue-sonner'

const { t } = useI18n()

const store = useWikiStore()
// A failed reload of the store shows as a toast, once for all open tabs of the wiki.
watch(
  () => store.lastError,
  (message) => {
    if (message) toast.error(message, { id: 'wiki-load-failed' })
  },
)
onMounted(() => {
  void store.reloadAsync()
})

const root = useTemplateRef<HTMLElement>('root')
const sidebar = useTemplateRef<{ $el: HTMLElement }>('sidebar')

const { wideHidden, menuOpen, visible, overlaying, toggle, close } =
  useSidebarFrame(root, () => sidebar.value?.$el)

const adding = ref(false)
useWikiHeader(
  () => visible.value,
  toggle,
  () => (adding.value = true),
)
</script>

<template>
  <div
    ref="root"
    class="@container flex h-full min-h-0 flex-col bg-muted/20"
    data-wiki-app
  >
    <div class="relative flex min-h-0 flex-1 overflow-hidden">
      <WmSidebar
        id="wiki-sidebar"
        ref="sidebar"
        :open="menuOpen"
        :wide-hidden="wideHidden"
        :aria-label="t('wiki.title')"
        data-testid="wiki-sidebar"
      >
        <WikiSidebar @navigated="close" />
      </WmSidebar>
      <main
        class="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto"
        :inert="overlaying || undefined"
      >
        <WmRouterView />
      </main>
    </div>
    <WikiNewPage v-model:open="adding" />
  </div>
</template>
