//! Sharing a file from the chat only adds (spec 125 FR-003): the share, its name and every grant that
//! is there stay as they are.

use super::{add_reader, end_access, local_file};
use crate::files::local::OwnPlaces;
use crate::files::peer::test_support::Device;
use crate::files::share::manage::Here;
use crate::files::share::store::{get_share, grants_of, save_grant};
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

fn exists(anna: &Device, share: &str) -> bool {
    let share = share.to_owned();
    anna.db
        .read_blocking(move |q| Ok(get_share(q, &share)?))
        .expect("read")
        .is_some()
}

async fn end_for_ben(anna: &Device, share: &str, restricted: bool) -> Result<(), FilesErrorCode> {
    let own = OwnPlaces::new(vec![anna.own_place()]);
    let here = Here {
        db: &anna.db,
        device: &anna.uuid,
        own: &own,
        published_vault_restricted: restricted,
    };
    end_access(&here, share.to_owned(), hex(&BEN))
        .await
        .map_err(|error| error.code)
}

async fn give_carla(anna: &Device, share: &str) {
    let share = share.to_owned();
    anna.db
        .write(move |tx| {
            Ok(save_grant(
                tx,
                &share,
                &hex(&CARLA),
                FileShareLevel::Read,
                "2026-12-23T11:00:00.000Z",
            )?)
        })
        .await
        .expect("grant");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ending_the_last_access_removes_the_share() {
    let anna = Device::of(Member::genesis()).await;
    let film = anna.write("Urlaub.mp4", b"mp4");
    let id = share_with_ben(&anna, &film);

    assert_eq!(
        end_for_ben(&anna, &id, true).await,
        Err(FilesErrorCode::Blocked),
        "a published test vault changes no share"
    );
    assert!(exists(&anna, &id));

    assert_eq!(end_for_ben(&anna, &id, false).await, Ok(()));
    assert!(!exists(&anna, &id));
    assert_eq!(
        end_for_ben(&anna, &id, false).await,
        Ok(()),
        "ended twice, for instance on two devices"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_device_ends_the_access_and_leaves_the_share_to_the_serving_one() {
    let anna = Device::of(Member::genesis()).await;
    let film = anna.write("Urlaub.mp4", b"mp4");
    let id = share_with_ben(&anna, &film);
    let own = OwnPlaces::new(vec![anna.own_place()]);
    let elsewhere = Here {
        db: &anna.db,
        device: "00000000-0000-4000-8000-000000000001",
        own: &own,
        published_vault_restricted: false,
    };
    end_access(&elsewhere, id.clone(), hex(&BEN))
        .await
        .expect("end");
    assert!(levels(&anna, &id).is_empty());
    let share = anna
        .db
        .read_blocking(move |q| Ok(get_share(q, &id)?))
        .expect("read")
        .expect("the share stays");
    assert!(share.is_pending(), "the serving device has not seen it");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ending_an_access_keeps_the_share_for_the_others() {
    let anna = Device::of(Member::genesis()).await;
    let film = anna.write("Urlaub.mp4", b"mp4");
    let id = share_with_ben(&anna, &film);
    give_carla(&anna, &id).await;

    assert_eq!(end_for_ben(&anna, &id, false).await, Ok(()));
    assert_eq!(levels(&anna, &id), [(hex(&CARLA), FileShareLevel::Read)]);
}

/// Carla gets access while Ben's ends: whichever write comes first, a grant never stays without its
/// share.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_grant_given_at_the_same_time_never_loses_its_share() {
    for round in 0..10 {
        let anna = Device::of(Member::genesis()).await;
        let film = anna.write("Urlaub.mp4", b"mp4");
        let id = share_with_ben(&anna, &film);
        let share = id.clone();
        let own = OwnPlaces::new(vec![anna.own_place()]);
        let again = local_file(&own, &film.to_string_lossy()).expect("a file");
        let device = anna.uuid.clone();
        let give = anna.db.write(move |tx| {
            Ok(add_reader(
                tx,
                &device,
                &again,
                &hex(&CARLA),
                "2026-12-23T11:00:00.000Z",
            )?)
        });
        let (ended, given) = tokio::join!(end_for_ben(&anna, &share, false), give);
        assert_eq!(ended, Ok(()));
        assert_eq!(given.expect("grant"), id);
        assert!(exists(&anna, &id), "round {round}");
        assert_eq!(levels(&anna, &id), [(hex(&CARLA), FileShareLevel::Read)]);
    }
}
