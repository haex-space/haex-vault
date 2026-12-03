<script setup lang="ts">
/**
 * "Cookies im Profil", a page of its own under "KI → Browser" (spec 065 FR-046, research R17):
 * one accordion per website, closed at first, with the cookies of the website inside: per cookie
 * its path, expiry and flags, the value on a click, change and delete, and delete all cookies of
 * the website. Reading starts the agent browser when it is not running, so the list is shown on a
 * click unless it runs already. The window reads through commands no agent can call; errors are
 * toasts.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { AgentBrowserStatus } from '~/types/bindings/AgentBrowserStatus'
import type { CookieView } from '~/types/bindings/CookieView'

const { t } = useI18n()
const { errString } = useErrorString()
const deleteCookies = useActionOrThrow(
  'settings.agentBrowser.profile.cookie.delete',
)

const cookies = ref<CookieView[] | null>(null)
const loading = ref(false)
let loadRequest = 0
/** The website whose "alle löschen" waits for its confirmation. */
const confirming = ref<string | null>(null)

const sites = computed(() => {
  const bySite = new Map<string, CookieView[]>()
  for (const cookie of cookies.value ?? []) {
    bySite.set(cookie.site, [...(bySite.get(cookie.site) ?? []), cookie])
  }
  return [...bySite.entries()]
})

async function loadAsync() {
  const request = ++loadRequest
  loading.value = true
  try {
    const loaded = await invoke<CookieView[]>('agent_browser_cookies')
    if (request === loadRequest) cookies.value = loaded
  } catch (error) {
    if (request === loadRequest) toast.error(errString(error))
  } finally {
    if (request === loadRequest) loading.value = false
  }
}

async function deleteSiteAsync(site: string) {
  confirming.value = null
  try {
    await deleteCookies({ target: { site } })
  } catch (error) {
    toast.error(errString(error))
  }
  await loadAsync()
}

onMounted(async () => {
  try {
    const status = await invoke<AgentBrowserStatus>('agent_browser_status')
    if (status.running != null) await loadAsync()
  } catch (error) {
    toast.error(errString(error))
  }
})
</script>

<template>
  <section class="flex flex-col gap-3" data-testid="agent-browser-cookies">
    <SettingsGroup>
      <SettingsRow
        :title="t('agentBrowser.settings.cookies.title')"
        :description="
          cookies
            ? t('agentBrowser.settings.cookies.count', { n: cookies.length })
            : t('agentBrowser.settings.cookies.hint')
        "
      >
        <UiButton
          type="button"
          size="sm"
          variant="outline"
          :disabled="loading"
          data-testid="agent-browser-cookies-load"
          @click="loadAsync"
        >
          {{
            cookies
              ? t('agentBrowser.settings.cookies.reload')
              : t('agentBrowser.settings.cookies.load')
          }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>
    <template v-if="cookies">
      <SettingsAccordion
        v-for="[site, list] in sites"
        :key="site"
        :title="site"
        :summary="t('agentBrowser.settings.cookies.ofSite', { n: list.length })"
        data-testid="agent-browser-cookie-site"
        :data-site="site"
      >
        <SettingsRow :title="t('agentBrowser.settings.cookies.deleteSite')">
          <template v-if="confirming === site">
            <UiButton
              type="button"
              size="sm"
              variant="outline"
              @click="confirming = null"
            >
              {{ t('agentBrowser.settings.cookies.cancel') }}
            </UiButton>
            <UiButton
              type="button"
              size="sm"
              variant="destructive"
              :data-testid="`agent-browser-cookie-site-confirm-${site}`"
              @click="deleteSiteAsync(site)"
            >
              {{ t('agentBrowser.settings.cookies.deleteSite') }}
            </UiButton>
          </template>
          <UiButton
            v-else
            type="button"
            size="sm"
            variant="outline"
            :data-testid="`agent-browser-cookie-site-delete-${site}`"
            @click="confirming = site"
          >
            {{ t('agentBrowser.settings.cookies.deleteSite') }}
          </UiButton>
        </SettingsRow>
        <SettingsAgentBrowserProfileCookieRow
          v-for="cookie in list"
          :key="`${cookie.domain}|${cookie.path}|${cookie.name}`"
          :cookie="cookie"
          @changed="loadAsync"
        />
      </SettingsAccordion>
    </template>
  </section>
</template>
