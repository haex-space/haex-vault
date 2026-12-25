//! What only the tests and the everyday measurement (feature `everyday-eval`) need of the
//! extension fixture.

use super::FixtureExtension;

impl FixtureExtension {
    /// The same tools in an extension called `name` with the title `title`.
    pub(crate) fn renamed(self, name: &str, title: &str) -> Self {
        Self {
            name: name.to_owned(),
            title: title.to_owned(),
            ..self
        }
    }
}
