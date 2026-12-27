//! The bridge lets go of the vault when it closes: a kept `VaultDb` holds the close to its limit.

use std::time::Duration;

use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};
use tauri::{AppHandle, Manager};

use super::*;
use crate::state::ActiveInstanceHandle;
use crate::sync::test_support::Device;
use crate::vault_gate::{DrainOutcome, VaultGate};

/// An app whose open vault is the one of `device`.
fn app(device: &Device) -> AppHandle<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Directories(AppDirectoryOverrides {
            local_data: Some(device.dir().to_path_buf()),
            ..Default::default()
        }));
    let app = mock_builder()
        .manage(AppState::new(VaultGate::new()))
        .manage(BrowserBridge::default())
        .build(context)
        .expect("mock app")
        .handle()
        .clone();
    app.state::<AppState>()
        .install(
            ActiveInstanceHandle {
                name: "Tresor".to_owned(),
                database: device.database(),
            },
            || Ok(()),
        )
        .expect("install the test vault");
    app
}

/// Turned on in the settings after the vault opened, so the start finds it off.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_bridge_does_not_hold_the_close_to_its_limit() {
    let device = Device::new();
    let app = app(&device);
    let (state, bridge) = (app.state::<AppState>(), app.state::<BrowserBridge>());
    start_for_active_instance(&app, &state);
    let vault = commands::OpenVault {
        device: uuid::Uuid::new_v4(),
        path: device.dir().join("vault.db"),
    };
    let settings = BridgeSettings {
        enabled: true,
        port: 0,
    };
    bridge.apply(&state, vault, settings).await;
    assert!(bridge.core().await.is_some(), "the bridge runs");

    let outcome = state
        .gate()
        .drain_with(Duration::from_secs(5), Duration::from_secs(6))
        .await;

    assert_eq!(outcome, DrainOutcome::Drained);
}
