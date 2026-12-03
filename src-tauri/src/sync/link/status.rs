//! What the user interface sees of a link (contracts/tauri-commands.md).
//! Payloads are structured data, never localized text.

use serde::Serialize;
use ts_rs::TS;

/// Where a link stands on the main device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum LinkingStage {
    /// The code is shown and nobody has entered it yet.
    CodeShown,
    /// A new device proved the code and waits for the user's answer.
    AwaitingConfirmation,
    /// The user said yes and the vault goes over to the new device.
    Transferring,
}

/// How far the snapshot of a link has come: `done` of `total`, in the size the pages are filled by
/// (`Change::wire_size`), so both devices count the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct LinkProgress {
    #[ts(type = "number")]
    pub done: u64,
    #[ts(type = "number")]
    pub total: u64,
}

impl LinkProgress {
    /// Whole percent, `100` for an empty snapshot; never more than `100`.
    pub fn percent(self) -> u8 {
        if self.total == 0 {
            return 100;
        }
        let percent = u128::from(self.done.min(self.total)) * 100 / u128::from(self.total);
        percent as u8
    }
}

/// The link in progress on a main device, `null` when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkingStatus {
    pub stage: LinkingStage,
    #[ts(optional)]
    pub new_device_name: Option<String>,
    /// While the vault goes over; `None` until the host knows how much there is.
    #[ts(optional)]
    pub progress: Option<LinkProgress>,
    /// The new device's endpoint id as hex, once it is connected: the key `connection_paths` lists
    /// its connection by (spec 106).
    #[ts(optional)]
    pub remote_id: Option<String>,
    /// The stable transfer id, for matching a paused link after a break.
    #[ts(optional)]
    pub link_id: Option<String>,
}

/// The code a main device shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct LinkCodeInfo {
    pub code: String,
    /// The text of the QR code and of the link to copy: the code, the vault's name and the servers
    /// (spec 085). Complete, never shortened.
    pub text: String,
    /// The QR code of `text`; `None` when the text is too long for a QR code that scans reliably
    /// (spec 085, research R7). The link to copy is complete either way.
    pub qr_svg: Option<String>,
    /// Milliseconds since the epoch.
    #[ts(type = "number")]
    pub expires_at: u64,
}

/// Why a join failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum LinkFailure {
    /// Nobody answered: the code ran out, was used already, or was never
    /// shown by a main device.
    Expired,
    Used,
    /// The main device did not accept the proof of the code.
    WrongCode,
    /// The user on the main device declined.
    Rejected,
    /// The two devices run versions that cannot sync (FR-029).
    Incompatible,
    ConnectionLost,
    /// A paused link cannot be continued: the main device refused three times in a row, the
    /// retention time ran out, or the two devices no longer fit (spec 106 FR-013). The person
    /// starts again with a new code.
    CannotContinue,
}

/// The join on the new installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LinkJoinState {
    Searching,
    /// Connected to the main device, which has not answered yet. `remote_id` is the main device's
    /// endpoint id as hex: the key `connection_paths` lists the connection by (spec 106).
    #[serde(rename_all = "camelCase")]
    WaitingForConfirmation {
        remote_id: String,
    },
    /// The snapshot arrives, `progress` of the way.
    #[serde(rename_all = "camelCase")]
    Transferring {
        progress: LinkProgress,
        remote_id: String,
    },
    /// The connection broke and the link waits to be continued (spec 106): `progress` is where it
    /// stopped, `reconnecting` says a try is running now. The vault stays, partly filled.
    #[serde(rename_all = "camelCase")]
    Paused {
        progress: LinkProgress,
        reconnecting: bool,
        remote_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Done {
        vault_name: String,
    },
    Failed {
        reason: LinkFailure,
    },
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
