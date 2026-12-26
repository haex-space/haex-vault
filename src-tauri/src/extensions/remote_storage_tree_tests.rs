use std::time::Duration;

use tokio::time::Instant;

use super::clashes;
use crate::remote_storage::test_support::{access, FakeStore};

#[tokio::test]
async fn a_file_key_that_names_a_folder_clashes() {
    let store = FakeStore::new();
    store.insert("b", "photos/a.jpg", b"a");
    let deadline = Instant::now() + Duration::from_secs(5);
    let access = access("b");
    assert!(clashes(&store, &access, "photos", deadline)
        .await
        .expect("list"));
    assert!(!clashes(&store, &access, "photos/a.jpg", deadline)
        .await
        .expect("list"));
}
