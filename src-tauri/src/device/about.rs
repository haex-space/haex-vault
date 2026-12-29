//! Read-only platform and hardware details for the Settings → About view.

use std::collections::HashSet;
use std::path::Path;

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

/// The platforms whose mount lists differ in what counts as a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiskPlatform {
    Linux,
    Android,
    Apple,
    Windows,
}

impl DiskPlatform {
    fn current() -> Self {
        if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_vendor = "apple") {
            Self::Apple
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// One entry of the operating system's mount list.
struct MountedDisk<'a> {
    name: String,
    mount_point: &'a Path,
    total_bytes: u64,
}

/// Turns the mount list into one entry per disk. A mount list is not a disk list: Linux names a
/// device once per btrfs subvolume or bind mount and also lists FUSE and overlay mounts, whose
/// source can name a user and a server; Android lists dozens of system and APEX images.
fn select_disks<'a>(
    platform: DiskPlatform,
    mounts: impl IntoIterator<Item = MountedDisk<'a>>,
) -> Vec<DeviceDiskCapacity> {
    let mut seen = HashSet::new();
    mounts
        .into_iter()
        .filter(|disk| disk.total_bytes > 0)
        .filter(|disk| match platform {
            DiskPlatform::Android => disk.mount_point == Path::new("/data"),
            DiskPlatform::Linux => {
                let block_device = disk.name.starts_with("/dev/")
                    && !disk.name.starts_with("/dev/loop")
                    && disk.name != "/dev/fuse";
                // A root without a block device (ZFS, a container) is still the disk in use.
                block_device || disk.mount_point == Path::new("/")
            }
            DiskPlatform::Apple | DiskPlatform::Windows => true,
        })
        // Windows lists each volume once, and two of them may share a label and a size.
        .filter(|disk| {
            platform == DiskPlatform::Windows
                || disk.name.is_empty()
                || seen.insert(disk.name.clone())
        })
        .map(|disk| DeviceDiskCapacity {
            // Android's device-mapper name tells the person nothing.
            name: (platform != DiskPlatform::Android && !disk.name.is_empty()).then_some(disk.name),
            total_bytes: disk.total_bytes,
        })
        .collect()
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

        let mounts = Disks::new_with_refreshed_list();
        let disks = select_disks(
            DiskPlatform::current(),
            mounts.list().iter().map(|disk| MountedDisk {
                name: disk.name().to_string_lossy().trim().to_owned(),
                mount_point: disk.mount_point(),
                total_bytes: disk.total_space(),
            }),
        );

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

fn desktop_environment() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    first_usable(
        ["XDG_CURRENT_DESKTOP", "DESKTOP_SESSION"]
            .into_iter()
            .map(|key| std::env::var(key).ok()),
    )
}

/// The first value that is there and not blank, without its surrounding spaces.
fn first_usable(candidates: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    candidates
        .into_iter()
        .flatten()
        .map(|value| value.trim().to_owned())
        .find(|value| !value.is_empty())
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

#[cfg(test)]
#[path = "about_tests.rs"]
mod tests;
