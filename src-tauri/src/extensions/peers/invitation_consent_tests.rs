//! Invitations of contacts in the consent register (spec 126 T020).

use uuid::Uuid;

use super::super::tests::{asked_n, raw_invite};
use super::super::Answered;
use crate::consent::{self, Asker, Decided, OpenQuestion};
use crate::extensions::peers::test_scene::Scene;

/// The register is one per process: every test has invitation ids of its own.
fn question(invite: u8) -> Option<OpenQuestion> {
    let id = Uuid::from_bytes([invite; 16]).to_string();
    consent::register()
        .questions()
        .into_iter()
        .find(|open| open.id == id)
}

async fn open_question(invite: u8) -> OpenQuestion {
    for _ in 0..500 {
        if let Some(open) = question(invite) {
            return open;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the invitation is not in the register");
}

/// The prompt that was answered drops its question on a thread of its own.
async fn question_closed(invite: u8) {
    for _ in 0..500 {
        if question(invite).is_none() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the question is still open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_yes_of_the_register_is_the_answer_of_the_prompt() {
    let scene = Scene::start().await;
    let (_connection, _send, _recv) = raw_invite(&scene.a, &scene.b1, [0xc1; 16], b"{}").await;
    asked_n(&scene.b1, 1).await;
    let open = open_question(0xc1).await;
    assert!(matches!(open.facts.asker, Asker::Contact(_)));

    assert_eq!(consent::register().decide(&open.id, true), Decided::Taken);

    question_closed(0xc1).await;
    assert_eq!(
        scene
            .b1
            .host
            .peers
            .answer_invitation(Uuid::from_bytes([0xc1; 16]), false),
        Answered::Gone
    );
    scene.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_of_the_prompt_closes_the_question() {
    let scene = Scene::start().await;
    let (_connection, _send, _recv) = raw_invite(&scene.a, &scene.b1, [0xc2; 16], b"{}").await;
    asked_n(&scene.b1, 1).await;
    let open = open_question(0xc2).await;

    scene
        .b1
        .host
        .peers
        .answer_invitation(Uuid::from_bytes([0xc2; 16]), false);

    question_closed(0xc2).await;
    assert_eq!(consent::register().decide(&open.id, true), Decided::TooLate);
    scene.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_question_goes_when_the_inviting_side_leaves() {
    let scene = Scene::start().await;
    let (connection, _send, _recv) = raw_invite(&scene.a, &scene.b1, [0xc3; 16], b"{}").await;
    asked_n(&scene.b1, 1).await;
    open_question(0xc3).await;

    connection.close(0u32.into(), b"");

    for _ in 0..500 {
        if question(0xc3).is_none() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(question(0xc3).is_none());
    scene.shutdown().await;
}
