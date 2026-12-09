//! What only the tests need of `signature`: helpers that are no part of the app.

use super::*;

/// The embedded certificates, DER, for the test that all of them parse.
pub(in super::super) fn embedded() -> (Vec<&'static [u8]>, Vec<&'static [u8]>) {
    (ROOTS.to_vec(), INTERMEDIATES.to_vec())
}
