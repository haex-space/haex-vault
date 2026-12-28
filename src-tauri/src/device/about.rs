//! Read-only platform and hardware details for the Settings → About view.

use serde::Serialize;
#[cfg(not(target_os = "android"))]
use sysinfo::Product;
use sysinfo::{Disks, System};
use tauri::AppHandle;
use ts_rs::TS;

/// A mounted disk's reported capacity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DeviceDiskCapacity {
    pub name: Option<String>,
    #[ts(type = "number")]
    pub total_bytes: u64,
}

/// Device and operating-system details that the current platform can report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DeviceAboutInfo {
    pub device_model: Option<String>,
    #[ts(type = "number | null")]
    pub memory_bytes: Option<u64>,
    pub processor: Option<String>,
    pub graphics_adapters: Vec<String>,
    pub disks: Vec<DeviceDiskCapacity>,
    pub operating_system: Option<String>,
    pub architecture: Option<String>,
    pub kernel_version: Option<String>,
    pub desktop_environment: Option<String>,
    pub window_system: Option<String>,
}

impl DeviceAboutInfo {
    /// Collects the information synchronously; callers should keep it off the async executor.
    pub fn current(app: &AppHandle) -> Self {
        let mut system = System::new();
        system.refresh_memory();
        system.refresh_cpu_all();

        let processor = system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim())
            .filter(|name| !name.is_empty())
            .map(str::to_owned);

        let disks = Disks::new_with_refreshed_list()
            .list()
            .iter()
            .filter(|disk| disk.total_space() > 0)
            .map(|disk| {
                let name = disk.name().to_string_lossy().trim().to_owned();
                DeviceDiskCapacity {
                    name: (!name.is_empty()).then_some(name),
                    total_bytes: disk.total_space(),
                }
            })
            .collect();

        Self {
            device_model: device_model(app),
            memory_bytes: (system.total_memory() > 0).then_some(system.total_memory()),
            processor,
            graphics_adapters: crate::hardware::graphics_adapter_names(),
            disks,
            operating_system: System::long_os_version().filter(|value| !value.trim().is_empty()),
            architecture: Some(std::env::consts::ARCH.to_owned()),
            kernel_version: System::kernel_version().filter(|value| !value.trim().is_empty()),
            desktop_environment: desktop_environment(),
            window_system: window_system(),
        }
    }
}

#[cfg(target_os = "android")]
fn device_model(app: &AppHandle) -> Option<String> {
    use tauri_plugin_haex_android::HaexAndroidExt;

    app.haex_android().device_model()
}

#[cfg(not(target_os = "android"))]
fn device_model(_: &AppHandle) -> Option<String> {
    Product::name()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

#[cfg(target_os = "linux")]
fn desktop_environment() -> Option<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

#[cfg(not(target_os = "linux"))]
fn desktop_environment() -> Option<String> {
    None
}

#[cfg(target_os = "linux")]
fn window_system() -> Option<String> {
    std::env::var("XDG_SESSION_TYPE")
        .ok()
        .map(|value| match value.trim().to_ascii_lowercase().as_str() {
            "wayland" => "Wayland".to_owned(),
            "x11" => "X11".to_owned(),
            _ => value.trim().to_owned(),
        })
        .filter(|value| !value.is_empty())
        .or_else(|| {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                Some("Wayland".to_owned())
            } else if std::env::var_os("DISPLAY").is_some() {
                Some("X11".to_owned())
            } else {
                None
            }
        })
}

#[cfg(not(target_os = "linux"))]
fn window_system() -> Option<String> {
    None
}
