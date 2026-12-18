//! What "KI → Wissensbasis" receives and sends for the knowledge-base settings (haex-brain T069).

use std::collections::BTreeMap;

use brain_core::claim::ClaimType;
use brain_core::freshness::FreshnessPolicy;
use brain_core::settings::Settings;

use super::{KnowledgeSettings, KnowledgeSettingsView};

#[test]
fn the_window_starts_from_the_defaults_of_brain_core() {
    let view = KnowledgeSettingsView::of(Settings::default());

    assert_eq!(Settings::from(view.settings), Settings::default());
}

#[test]
fn the_settings_cross_the_window_unchanged() {
    let settings = Settings {
        permitted_sources: vec!["https://example.org".to_owned()],
        max_revision_attempts: 5,
        archive_report_max_age_days: 7,
        freshness: BTreeMap::from([(ClaimType::Event, 400)]),
    };

    let sent = serde_json::to_value(KnowledgeSettings::from(settings.clone())).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({
            "permittedSources": ["https://example.org"],
            "maxRevisionAttempts": 5,
            "archiveReportMaxAgeDays": 7,
            "freshness": { "event": 400 },
        })
    );
    let back: KnowledgeSettings = serde_json::from_value(sent).unwrap();
    assert_eq!(Settings::from(back), settings);
}

#[test]
fn an_unknown_claim_type_is_refused() {
    let sent = serde_json::json!({
        "permittedSources": [],
        "maxRevisionAttempts": 3,
        "archiveReportMaxAgeDays": 30,
        "freshness": { "rumour": 30 },
    });

    assert!(serde_json::from_value::<KnowledgeSettings>(sent).is_err());
}

#[test]
fn every_claim_type_comes_with_the_validity_of_the_built_in_policy() {
    let policy = FreshnessPolicy::builtin().unwrap();
    let overridden = Settings {
        freshness: BTreeMap::from([(ClaimType::Opinion, 10)]),
        ..Settings::default()
    };

    let view = KnowledgeSettingsView::of(overridden);

    let listed: Vec<_> = view
        .claim_types
        .iter()
        .map(|c| (c.claim_type.as_str(), c.default_days))
        .collect();
    let expected: Vec<_> = ClaimType::ALL
        .iter()
        .map(|ty| (ty.as_str(), policy.validity_days(*ty, &Settings::default())))
        .collect();
    assert_eq!(listed, expected, "the default, not the override");
    assert_eq!(view.settings.freshness.get(&ClaimType::Opinion), Some(&10));
}
