//! The Android side: a handle to `HaexAndroidPlugin.kt`.

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{PluginApi, PluginHandle};
use tauri::{AppHandle, Runtime};

use std::collections::HashMap;

use crate::contacts::{ApplyResult, Op, PhoneAccount, PhoneGroup, RawData, RawIndex};
use crate::{ask_in_turn, Insets, Permission, PermissionState};

const PLUGIN_IDENTIFIER: &str = "space.haex.vault.android";

pub fn init<R: Runtime>(
    _app: &AppHandle<R>,
    api: PluginApi<R, ()>,
) -> Result<HaexAndroid<R>, Box<dyn std::error::Error>> {
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "HaexAndroidPlugin")?;
    Ok(HaexAndroid(handle))
}

/// The registered Kotlin plugin.
pub struct HaexAndroid<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct UriArgs<'a> {
    uri: &'a str,
}

#[derive(Deserialize)]
struct DisplayName {
    name: Option<String>,
}

#[derive(Serialize)]
struct SecureArgs {
    enabled: bool,
}

#[derive(Serialize)]
struct ScreenArgs {
    on: bool,
}

#[derive(Serialize)]
struct InsetsArgs {
    channel: Channel,
}

#[derive(Serialize)]
struct NetworkArgs {
    channel: Channel,
}

#[derive(Serialize)]
struct SharedFilesArgs {
    channel: Channel,
}

#[derive(Serialize)]
struct ShareFileArgs<'a> {
    path: &'a str,
    mime: &'a str,
}

#[derive(Serialize)]
struct ShortcutArgs<'a> {
    id: &'a str,
    label: &'a str,
}

#[derive(Deserialize)]
struct ShortcutSupport {
    supported: bool,
}

#[derive(Deserialize)]
struct DeviceName {
    name: Option<String>,
}

#[derive(Deserialize)]
struct AllFilesAccess {
    granted: bool,
    page: bool,
}

#[derive(Serialize)]
struct PermissionKnownArgs {
    permission: &'static str,
}

#[derive(Deserialize)]
struct PermissionKnown {
    known: bool,
}

#[derive(Deserialize)]
struct SettingsOpened {
    opened: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexArgs {
    after_id: i64,
    limit: u32,
}

#[derive(Serialize)]
struct ReadArgs<'a> {
    ids: &'a [i64],
}

#[derive(Serialize)]
struct ApplyArgs<'a> {
    ops: &'a [Op],
}

#[derive(Serialize)]
struct PhotoArgs {
    id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Photo {
    jpeg_base64: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PhotoWriteArgs<'a> {
    id: i64,
    jpeg_base64: &'a str,
}

#[derive(Deserialize)]
struct Written {
    version: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupsArgs<'a> {
    account_type: &'a str,
    account_name: &'a str,
}

#[derive(Deserialize)]
struct Rows<T> {
    rows: Vec<T>,
}

#[derive(Serialize)]
struct PermissionArgs {
    permissions: [&'static str; 1],
}

impl<R: Runtime> HaexAndroid<R> {
    /// The name a document provider shows for a `content://` address; `None` if it names none.
    pub fn display_name(&self, uri: &str) -> Option<String> {
        self.0
            .run_mobile_plugin::<DisplayName>("displayName", UriArgs { uri })
            .ok()?
            .name
    }

    /// Calls `on_change` with the insets now and on every change (FR-011, FR-012).
    pub fn watch_insets(
        &self,
        on_change: impl Fn(Insets) + Send + Sync + 'static,
    ) -> Result<(), String> {
        let channel = Channel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                match serde_json::from_str::<Insets>(&json) {
                    Ok(insets) => on_change(insets),
                    Err(error) => log::warn!("insets: {error}"),
                }
            }
            Ok(())
        });
        self.0
            .run_mobile_plugin::<()>("watchInsets", InsetsArgs { channel })
            .map_err(|error| error.to_string())
    }

    /// Calls `on_change` whenever the device moves to another network (FR-019).
    pub fn watch_network(
        &self,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<(), String> {
        let channel = Channel::new(move |_| {
            on_change();
            Ok(())
        });
        self.0
            .run_mobile_plugin::<()>("watchNetwork", NetworkArgs { channel })
            .map_err(|error| error.to_string())
    }

    /// Calls `on_file` with the JSON of each copy of a file another app shared to haex-vault (spec 092,
    /// FR-037): `{ path, name, mime }`. The files shared before this is called (a cold start by a
    /// share) are reported at once.
    pub fn watch_shared_files(
        &self,
        on_file: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<(), String> {
        let channel = Channel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                on_file(json);
            }
            Ok(())
        });
        self.0
            .run_mobile_plugin::<()>("watchSharedFiles", SharedFilesArgs { channel })
            .map_err(|error| error.to_string())
    }

    /// Whether the launcher can pin a shortcut (spec 092, FR-038); `false` if it cannot or the
    /// plugin does not answer.
    pub fn pin_shortcut_supported(&self) -> bool {
        self.0
            .run_mobile_plugin::<ShortcutSupport>("pinShortcutSupported", ())
            .is_ok_and(|answer| answer.supported)
    }

    /// Asks the launcher to pin a shortcut with `label` that opens `haex-vault://pass/<id>`; the
    /// system asks the person to confirm. No code and no title go into it (FR-038).
    pub fn pin_pass_shortcut(&self, id: &str, label: &str) -> Result<(), String> {
        self.0
            .run_mobile_plugin::<()>("pinPassShortcut", ShortcutArgs { id, label })
            .map_err(|error| error.to_string())
    }

    /// Offers the file at `path` (a copy in the diagnostic log folder of the app's cache, spec 098)
    /// to the system's share sheet. The Kotlin side refuses any other file.
    pub fn share_file(&self, path: &std::path::Path, mime: &str) -> Result<(), String> {
        let path = path.to_str().ok_or("the path is not text")?;
        self.0
            .run_mobile_plugin::<()>("shareFile", ShareFileArgs { path, mime })
            .map_err(|error| error.to_string())
    }

    /// The name the person gave the phone, else its model (research R10).
    pub fn device_name(&self) -> Option<String> {
        self.0
            .run_mobile_plugin::<DeviceName>("deviceName", ())
            .ok()?
            .name
    }

    /// The model of the phone, never the name the person gave it.
    pub fn device_model(&self) -> Option<String> {
        self.0
            .run_mobile_plugin::<DeviceName>("deviceModel", ())
            .ok()?
            .name
    }

    /// The state of `permission` without asking.
    pub fn check_permission(&self, permission: Permission) -> Result<PermissionState, String> {
        let states = self
            .0
            .run_mobile_plugin::<HashMap<String, PermissionState>>("checkPermissions", ())
            .map_err(|error| error.to_string())?;
        state_of(states, permission)
    }

    /// Asks the person for `permission` unless it was decided before; blocks until they answer.
    /// Waits for another open permission question first ([`ask_in_turn`]).
    pub fn request_permission(&self, permission: Permission) -> Result<PermissionState, String> {
        ask_in_turn(
            || self.check_permission(permission),
            |state| state != PermissionState::Granted,
            || {
                let states = self
                    .0
                    .run_mobile_plugin::<HashMap<String, PermissionState>>(
                        "requestPermissions",
                        PermissionArgs {
                            permissions: [permission.alias()],
                        },
                    )
                    .map_err(|error| error.to_string())?;
                state_of(states, permission)
            },
        )
    }

    /// Whether this system has `permission` at all (spec 106 FR-024, spec 127 FR-010).
    pub fn permission_known(&self, permission: Permission) -> Result<bool, String> {
        self.0
            .run_mobile_plugin::<PermissionKnown>(
                "permissionKnown",
                PermissionKnownArgs {
                    permission: permission.alias(),
                },
            )
            .map(|answer| answer.known)
            .map_err(|error| error.to_string())
    }

    /// Puts the app in the background without ending it (spec 127, research R12).
    pub fn leave_app(&self) -> Result<(), String> {
        self.0
            .run_mobile_plugin::<()>("leaveApp", ())
            .map_err(|error| error.to_string())
    }

    /// Opens haex-vault's page in the system's settings; the person comes back by themselves.
    pub fn open_app_settings(&self) -> Result<(), String> {
        self.0
            .run_mobile_plugin::<()>("openAppSettings", ())
            .map_err(|error| error.to_string())
    }

    /// Whether haex-vault may read and write the shared storage (spec 044 FR-039).
    pub fn all_files_access(&self) -> Result<bool, String> {
        self.0
            .run_mobile_plugin::<AllFilesAccess>("allFilesAccess", ())
            .map(|access| access.granted)
            .map_err(|error| error.to_string())
    }

    /// The same as a permission's state (spec 127). From API 30 on a page of the system decides, not
    /// a question, and the way to it is always open: not granted reads as `Prompt`.
    pub fn all_files_state(&self) -> Result<PermissionState, String> {
        let access = self
            .0
            .run_mobile_plugin::<AllFilesAccess>("allFilesAccess", ())
            .map_err(|error| error.to_string())?;
        if access.granted {
            Ok(PermissionState::Granted)
        } else if access.page {
            Ok(PermissionState::Prompt)
        } else {
            self.check_permission(Permission::Storage)
        }
    }

    /// Leads the person to "Zugriff auf alle Dateien" in the system's settings (API 30 on), or asks
    /// for the storage permission before API 30 and blocks until they answer. From the settings
    /// they come back by themselves; the window checks again then.
    pub fn request_all_files_access(&self) -> Result<(), String> {
        let opened = self
            .0
            .run_mobile_plugin::<SettingsOpened>("requestAllFilesAccess", ())
            .map_err(|error| error.to_string())?
            .opened;
        if !opened {
            self.request_permission(Permission::Storage)?;
        }
        Ok(())
    }

    /// The accounts of the phone's address book (spec 051, contracts/android-plugin.md).
    pub fn contacts_accounts(&self) -> Result<Vec<PhoneAccount>, String> {
        self.0
            .run_mobile_plugin::<Rows<PhoneAccount>>("contactsAccounts", ())
            .map(|rows| rows.rows)
            .map_err(|error| error.to_string())
    }

    /// The next page of the raw contacts with an id above `after_id`, deleted ones included.
    pub fn contacts_index(&self, after_id: i64, limit: u32) -> Result<Vec<RawIndex>, String> {
        self.0
            .run_mobile_plugin::<Rows<RawIndex>>("contactsIndex", IndexArgs { after_id, limit })
            .map(|rows| rows.rows)
            .map_err(|error| error.to_string())
    }

    /// The data rows of these raw contacts (at most 200).
    pub fn contacts_read(&self, ids: &[i64]) -> Result<Vec<RawData>, String> {
        self.0
            .run_mobile_plugin::<Rows<RawData>>("contactsRead", ReadArgs { ids })
            .map(|rows| rows.rows)
            .map_err(|error| error.to_string())
    }

    /// Applies the ops as one batch (at most 400).
    pub fn contacts_apply(&self, ops: &[Op]) -> Result<ApplyResult, String> {
        self.0
            .run_mobile_plugin::<ApplyResult>("contactsApply", ApplyArgs { ops })
            .map_err(|error| error.to_string())
    }

    /// The large photo of a raw contact as base64 JPEG, else its thumbnail; `None` without one.
    pub fn contacts_photo_read(&self, id: i64) -> Result<Option<String>, String> {
        self.0
            .run_mobile_plugin::<Photo>("contactsPhotoRead", PhotoArgs { id })
            .map(|photo| photo.jpeg_base64)
            .map_err(|error| error.to_string())
    }

    /// Writes the large photo of a raw contact; answers the raw contact's version afterwards.
    pub fn contacts_photo_write(&self, id: i64, jpeg_base64: &str) -> Result<Option<i64>, String> {
        self.0
            .run_mobile_plugin::<Written>("contactsPhotoWrite", PhotoWriteArgs { id, jpeg_base64 })
            .map(|written| written.version)
            .map_err(|error| error.to_string())
    }

    /// The groups of an account that are not deleted.
    pub fn contacts_groups(
        &self,
        account_type: &str,
        account_name: &str,
    ) -> Result<Vec<PhoneGroup>, String> {
        self.0
            .run_mobile_plugin::<Rows<PhoneGroup>>(
                "contactsGroups",
                GroupsArgs {
                    account_type,
                    account_name,
                },
            )
            .map(|rows| rows.rows)
            .map_err(|error| error.to_string())
    }

    /// Hides the window from screenshots, screen recordings and the recent apps view (FR-011a).
    pub fn set_secure(&self, enabled: bool) -> Result<(), String> {
        self.0
            .run_mobile_plugin::<()>("setSecure", SecureArgs { enabled })
            .map_err(|error| error.to_string())
    }

    /// Full window brightness while a code is shown large; off returns it to the system (spec 092).
    pub fn set_screen_bright(&self, on: bool) -> Result<(), String> {
        self.0
            .run_mobile_plugin::<()>("setScreenBright", ScreenArgs { on })
            .map_err(|error| error.to_string())
    }

    /// Keeps the screen on while a code is shown large (spec 092).
    pub fn set_keep_screen_on(&self, on: bool) -> Result<(), String> {
        self.0
            .run_mobile_plugin::<()>("setKeepScreenOn", ScreenArgs { on })
            .map_err(|error| error.to_string())
    }
}

fn state_of(
    mut states: HashMap<String, PermissionState>,
    permission: Permission,
) -> Result<PermissionState, String> {
    states
        .remove(permission.alias())
        .ok_or_else(|| format!("no state for the permission {}", permission.alias()))
}
