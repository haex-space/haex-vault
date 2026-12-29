// Permission scopes (spec 020-tab-navigation, T011, FR-031). Every action belongs to exactly one;
// spec 021 grants external agents access per scope. `guardrails` is locked for every agent,
// regardless of any grant (FR-032). Later specs (extensions, passwords, files, command-line shell) add scopes.

export const ACTION_SCOPE_IDS = [
  'wm.layout',
  'wm.navigation',
  'wm.read',
  'chat.read',
  'chat.write',
  'settings.read',
  'settings.device',
  'settings.models',
  'passwords.read',
  'passwords.secret',
  'files.read',
  'files.write',
  'files.shares',
  'files.syncRules',
  'contacts.read',
  'contacts.write',
  'memory.read',
  'memory.write',
  'knowledge.read',
  'knowledge.propose',
  'knowledge.user',
  'browser',
  'desktop.look',
  'desktop.operate',
  'guardrails',
] as const

export type ActionScopeId = (typeof ACTION_SCOPE_IDS)[number]

export type ActionScope = {
  id: ActionScopeId
  /** i18n key `actions.scopes.<id>`. */
  titleKey: string
  description: string
}

const DESCRIPTIONS: Record<ActionScopeId, string> = {
  'wm.layout': 'Open, arrange and close windows, tabs and workspaces.',
  'wm.navigation': 'Open apps at a location and move through tab history.',
  'wm.read':
    'Read the open workspaces, windows and tabs, tab histories, apps and the action catalog.',
  'chat.read': 'Read conversations and messages.',
  'chat.write':
    'Start, rename and delete conversations, send messages, cancel replies.',
  'settings.read': 'Read current settings, never provider credentials.',
  'settings.device': 'Change device settings such as the device name.',
  'settings.models': 'Choose, download and delete models.',
  'passwords.read':
    'Search the titles, tags and folders of the password manager. Never usernames, addresses or secrets.',
  browser:
    'Open, read and operate web pages in the agent browser, only on the websites the user allowed (spec 065).',
  'passwords.secret':
    'Read one secret of an entry after the user confirms each time. Never the built-in agent (spec 021).',
  'files.read':
    "List, search and read files of this device and of the storages granted, never HaexVault's own data.",
  'files.write':
    'Create folders, copy, rename, move and delete files of this device and of the storages granted for writing.',
  'files.shares':
    'List, create and change file shares to contacts and take access away. Agents need a permission of their own (spec 056 US6).',
  'files.syncRules':
    'List sync rules with their status; create, change and delete them after the user confirms each time. Agents need a permission of their own (spec 061 US5).',
  'contacts.read':
    'Search and read contacts of the address book, as far as the user allowed.',
  'contacts.write':
    'Change names and values of contacts, as far as the user allowed; never groups or where a contact goes.',
  'memory.read':
    "Search and open the pages of the agents' shared memory (spec 097), as far as the agent profile allows.",
  'memory.write':
    "Add to, rewrite and remove pages of the agents' shared memory; never what a password manager holds.",
  'knowledge.read':
    'Ask and search the knowledge base of haex-brain, show where a claim comes from, check a quote against its source again, and list disagreements and viewpoints.',
  'knowledge.propose':
    'Offer claims with their sources to the knowledge base and list the proposals made.',
  'knowledge.user':
    "The user's decisions in the knowledge base: create a page, settle a disagreement, rate a source, keep a full copy. Asked for every call; never for agents outside haex-vault.",
  'desktop.look':
    'See the screen of this device and the windows on it, in every program (spec 126). Off until the user allows it.',
  'desktop.operate':
    'Operate pointer and keyboard of this device in every program (spec 126): everything the user can do there. Off until the user allows it.',
  guardrails:
    'Autonomy mode, delegate deny rules, provider connections, approvals and permission mode. Never callable by agents.',
}

export const ACTION_SCOPES: readonly ActionScope[] = ACTION_SCOPE_IDS.map(
  (id) => ({
    id,
    titleKey: `actions.scopes.${id}`,
    description: DESCRIPTIONS[id],
  }),
)
