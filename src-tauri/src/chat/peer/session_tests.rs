//! The session of the open vault ends with its delivery, however that ends.

use super::*;
use crate::chat::peer::test_support::ChatDevice;

fn session() -> Arc<Session> {
    Session::new(ChatDevice::genesis(&[]).me.clone())
}

#[tokio::test]
async fn an_aborted_delivery_leaves_no_session_behind() {
    let registry = Arc::new(PeerRegistry::default());
    let published = registry.publish(session());
    let delivery = tokio::spawn(async move {
        let _published = published;
        std::future::pending::<()>().await;
    });
    tokio::task::yield_now().await;
    assert!(registry.get().is_some());

    delivery.abort();
    assert!(delivery.await.is_err_and(|error| error.is_cancelled()));

    assert!(registry.get().is_none());
}

#[tokio::test]
async fn an_ending_delivery_keeps_the_session_that_replaced_its_own() {
    let registry = Arc::new(PeerRegistry::default());
    let first = registry.publish(session());
    let next = session();
    let _second = registry.publish(Arc::clone(&next));

    drop(first);

    assert!(registry.get().is_some_and(|now| Arc::ptr_eq(&now, &next)));
}
