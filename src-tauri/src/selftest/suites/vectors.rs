//! The suite `vectors`: the test vectors of encrypted folders, run on this platform (spec 048
//! T013, SC-010), so Windows, macOS and Android check them too.

use crate::files::encrypted::format::vectors;
use crate::selftest::suite::{Check, CheckFuture, Outcome, Progress, Suite};
use std::time::Duration;

/// Every check of `v1-vectors.json`, run here; `Ok` says how many passed.
pub fn run() -> Result<String, String> {
    vectors::check(vectors::V1).map(|count| format!("{count} checks passed"))
}

fn encrypted(progress: Progress) -> CheckFuture {
    Box::pin(async move {
        let blocking_progress = progress.clone();
        progress.step("running the encrypted-folder test vectors");
        match tokio::task::spawn_blocking(move || {
            blocking_progress.step("checking encrypted-folder vectors");
            run()
        })
        .await
        {
            Ok(Ok(detail)) => Outcome::PassedWithDetail { detail },
            Ok(Err(seen)) => Outcome::Failed {
                tried: "ran the test vectors of encrypted folders".to_owned(),
                seen,
            },
            Err(error) => Outcome::Failed {
                tried: "ran the test vectors of encrypted folders".to_owned(),
                seen: format!("the check stopped: {error}"),
            },
        }
    })
}

pub fn suite() -> Suite {
    Suite {
        id: "vectors",
        checks: vec![Check {
            id: "vectors.encrypted",
            name: "Test vectors of encrypted folders",
            depends_on: &[],
            deadline: Duration::from_secs(60),
            run: Box::new(encrypted),
        }],
    }
}
