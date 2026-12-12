use super::*;

#[tokio::test]
async fn a_base_with_or_without_a_trailing_slash_serves_the_hash() {
    for base in ["https://blobs.test/", "https://blobs.test/blob"] {
        let store = InMemoryBlobStore::new();
        store.set_url_base(base);
        let ciphertext = b"ciphertext".to_vec();
        let sha256 = sha256_hex(&ciphertext);
        let url = store
            .put("server-a", &sha256, ciphertext.clone())
            .await
            .expect("the put");
        assert_eq!(url, format!("{}/{sha256}", base.trim_end_matches('/')));
        assert_eq!(store.download(&url), Some(ciphertext));
    }
}
