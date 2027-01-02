import { defineAsyncComponent, type Component } from 'vue'
import { contactsRoutePatterns } from '~/lib/contacts/registry'
import { FILES_ROUTE_CHILDREN } from '~/lib/files/registry'
import { marketplaceRoutePatterns } from '~/lib/marketplace/registry'
import { passwordsRoutePatterns } from '~/lib/passwords/registry'
import { settingsRoutePatterns } from '~/lib/settings/registry'
import { walletRoutePatterns } from '~/lib/wallet/registry'
import { WIKI_LOCATIONS, type WikiLocation } from '~/lib/wiki/registry'
import { getAppDefinition } from '~/lib/wm/apps'
import { locationTitle, type RoutePattern } from '~/lib/wm/routeMatch'

/**
 * Per-app route tables for tab navigation (spec 020-tab-navigation, T020,
 * research R4, contracts/tab-navigation-contract.md §1) — replaces 015's
 * `appComponents.ts`. Kept separate from `lib/wm/apps.ts` so that pure
 * module stays free of Vue. Each component is built once at module load, so
 * Vue's async-component cache is keyed per app rather than reset per render.
 *
 * A record's `component` is optional below the root: an app can keep one
 * mounted root component and just read `useTabRouter().route` (the chat does,
 * so a conversation switch never remounts it and loses a running reply).
 */
export type AppRouteRecord = RoutePattern & {
  component?: Component
  children?: readonly AppRouteRecord[]
}

const ChatApp = defineAsyncComponent(
  () => import('~/components/apps/ChatApp.vue'),
)
const SettingsApp = defineAsyncComponent(
  () => import('~/components/apps/SettingsApp.vue'),
)
const PasswordsApp = defineAsyncComponent(
  () => import('~/components/apps/PasswordsApp.vue'),
)
const FilesApp = defineAsyncComponent(
  () => import('~/components/apps/FilesApp.vue'),
)
const ContactsApp = defineAsyncComponent(
  () => import('~/components/apps/ContactsApp.vue'),
)
const WalletApp = defineAsyncComponent(
  () => import('~/components/apps/WalletApp.vue'),
)
const MarketplaceApp = defineAsyncComponent(
  () => import('~/components/apps/MarketplaceApp.vue'),
)

const WikiApp = defineAsyncComponent(
  () => import('~/components/apps/WikiApp.vue'),
)

/** The view of each settings location (spec 023-settings-app, contracts §1). */
const SETTINGS_VIEWS: Record<string, Component> = {
  general: defineAsyncComponent(
    () => import('~/components/settings/OverviewView.vue'),
  ),
  'general.basic': defineAsyncComponent(
    () => import('~/components/settings/BasicView.vue'),
  ),
  'general.about': defineAsyncComponent(
    () => import('~/components/settings/AboutView.vue'),
  ),
  'general.messages': defineAsyncComponent(
    () => import('~/components/settings/MessageHistoryView.vue'),
  ),
  'general.permissions': defineAsyncComponent(
    () => import('~/components/settings/PermissionsView.vue'),
  ),
  'general.permissions.for': defineAsyncComponent(
    () => import('~/components/settings/PermissionsView.vue'),
  ),
  'general.basic.password': defineAsyncComponent(
    () => import('~/components/settings/PasswordChangeView.vue'),
  ),
  'general.appearance': defineAsyncComponent(
    () => import('~/components/settings/AppearanceView.vue'),
  ),
  'general.controller': defineAsyncComponent(
    () => import('~/components/settings/ControllerView.vue'),
  ),
  'general.dock': defineAsyncComponent(
    () => import('~/components/settings/DockView.vue'),
  ),
  'general.licenses': defineAsyncComponent(
    () => import('~/components/settings/LicensesView.vue'),
  ),
  'general.localData': defineAsyncComponent(
    () => import('~/components/settings/LocalDataView.vue'),
  ),
  ai: defineAsyncComponent(
    () => import('~/components/settings/OverviewView.vue'),
  ),
  'ai.local': defineAsyncComponent(
    () => import('~/components/settings/LocalModelsView.vue'),
  ),
  'ai.local.search': defineAsyncComponent(
    () => import('~/components/models/HuggingFaceSearch.vue'),
  ),
  'ai.local.repo': defineAsyncComponent(
    () => import('~/components/models/HuggingFaceFilePicker.vue'),
  ),
  'ai.providers': defineAsyncComponent(
    () => import('~/components/settings/ProvidersView.vue'),
  ),
  'ai.providers.provider': defineAsyncComponent(
    () => import('~/components/settings/provider/ProviderRoute.vue'),
  ),
  'ai.speech': defineAsyncComponent(
    () => import('~/components/settings/SttModelSetting.vue'),
  ),
  'ai.speech.assistant': defineAsyncComponent(
    () => import('~/components/settings/assistant/AssistantSetting.vue'),
  ),
  'ai.speech.tones': defineAsyncComponent(
    () => import('~/components/settings/assistant/TonesSetting.vue'),
  ),
  'ai.profiles': defineAsyncComponent(
    () => import('~/components/settings/agentProfiles/ProfilesView.vue'),
  ),
  'ai.profiles.profile': defineAsyncComponent(
    () => import('~/components/settings/agentProfiles/ProfileView.vue'),
  ),
  'ai.memory': defineAsyncComponent(
    () => import('~/components/settings/agentMemory/MemoryView.vue'),
  ),
  'ai.memory.page': defineAsyncComponent(
    () => import('~/components/settings/agentMemory/MemoryPageView.vue'),
  ),
  'ai.access': defineAsyncComponent(
    () => import('~/components/settings/agents/AccessView.vue'),
  ),
  'ai.access.log': defineAsyncComponent(
    () => import('~/components/settings/agents/AgentLogView.vue'),
  ),
  'ai.browser': defineAsyncComponent(
    () => import('~/components/settings/agentBrowser/AgentBrowserView.vue'),
  ),
  'ai.browser.cookies': defineAsyncComponent(
    () => import('~/components/settings/agentBrowser/ProfileCookiesView.vue'),
  ),
  'ai.knowledge': defineAsyncComponent(
    () => import('~/components/settings/knowledge/KnowledgeView.vue'),
  ),
  'ai.knowledge.sources': defineAsyncComponent(
    () => import('~/components/settings/knowledge/SourcesView.vue'),
  ),
  'ai.knowledge.validity': defineAsyncComponent(
    () => import('~/components/settings/knowledge/ValidityView.vue'),
  ),
  'ai.knowledge.stored': defineAsyncComponent(
    () => import('~/components/settings/knowledge/StoredSourcesView.vue'),
  ),
  storage: defineAsyncComponent(
    () => import('~/components/settings/storage/StorageListView.vue'),
  ),
  'storage.connection': defineAsyncComponent(
    () => import('~/components/settings/storage/ConnectionForm.vue'),
  ),
  'storage.storage': defineAsyncComponent(
    () => import('~/components/settings/storage/StorageForm.vue'),
  ),
  'storage.remove': defineAsyncComponent(
    () => import('~/components/settings/storage/RemovalView.vue'),
  ),
  chat: defineAsyncComponent(
    () => import('~/components/settings/ChatView.vue'),
  ),
  extensions: defineAsyncComponent(
    () => import('~/components/settings/extensions/ExtensionsListView.vue'),
  ),
  'extensions.browserBridge': defineAsyncComponent(
    () => import('~/components/settings/BrowserBridgeSettings.vue'),
  ),
  'extensions.marketplaces': defineAsyncComponent(
    () => import('~/components/settings/extensions/MarketplacesView.vue'),
  ),
  'extensions.marketplaces.edit': defineAsyncComponent(
    () => import('~/components/settings/extensions/MarketplaceForm.vue'),
  ),
  'extensions.background': defineAsyncComponent(
    () =>
      import('~/components/settings/extensions/ExtensionBackgroundActivityView.vue'),
  ),
  'extensions.detail': defineAsyncComponent(
    () => import('~/components/settings/extensions/ExtensionDetailView.vue'),
  ),
  federation: defineAsyncComponent(
    () => import('~/components/settings/FederationView.vue'),
  ),
  'federation.link': defineAsyncComponent(
    () => import('~/components/settings/LinkDeviceView.vue'),
  ),
  'federation.remove': defineAsyncComponent(
    () => import('~/components/settings/RemoveDeviceView.vue'),
  ),
  developer: defineAsyncComponent(
    () => import('~/components/settings/OverviewView.vue'),
  ),
  'developer.selfTest': defineAsyncComponent(
    () => import('~/components/settings/developer/SelfTestView.vue'),
  ),
}

/** The settings routes from the registry: `SettingsApp` as the frame, one flat child per location. */
function settingsRoutes(): AppRouteRecord[] {
  return settingsRoutePatterns().map((root) => ({
    path: root.path,
    component: SettingsApp,
    children: (root.children ?? []).map((child) => ({
      path: child.path,
      titleKey: child.titleKey,
      component: SETTINGS_VIEWS[child.locationId ?? ''],
    })),
  }))
}

/** One component object for an entry and its Verlauf, so a change between the two tabs keeps the
 * page mounted (spec 036, research R2) instead of loading the entry again. */
const PASSWORDS_ENTRY_PAGE = defineAsyncComponent(
  () => import('~/components/passwords/EntryPage.vue'),
)

/** One component object for the top level and a folder, so moving between them keeps the list
 * mounted instead of building every row again. */
const PASSWORDS_LIST_PAGE = defineAsyncComponent(
  () => import('~/components/passwords/List.vue'),
)

/** The view of each place of the password manager (spec 034); the stories add theirs. */
const PASSWORDS_VIEWS: Partial<Record<string, Component>> = {
  list: PASSWORDS_LIST_PAGE,
  folder: PASSWORDS_LIST_PAGE,
  entry: PASSWORDS_ENTRY_PAGE,
  trash: defineAsyncComponent(
    () => import('~/components/passwords/TrashView.vue'),
  ),
  history: PASSWORDS_ENTRY_PAGE,
  generator: defineAsyncComponent(
    () => import('~/components/passwords/GeneratorPage.vue'),
  ),
  import: defineAsyncComponent(
    () => import('~/components/passwords/ImportWizard.vue'),
  ),
}

/** The password manager routes from the registry: `PasswordsApp` as the frame, one flat child per
 * place. */
function passwordsRoutes(): AppRouteRecord[] {
  return passwordsRoutePatterns().map((root) => ({
    path: root.path,
    component: PasswordsApp,
    children: (root.children ?? []).map((child) => ({
      path: child.path,
      titleKey: child.titleKey,
      component: PASSWORDS_VIEWS[child.locationId ?? ''],
    })),
  }))
}

/** One component object for all contacts and a group, so moving between them keeps the list
 * mounted. */
const CONTACTS_LIST_PAGE = defineAsyncComponent(
  () => import('~/components/contacts/List.vue'),
)

/** The view of each place of the address book (spec 051). */
const CONTACTS_VIEWS: Partial<Record<string, Component>> = {
  list: CONTACTS_LIST_PAGE,
  group: CONTACTS_LIST_PAGE,
  entry: defineAsyncComponent(
    () => import('~/components/contacts/EntryPage.vue'),
  ),
  edit: defineAsyncComponent(
    () => import('~/components/contacts/EntryEditor.vue'),
  ),
  import: defineAsyncComponent(
    () => import('~/components/contacts/ShareImport.vue'),
  ),
  sync: defineAsyncComponent(() => import('~/components/contacts/Sync.vue')),
}

/** The address book routes from the registry: `ContactsApp` as the frame, one flat child per
 * place. */
function contactsRoutes(): AppRouteRecord[] {
  return contactsRoutePatterns().map((root) => ({
    path: root.path,
    component: ContactsApp,
    children: (root.children ?? []).map((child) => ({
      path: child.path,
      titleKey: child.titleKey,
      component: CONTACTS_VIEWS[child.locationId ?? ''],
    })),
  }))
}

/** One component object for a pass and its Verlauf, so a change between the two tabs keeps the page
 * mounted instead of loading the pass again. */
const WALLET_ENTRY_PAGE = defineAsyncComponent(
  () => import('~/components/wallet/EntryPage.vue'),
)

/** The view of each place of Wallet (spec 092, Phase W). */
/** One component object for all passes and a folder, so moving between them keeps the list mounted. */
const WALLET_LIST_PAGE = defineAsyncComponent(
  () => import('~/components/wallet/List.vue'),
)

const WALLET_VIEWS: Partial<Record<string, Component>> = {
  list: WALLET_LIST_PAGE,
  folder: WALLET_LIST_PAGE,
  entry: WALLET_ENTRY_PAGE,
  history: WALLET_ENTRY_PAGE,
  trash: defineAsyncComponent(() => import('~/components/wallet/Trash.vue')),
}

/** The Wallet routes from the registry: `WalletApp` as the frame, one flat child per place. */
function walletRoutes(): AppRouteRecord[] {
  return walletRoutePatterns().map((root) => ({
    path: root.path,
    component: WalletApp,
    children: (root.children ?? []).map((child) => ({
      path: child.path,
      titleKey: child.titleKey,
      component: WALLET_VIEWS[child.locationId ?? ''],
    })),
  }))
}

/** The view of each place of the marketplace app (spec 069). */
const MARKETPLACE_VIEWS: Record<string, Component> = {
  catalog: defineAsyncComponent(
    () => import('~/components/marketplace/CatalogGrid.vue'),
  ),
  details: defineAsyncComponent(
    () => import('~/components/marketplace/CatalogDetails.vue'),
  ),
}

/** The marketplace routes from the registry: `MarketplaceApp` as the frame, one flat child per
 * place. */
function marketplaceRoutes(): AppRouteRecord[] {
  return marketplaceRoutePatterns().map((root) => ({
    path: root.path,
    component: MarketplaceApp,
    children: (root.children ?? []).map((child) => ({
      path: child.path,
      titleKey: child.titleKey,
      component: MARKETPLACE_VIEWS[child.locationId ?? ''],
    })),
  }))
}

/** The view of each place of the wiki (spec 133). */
const WIKI_VIEWS: Record<WikiLocation['id'], Component> = {
  home: defineAsyncComponent(() => import('~/components/wiki/Home.vue')),
  page: defineAsyncComponent(() => import('~/components/wiki/PageView.vue')),
  edit: defineAsyncComponent(() => import('~/components/wiki/Editor.vue')),
  history: defineAsyncComponent(() => import('~/components/wiki/History.vue')),
  graph: defineAsyncComponent(() => import('~/components/wiki/Graph.vue')),
}

const APP_ROUTES: Record<string, readonly AppRouteRecord[]> = {
  // Chat (research R10): one mounted root; children only carry the location.
  'system.chat': [
    {
      path: '/',
      component: ChatApp,
      children: [
        { path: '' },
        { path: 'thread/:id', titleKey: 'wm.chat.thread' },
        // Spec 072: a contact or group conversation.
        { path: 'contact/:id', titleKey: 'wm.chat.contact' },
      ],
    },
  ],
  'system.settings': settingsRoutes(),
  'system.passwords': passwordsRoutes(),
  'system.contacts': contactsRoutes(),
  'system.wallet': walletRoutes(),
  'system.marketplace': marketplaceRoutes(),
  'system.wiki': [
    {
      path: '/',
      component: WikiApp,
      children: WIKI_LOCATIONS.map((location) => ({
        path: location.pattern,
        titleKey: location.titleKey,
        component: WIKI_VIEWS[location.id],
      })),
    },
  ],
  // File browser (spec 044, research R13): one mounted root; children only carry the location.
  'system.files': [
    { path: '/', component: FilesApp, children: [...FILES_ROUTE_CHILDREN] },
  ],
}

/** `undefined` for an `appId` no routes are registered for — `wm/TabPanel.vue` then renders
 * nothing, the same as an app the registry does not know (015 research R9). */
export function getAppRoutes(
  appId: string,
): readonly AppRouteRecord[] | undefined {
  return APP_ROUTES[appId]
}

/** The i18n key (and params) titling a location of an app (spec 020 research R9). */
export function titleForLocation(
  appId: string,
  path: string,
): { key: string | undefined; params: Record<string, string> } {
  return locationTitle(
    getAppRoutes(appId) ?? [],
    path,
    getAppDefinition(appId)?.titleKey,
  )
}
