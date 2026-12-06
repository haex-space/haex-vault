//! The guard of every deletion (spec 112 R7). A deletion starts here: [`authorize`] looks the kind up in
//! the registry and refuses a protected or unknown one before any other code of a deletion runs. No
//! function of this module takes a table name or a path; a deletion works on a kind, so there is no
//! route that reaches the data of a protected kind.

use std::fmt;

use super::registry::{class_of, scope_of};
use super::{Class, KindId, Scope};

/// Why a deletion was refused. Nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The id names no kind.
    NotFound(String),
    /// The kind is protected: deleting it would break the app or its encryption.
    Protected(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "there is no kind of device data called {id}"),
            Self::Protected(id) => write!(f, "{id} is protected and cannot be deleted"),
        }
    }
}

impl std::error::Error for Refusal {}

/// A kind that may be deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clearable {
    pub kind: KindId,
    pub scope: Scope,
}

/// The first line of every deletion: the kind must exist and be clearable.
pub fn authorize(id: &str) -> Result<Clearable, Refusal> {
    let kind = KindId::new(id);
    match class_of(&kind) {
        None => Err(Refusal::NotFound(id.to_owned())),
        Some(Class::Protected) => Err(Refusal::Protected(id.to_owned())),
        Some(Class::Clearable) => {
            let scope = scope_of(&kind).ok_or_else(|| Refusal::NotFound(id.to_owned()))?;
            Ok(Clearable { kind, scope })
        }
    }
}
