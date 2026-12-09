//! What only the tests need of `builtin`: helpers that are no part of the app.

use super::*;

/// The raw bytes of a bundled pack, for the tests.
pub fn zip_bytes(name: BuiltinSet) -> &'static [u8] {
    match name {
        BuiltinSet::Lucide => &[],
        BuiltinSet::Phosphor => PHOSPHOR_ZIP,
        BuiltinSet::Material => MATERIAL_ZIP,
        BuiltinSet::Thesvg => THESVG_ZIP,
    }
}
