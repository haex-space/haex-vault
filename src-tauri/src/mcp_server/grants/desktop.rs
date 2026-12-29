//! The rights group `desktop` of an agent profile (spec 126 FR-001 to FR-003): what an agent may do
//! with the screen, the pointer and the keyboard of the device.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The scope of the actions that only see the screen.
pub const DESKTOP_LOOK_SCOPE: &str = "desktop.look";
/// The scope of the actions that move the pointer, press and type.
pub const DESKTOP_OPERATE_SCOPE: &str = "desktop.operate";

/// How far an agent reaches on the screen. Each level includes the one before.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS,
)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum DesktopLevel {
    #[default]
    Off,
    Look,
    Operate,
}

impl DesktopLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Look => "look",
            Self::Operate => "operate",
        }
    }

    /// The stored level; one this build cannot read is [`Self::Off`].
    pub fn parse(value: &str) -> Self {
        match value {
            "look" => Self::Look,
            "operate" => Self::Operate,
            _ => Self::Off,
        }
    }

    pub fn is_off(&self) -> bool {
        *self == Self::Off
    }

    /// Whether the desktop scope `scope` is open; `None` for a scope of another group.
    pub(super) fn covers(self, scope: &str) -> Option<bool> {
        match scope {
            DESKTOP_LOOK_SCOPE => Some(self >= Self::Look),
            DESKTOP_OPERATE_SCOPE => Some(self >= Self::Operate),
            _ => None,
        }
    }
}
