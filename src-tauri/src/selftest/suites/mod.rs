//! The suites that ship with the app (spec 111 R6). The runner walks them in the order of [`all`].

pub mod platform;
pub mod vectors;

use super::suite::Suite;

#[cfg(test)]
#[path = "platform_tests.rs"]
mod platform_tests;

/// What the suites need from the running app.
#[derive(Default, Clone)]
pub struct Env {
    /// The all-files permission, `Some` only on Android.
    pub all_files_access: Option<platform::AllFilesAccess>,
}

/// Every suite of the app, in the order they run.
pub fn all(env: &Env) -> Vec<Suite> {
    vec![
        platform::suite(env.all_files_access.clone()),
        vectors::suite(),
    ]
}
