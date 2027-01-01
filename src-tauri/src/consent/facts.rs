//! What a question is about, as far as HaexVault itself has to word it (spec 126 FR-030).

/// One per kind of question; each has its own wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConsentKind {
    /// A tool call of a conversation that waits for approval.
    ToolCall,
    /// An extension asks for a permission.
    ExtensionPermission,
    /// A contact invites the user to an extension.
    PeerInvitation,
    /// An extension lets HaexVault ask a yes or no in the extension's own words.
    ExtensionConfirm,
    /// An extension wants to add, change, test or remove a storage.
    ExtensionStorage,
    /// A job's model failed and another one has to be chosen.
    ModelReplacement,
    MessageRequest,
    /// A copy of the vault file asks to join the vault.
    DeviceAdmission,
    /// A new device that proved the code asks to be linked.
    DeviceLink,
    BrowserSite,
    BrowserAction,
    BrowserSubmit,
    BrowserRequest,
    BrowserNewTab,
    BrowserTakeover,
    BrowserDownload,
    BrowserFill,
    BrowserEntryFill,
    BrowserNewCredentials,
    BrowserSwitchOn,
    /// A client of the browser bridge wants to connect.
    BridgeConnect,
    BridgeWrite,
    PasskeyCreate,
    PasskeyUse,
    AgentRegistration,
    AgentCall,
    /// An agent writes to the shared memory. The window shows the whole text beside it.
    MemoryWrite,
    StorageAccess,
    FolderAccess,
    ContactsAccess,
    FileShare,
    ContactShare,
    /// An agent wants to see the screen (spec 126).
    DesktopSession,
    SyncRuleCreate,
    SyncRuleUpdate,
    SyncRuleDelete,
}

/// Who asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asker {
    /// An agent HaexVault knows by its id.
    Agent(String),
    /// Only the name it gives itself, never checked.
    Claimed(String),
    /// The model of the user's conversation with this id.
    Conversation(uuid::Uuid),
    /// A contact, by the name the address book of this vault has for them.
    Contact(String),
}

/// How long a plain yes holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lasts {
    Once,
    /// Until the asker's running task ends.
    Task,
    /// Until the session of the asker or of the vault ends.
    Session,
    /// Until the user takes it back.
    Always,
}

/// Whether a yes can be taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Reversible,
    /// Something is deleted, or leaves HaexVault.
    ForGood,
}

/// `Debug` is for tests; the texts are the user's and belong in no log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub kind: ConsentKind,
    pub asker: Asker,
    pub lasts: Lasts,
    pub effect: Effect,
    /// The id of the action or tool that waits.
    pub action: Option<String>,
    /// What it is about: a website, a share, an entry.
    pub target: Option<String>,
    /// An access that allows changes too, not only reading.
    pub writes: bool,
    /// Who gets something: contacts, or the model that reads a folder.
    pub to: Vec<String>,
    /// Others the answer reaches too, such as extensions that use a removed storage.
    pub affects: Vec<String>,
    /// The asker's own words, to be marked as such.
    pub claim: Option<String>,
}

impl Facts {
    pub fn new(kind: ConsentKind, asker: Asker, lasts: Lasts, effect: Effect) -> Self {
        Self {
            kind,
            asker,
            lasts,
            effect,
            action: None,
            target: None,
            writes: false,
            to: Vec::new(),
            affects: Vec::new(),
            claim: None,
        }
    }
}

impl Facts {
    /// Whether the window of this question can show entries, usernames, addresses or tags of the
    /// password manager (spec 126 FR-017). Every kind is named, so a new one has to be placed.
    pub fn names_passwords(&self) -> bool {
        use ConsentKind::*;
        match self.kind {
            // The entries to pick from, or the values a page is sent.
            BrowserFill
            | BrowserEntryFill
            | BrowserNewCredentials
            | BrowserSubmit
            | BrowserRequest
            | PasskeyCreate
            | PasskeyUse
            | ExtensionStorage => true,
            // Tags to choose the scope from, or the ones a profile is limited to.
            BridgeConnect | BridgeWrite | AgentRegistration => true,
            // Title and text are the extension's own and may name a login.
            ExtensionConfirm => true,
            // A call or a permission of the password manager shows what it is about.
            ToolCall | AgentCall | ExtensionPermission => {
                self.action.as_deref().is_some_and(|action| {
                    action.starts_with("passwords") || action.starts_with("wallet")
                })
            }
            MessageRequest | PeerInvitation | ModelReplacement | DeviceAdmission | DeviceLink
            | BrowserSite | BrowserAction | BrowserNewTab | BrowserTakeover | BrowserDownload
            | BrowserSwitchOn | MemoryWrite | StorageAccess | FolderAccess | ContactsAccess
            | FileShare | ContactShare | DesktopSession | SyncRuleCreate | SyncRuleUpdate
            | SyncRuleDelete => false,
        }
    }
}
