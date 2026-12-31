//! Agents and encrypted folders on the device (spec 048 US7, FR-050, T079): the raw directory is
//! blocked and never listed, a folder shows opaque until granted, by its real name it is not
//! found, its grant is asked for by its opaque name, and paths into it never mix with ordinary
//! device paths in one call.

use serde_json::{json, Value};

use super::prompt::{FilesAgentAnswer, FilesAgentChoice};
use super::test_env::{names, Scene};
use crate::chat::tools::agent_task::{within, AgentTask};
use crate::files::access::Locality;
use crate::files::encrypted::device_scene::DeviceScene;

const SECRETS: [&str; 4] = ["Unterlagen", "notiz", "Strom", ".hxef"];

fn assert_secret_free(what: &str, text: &str) {
    for secret in SECRETS {
        assert!(!text.contains(secret), "{what} names {secret}: {text}");
    }
}

fn at(scene: &Scene, rel: &str) -> String {
    scene.root.join(rel).to_string_lossy().into_owned()
}

fn task() -> AgentTask {
    AgentTask {
        id: "turn-1".to_owned(),
        model: "qwen3-4b".to_owned(),
        locality: Locality::Local,
        provider: None,
        subject: None,
    }
}

/// The path of the one encrypted folder of a listing.
fn opaque(listed: &Value) -> String {
    listed["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["encrypted"] == json!(true))
        .and_then(|entry| entry["path"].as_str())
        .unwrap()
        .to_owned()
}

fn on_device(path: &str) -> Value {
    json!({ "source": "device", "path": path })
}

/// `device` with "Unterlagen" (holding `notiz.txt`) and an ordinary `offen.txt`.
async fn with_folder(device: DeviceScene) -> (DeviceScene, String) {
    let raw = device.with_folder().await;
    std::fs::write(device.home.path().join("offen.txt"), "offen").unwrap();
    (device, raw)
}

#[tokio::test(flavor = "multi_thread")]
async fn on_the_device_an_agent_reaches_an_encrypted_folder_only_with_its_grant() {
    reaches_only_with_its_grant(DeviceScene::new()).await;
}

/// On Windows the device's storage is its drive, whose storage paths are not the device paths:
/// the agent still names everything by its device path.
#[tokio::test(flavor = "multi_thread")]
async fn on_a_drive_an_agent_reaches_an_encrypted_folder_by_device_paths() {
    reaches_only_with_its_grant(DeviceScene::on_drive()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_folder_holding_an_encrypted_folder_needs_that_folders_grant() {
    let (device, raw) = with_folder(DeviceScene::new()).await;
    let scene = Scene::over_device(&device, None);
    let home = scene.root.to_string_lossy().into_owned();

    let refused = scene
        .run(
            "files.delete",
            json!({ "source": "device", "paths": [home] }),
        )
        .await
        .expect_err("refused");

    assert_eq!(refused.code, "files_not_granted");
    assert!(scene.root.join(raw).join("h").exists());
}

/// A move with "replace" merges two folders: an encrypted folder beside what it replaces stays as
/// it is and needs no grant.
#[tokio::test(flavor = "multi_thread")]
async fn a_replacing_move_needs_a_grant_only_for_what_it_replaces() {
    let (device, raw) = with_folder(DeviceScene::new()).await;
    let scene = Scene::over_device(&device, None);
    let from = scene.root.join("von").join(scene.root.file_name().unwrap());
    std::fs::create_dir_all(&from).unwrap();
    std::fs::write(from.join("offen.txt"), "neu").unwrap();

    let replaced = super::nested::replaced_folders(&from, &scene.root);
    assert!(replaced.is_empty(), "{replaced:?}");

    // A file takes the place of the whole folder.
    let replaced = super::nested::replaced_folders(&from.join("offen.txt"), &scene.root);
    assert_eq!(replaced, std::slice::from_ref(&scene.root));

    // The encrypted folder's own directory is replaced, never merged into.
    std::fs::create_dir_all(from.join(&raw)).unwrap();
    let replaced = super::nested::replaced_folders(&from, &scene.root);
    assert_eq!(replaced, [scene.root.join(&raw)]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_link_to_a_folder_with_an_encrypted_one_is_deleted_without_its_grant() {
    let (device, raw) = with_folder(DeviceScene::new()).await;
    let scene = Scene::over_device(&device, None);
    let (inside, link) = (scene.root.join("ordner"), scene.root.join("link"));
    std::fs::create_dir(&inside).unwrap();
    std::fs::rename(scene.root.join(&raw), inside.join(&raw)).unwrap();
    std::os::unix::fs::symlink(&inside, &link).unwrap();

    scene
        .run(
            "files.delete",
            json!({ "source": "device", "paths": [at(&scene, "link")] }),
        )
        .await
        .expect("only the link goes");

    assert!(std::fs::symlink_metadata(&link).is_err());
    assert!(inside.join(&raw).join("h").exists());
}

async fn reaches_only_with_its_grant(device: DeviceScene) {
    let (device, raw) = with_folder(device).await;
    let read = FilesAgentAnswer {
        choice: FilesAgentChoice::Read,
        remember: false,
        also_cloud: true,
    };
    let scene = Scene::over_device(&device, Some(read));
    let home = scene.root.to_string_lossy().into_owned();

    // The listing: the ordinary file, and the folder opaque, nothing of its name or raw directory.
    let top = scene.run("files.list", on_device(&home)).await.unwrap();
    assert_eq!(
        names(&top, "entries"),
        ["offen.txt", "verschlüsselter Ordner 1"]
    );
    assert_secret_free("the list", &top.to_string());
    let hidden = opaque(&top);

    // By its real name or its raw directory: refused, and nobody is asked.
    for (action, path) in [
        ("files.list", at(&scene, "Unterlagen")),
        ("files.read", at(&scene, "Unterlagen/notiz.txt")),
        ("files.list", at(&scene, &raw)),
        ("files.read", at(&scene, &format!("{raw}/h"))),
    ] {
        let error = scene
            .run(action, on_device(&path))
            .await
            .expect_err("refused");
        assert_secret_free(action, &format!("{} {}", error.code, error.message));
    }
    assert_eq!(scene.asked(), 0);

    // By its opaque name the agent asks; with "read" it lists and reads the folder.
    assert!(hidden.starts_with(&home), "{hidden}");
    let inside = scene.run("files.list", on_device(&hidden)).await.unwrap();
    assert_eq!(names(&inside, "entries"), ["notiz.txt"]);
    assert_eq!(scene.asked(), 1);
    let note = scene
        .run("files.read", on_device(&format!("{hidden}/notiz.txt")))
        .await
        .unwrap();
    assert!(note.to_string().contains("Strom"), "{note}");

    // Reading was granted, writing not; and the paths of one call never mix.
    let error = scene
        .run(
            "files.delete",
            json!({ "source": "device", "paths": [format!("{hidden}/notiz.txt")] }),
        )
        .await
        .expect_err("read only");
    assert!(error.code.starts_with("files_"), "{error:?}");
    let error = scene
        .run(
            "files.delete",
            json!({
                "source": "device",
                "paths": [at(&scene, "offen.txt"), format!("{hidden}/notiz.txt")],
            }),
        )
        .await
        .expect_err("mixed");
    assert_eq!(error.code, "invalid_input");
    assert!(scene.root.join("offen.txt").exists());

    // In a task the answer holds: the folder answers by device paths, which lead back to it.
    within(task(), async {
        let top = scene.run("files.list", on_device(&home)).await.unwrap();
        let hidden = opaque(&top);
        let inside = scene.run("files.list", on_device(&hidden)).await.unwrap();
        let listed = inside["entries"][0]["path"].as_str().unwrap().to_owned();
        assert_eq!(listed, at(&scene, "Unterlagen/notiz.txt"));
        let stat = scene.run("files.stat", on_device(&listed)).await.unwrap();
        assert_eq!(stat["path"], json!(listed));
        let found = scene
            .run(
                "files.search",
                json!({ "source": "device", "path": at(&scene, "Unterlagen"), "query": "notiz" }),
            )
            .await
            .unwrap();
        assert_eq!(found["hits"][0]["path"], json!(listed));
    })
    .await;
}
