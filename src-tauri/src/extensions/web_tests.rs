// The tests change limits rows directly to set up a state.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use haex_crdt::rusqlite::params;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::extensions::bridge::dispatch::{call, Emit};
use crate::extensions::commands::permissions::{set, PermissionSetArgs};
use crate::extensions::host::{Desktop, ExtensionHost};
use crate::extensions::registry::effective::effective_bundle;
use crate::extensions::registry::install::install;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::VaultGate;

#[path = "web_opening_addresses_tests.rs"]
mod opening_addresses;
#[path = "web_redirects_tests.rs"]
mod redirects;
#[path = "web_requests_tests.rs"]
mod requests;

struct Silent;

impl Emit for Silent {
    fn emit(&self, _event: &str, _payload: Value) {}
}

#[derive(Default)]
struct Opened(Mutex<Vec<String>>);

impl Desktop for Opened {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(url.to_owned());
        Ok(())
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    ctx: Arc<CallContext>,
    opened: Arc<Opened>,
}

fn setup() -> Setup {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_bundles/good-minimal.xt"),
    )
    .unwrap();
    let extension = install(&vault, &bytes, vec![], false, device, 1)
        .unwrap()
        .ids
        .extension_id;
    let bundle = vault
        .read_blocking(move |q| effective_bundle(q, extension).map_err(Into::into))
        .unwrap()
        .unwrap()
        .bundle_id;
    let host = Arc::new(ExtensionHost::default());
    let opened = Arc::new(Opened::default());
    host.set_desktop(Arc::clone(&opened) as Arc<dyn Desktop>);
    Setup {
        _dir: dir,
        rt: tokio::runtime::Runtime::new().unwrap(),
        ctx: Arc::new(CallContext {
            db: vault,
            session: host.frames.open(extension, bundle, "tab"),
            host,
            device,
            backend_deadline: None,
            emitter: Arc::new(Silent),
        }),
        opened,
    }
}

impl Setup {
    fn server(&self) -> MockServer {
        self.rt.block_on(MockServer::start())
    }

    fn mount(&self, server: &MockServer, mock: Mock) {
        self.rt.block_on(mock.mount(server));
    }

    /// Calls `method` as the frame would: on a blocking thread of the runtime.
    fn call(&self, method: &str, params: Value) -> Result<Value, BridgeError> {
        let ctx = Arc::clone(&self.ctx);
        let method = method.to_owned();
        self.rt
            .block_on(self.rt.spawn_blocking(move || call(&ctx, &method, &params)))
            .unwrap()
    }

    fn fetch(&self, params: Value) -> Result<Value, BridgeError> {
        self.call("extension_web_fetch", params)
    }

    fn grant(&self, action: &str, target: &str, status: &str) {
        set(
            &self.ctx.db,
            self.ctx.device,
            PermissionSetArgs {
                extension_id: self.ctx.session.extension_id.to_string(),
                kind: "web".into(),
                action: action.into(),
                target: target.into(),
                status: status.into(),
                replaces: None,
            },
            2,
        )
        .unwrap();
    }

    /// Grants every method on everything below `server`.
    fn grant_server(&self, server: &MockServer) {
        self.grant("*", &format!("{}/*", server.uri()), "granted");
    }

    fn received(&self, server: &MockServer) -> Vec<wiremock::Request> {
        self.rt
            .block_on(server.received_requests())
            .unwrap_or_default()
    }
}

fn decoded(answer: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(answer["body"].as_str().unwrap())
        .unwrap()
}

fn code(result: Result<Value, BridgeError>) -> u16 {
    result.map_or_else(|e| e.code.as_u16(), |_| 0)
}

fn redirect(to: &str, status: u16) -> ResponseTemplate {
    ResponseTemplate::new(status).insert_header("location", to)
}
