//! Sharing a file from the chat only adds (spec 125 FR-003): the share, its name and every grant that
//! is there stay as they are.

use super::{add_reader, local_file};
use crate::files::local::OwnPlaces;
use crate::files::peer::test_support::Device;
use crate::files::share::store::{get_share, grants_of};
use crate::files::share::{FileShareItemKind, FileShareLevel};
use crate::files::FilesErrorCode;
use crate::sync::keys::hex;
use crate::sync::test_support::Member;

const BEN: [u8; 32] = [0xb2; 32];
const CARLA: [u8; 32] = [0xc3; 32];

/// Shares `path` of `anna` with Ben through [`add_reader`]; answers the share's id.
fn share_with_ben(anna: &Device, path: &std::path::Path) -> String {
    let own = OwnPlaces::new(vec![anna.own_place()]);
    let file = local_file(&own, &path.to_string_lossy()).expect("a file");
    let device = anna.uuid.clone();
    anna.db
        .write_blocking(move |tx| {
            Ok(add_reader(
                tx,
                &device,
                &file,
                &hex(&BEN),
                "2026-12-23T10:00:00.000Z",
            )?)
        })
        .expect("share")
}

fn levels(anna: &Device, share: &str) -> Vec<(String, FileShareLevel)> {
    let share = share.to_owned();
    anna.db
        .read_blocking(move |q| Ok(grants_of(q, &share)?))
        .expect("grants")
        .into_iter()
        .map(|grant| (grant.vault_pubkey, grant.level))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_without_a_share_gets_one_for_reading() {
    let anna = Device::of(Member::genesis()).await;
    let film = anna.write("Filme/Urlaub.mp4", b"mp4");
    let id = share_with_ben(&anna, &film);
    let row = {
        let id = id.clone();
        anna.db
            .read_blocking(move |q| Ok(get_share(q, &id)?))
            .expect("read")
            .expect("share")
    };
    assert_eq!(row.name, "Urlaub.mp4");
    assert_eq!(row.item_kind, FileShareItemKind::File);
    assert!(!row.is_pending(), "this device serves it itself");
    assert_eq!(levels(&anna, &id), [(hex(&BEN), FileShareLevel::Read)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_existing_share_keeps_its_name_its_grants_and_a_higher_level() {
    let anna = Device::of(Member::genesis()).await;
    let film = anna.write("Filme/Urlaub.mp4", b"mp4");
    let id = anna.share(&film, FileShareItemKind::File, "Unser Urlaub");
    anna.grant(&id, BEN, FileShareLevel::ReadWrite);
    anna.grant(&id, CARLA, FileShareLevel::Read);

    assert_eq!(share_with_ben(&anna, &film), id, "one share per file");
    assert_eq!(
        levels(&anna, &id),
        [
            (hex(&BEN), FileShareLevel::ReadWrite),
            (hex(&CARLA), FileShareLevel::Read)
        ]
    );
    let row = anna
        .db
        .read_blocking(move |q| Ok(get_share(q, &id)?))
        .expect("read")
        .expect("share");
    assert_eq!(row.name, "Unser Urlaub");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_a_missing_file_and_haex_vaults_own_data_are_refused() {
    let anna = Device::of(Member::genesis()).await;
    anna.write("Filme/Urlaub.mp4", b"mp4");
    anna.write("haex-own/vault.db", b"db");
    let own = OwnPlaces::new(vec![anna.own_place()]);
    for (path, code) in [
        ("Filme", FilesErrorCode::InvalidPath),
        ("Filme/fehlt.mp4", FilesErrorCode::NotFound),
        ("haex-own/vault.db", FilesErrorCode::HaexOwned),
    ] {
        let refused = local_file(&own, &anna.root().join(path).to_string_lossy());
        assert_eq!(refused.map_err(|error| error.code), Err(code), "{path}");
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_socket_and_a_path_no_contact_can_ask_for_are_refused() {
    let anna = Device::of(Member::genesis()).await;
    let own = OwnPlaces::new(vec![anna.own_place()]);
    let strange = anna.write("a\\b/film.mp4", b"mp4");
    let socket = anna.root().join("s");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).expect("socket");
    for path in [strange, socket] {
        let refused = local_file(&own, &path.to_string_lossy());
        assert_eq!(
            refused.map_err(|error| error.code),
            Err(FilesErrorCode::Unsupported),
            "{path:?}"
        );
    }
}
