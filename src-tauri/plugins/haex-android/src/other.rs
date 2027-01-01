//! Every platform but Android: nothing to do.

use std::marker::PhantomData;

use tauri::plugin::PluginApi;
use tauri::{AppHandle, Runtime};

use crate::contacts::{ApplyResult, Op, PhoneAccount, PhoneGroup, RawData, RawIndex, UNAVAILABLE};

pub fn init<R: Runtime>(_app: &AppHandle<R>, _api: PluginApi<R, ()>) -> HaexAndroid<R> {
    HaexAndroid(PhantomData)
}

/// Stand-in with the same methods as the Android side; each does nothing.
pub struct HaexAndroid<R: Runtime>(PhantomData<fn() -> R>);

impl<R: Runtime> HaexAndroid<R> {
    /// Addresses of document providers exist only on Android.
    pub fn display_name(&self, _uri: &str) -> Option<String> {
        None
    }

    /// The system takes no space at the window's edges here.
    pub fn watch_insets(
        &self,
        _on_change: impl Fn(crate::Insets) + Send + Sync + 'static,
    ) -> Result<(), String> {
        Ok(())
    }

    /// The network changes the sync notices by itself here.
    pub fn watch_network(
        &self,
        _on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<(), String> {
        Ok(())
    }

    /// No other app shares files to haex-vault through the share sheet here.
    pub fn watch_shared_files(
        &self,
        _on_file: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Nothing is pinned to a home screen here.
    pub fn pin_shortcut_supported(&self) -> bool {
        false
    }

    /// See [`HaexAndroid::pin_shortcut_supported`]: refused here.
    pub fn pin_pass_shortcut(&self, _id: &str, _label: &str) -> Result<(), String> {
        Err("unsupported".to_owned())
    }

    /// See [`HaexAndroid::share_file`]: refused here.
    pub fn share_file(&self, _path: &std::path::Path, _mime: &str) -> Result<(), String> {
        Err("unsupported".to_owned())
    }

    /// The host name is the device's name here.
    pub fn device_name(&self) -> Option<String> {
        None
    }

    /// Desktop systems ask for no permission of their own here; the system decides on its own.
    pub fn check_permission(
        &self,
        _permission: crate::Permission,
    ) -> Result<crate::PermissionState, String> {
        Ok(crate::PermissionState::Granted)
    }

    /// As [`HaexAndroid::check_permission`]: nothing to ask here.
    pub fn request_permission(
        &self,
        _permission: crate::Permission,
    ) -> Result<crate::PermissionState, String> {
        Ok(crate::PermissionState::Granted)
    }

    /// No system here has one of these permissions.
    pub fn permission_known(&self, _permission: crate::Permission) -> Result<bool, String> {
        Ok(false)
    }

    /// No system here has a gesture that leaves the app.
    pub fn leave_app(&self) -> Result<(), String> {
        Ok(())
    }

    /// The system has no page per app here.
    pub fn open_app_settings(&self) -> Result<(), String> {
        Err("unsupported".to_owned())
    }

    /// Every file the system lets the user reach is reachable here.
    pub fn all_files_access(&self) -> Result<bool, String> {
        Ok(true)
    }

    /// As [`HaexAndroid::all_files_access`].
    pub fn all_files_state(&self) -> Result<crate::PermissionState, String> {
        Ok(crate::PermissionState::Granted)
    }

    /// As [`HaexAndroid::all_files_access`]: nothing to ask here.
    pub fn request_all_files_access(&self) -> Result<(), String> {
        Ok(())
    }

    /// The phone's address book exists only on Android (spec 051).
    pub fn contacts_accounts(&self) -> Result<Vec<PhoneAccount>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// As [`HaexAndroid::contacts_accounts`].
    pub fn contacts_index(&self, _after_id: i64, _limit: u32) -> Result<Vec<RawIndex>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// As [`HaexAndroid::contacts_accounts`].
    pub fn contacts_read(&self, _ids: &[i64]) -> Result<Vec<RawData>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// As [`HaexAndroid::contacts_accounts`].
    pub fn contacts_apply(&self, _ops: &[Op]) -> Result<ApplyResult, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// As [`HaexAndroid::contacts_accounts`].
    pub fn contacts_photo_read(&self, _id: i64) -> Result<Option<String>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// As [`HaexAndroid::contacts_accounts`].
    pub fn contacts_photo_write(
        &self,
        _id: i64,
        _jpeg_base64: &str,
    ) -> Result<Option<i64>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// As [`HaexAndroid::contacts_accounts`].
    pub fn contacts_groups(
        &self,
        _account_type: &str,
        _account_name: &str,
    ) -> Result<Vec<PhoneGroup>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    /// Screen capture protection exists only on Android.
    pub fn set_secure(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }

    /// The brightness is the system's on every platform but Android (spec 092, FR-008).
    pub fn set_screen_bright(&self, _on: bool) -> Result<(), String> {
        Ok(())
    }

    /// Keeping the screen on is left to the Screen Wake Lock API of the webview off Android.
    pub fn set_keep_screen_on(&self, _on: bool) -> Result<(), String> {
        Ok(())
    }
}
