//! The permitted sources as the window handles them (spec 130 US2): the shipped suggestions of
//! haex-brain (its FR-114) and why an address is no pattern (its FR-113). The vault keeps no list
//! and no matching rule of its own.

use brain_sources::catalog::Catalog;
use brain_sources::pattern::{AddressPattern, PatternError};
use serde::Serialize;
use ts_rs::TS;

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;

/// Why an address cannot be permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SourceRefusal {
    Blank,
    Unreadable,
    MisplacedWildcard,
    PublicSuffix,
}

impl From<PatternError> for SourceRefusal {
    fn from(error: PatternError) -> Self {
        match error {
            PatternError::Blank => Self::Blank,
            PatternError::Unreadable => Self::Unreadable,
            PatternError::MisplacedWildcard => Self::MisplacedWildcard,
            PatternError::PublicSuffix => Self::PublicSuffix,
        }
    }
}

/// `None` when `address` can be permitted.
pub fn refusal(address: &str) -> Option<SourceRefusal> {
    AddressPattern::parse(address).err().map(Into::into)
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SuggestedSource {
    pub name: String,
    pub address: String,
    pub language: String,
    pub publisher_kind: String,
    /// `None` when no license is verified.
    pub license: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SourceTopic {
    pub id: String,
    pub name_de: String,
    pub name_en: String,
    pub sources: Vec<SuggestedSource>,
}

/// The suggestions by topic. They permit nothing until the user adds them.
pub fn suggestions() -> Vec<SourceTopic> {
    Catalog::builtin()
        .topics
        .iter()
        .map(|topic| SourceTopic {
            id: topic.id.clone(),
            name_de: topic.name_de.clone(),
            name_en: topic.name_en.clone(),
            sources: topic
                .sources
                .iter()
                .map(|source| SuggestedSource {
                    name: source.name.clone(),
                    address: source.address.clone(),
                    language: source.language.clone(),
                    publisher_kind: source.publisher_kind.clone(),
                    license: source.license.clone(),
                })
                .collect(),
        })
        .collect()
}
