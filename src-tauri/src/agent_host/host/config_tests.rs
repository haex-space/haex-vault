use super::HostConfig;
use crate::agent_host::protocol::limits::{DEFAULT_SKEW_TOLERANCE_MS, DEFAULT_START_VALIDITY_MS};
use crate::agent_host::protocol::seal::PeerKey;

#[test]
fn a_new_host_accepts_nobody_and_knows_no_project() {
    let config = HostConfig::new(3);
    assert!(!config.is_accepted(&PeerKey([1; 32])));
    assert_eq!(config.controllers().count(), 0);
    assert_eq!(config.project_dir("git:example.org/a/b"), None);
    assert!(!config.knows_agent("claude"));
}

#[test]
fn only_a_listed_agent_is_known() {
    let config = HostConfig::new(3).with_agent("claude");
    assert!(config.knows_agent("claude"));
    assert!(!config.knows_agent("codex"));
    assert!(!config.knows_agent("/usr/bin/claude"));
}

#[test]
fn only_a_listed_controller_is_accepted() {
    let config = HostConfig::new(3).accept_controller(PeerKey([1; 32]));
    assert!(config.is_accepted(&PeerKey([1; 32])));
    assert!(!config.is_accepted(&PeerKey([2; 32])));
}

#[test]
fn a_project_identity_resolves_to_its_folder_and_an_unknown_one_to_nothing() {
    let config = HostConfig::new(3).with_project("git:example.org/a/b", "/work/b");
    assert_eq!(
        config.project_dir("git:example.org/a/b"),
        Some(std::path::Path::new("/work/b"))
    );
    assert_eq!(config.project_dir("git:example.org/a/other"), None);
    assert_eq!(
        config.project_dir("/work/b"),
        None,
        "a folder is not an identity"
    );
}

#[test]
fn the_start_validity_defaults_to_ten_minutes_and_can_be_set() {
    let config = HostConfig::new(3);
    assert_eq!(config.start_validity_ms(), DEFAULT_START_VALIDITY_MS);
    assert_eq!(DEFAULT_START_VALIDITY_MS, 10 * 60 * 1000);
    assert_eq!(
        config.with_start_validity_ms(60_000).start_validity_ms(),
        60_000
    );
}

#[test]
fn the_limit_of_parallel_sessions_is_what_was_configured() {
    assert_eq!(HostConfig::new(2).max_parallel_sessions(), 2);
}

#[test]
fn the_policy_takes_the_skew_tolerance_of_the_store_and_the_start_validity_of_the_config() {
    let policy = HostConfig::new(3)
        .with_start_validity_ms(60_000)
        .policy(DEFAULT_SKEW_TOLERANCE_MS);
    assert_eq!(policy.start_validity_ms, 60_000);
    assert_eq!(policy.skew_tolerance_ms, DEFAULT_SKEW_TOLERANCE_MS);
}
