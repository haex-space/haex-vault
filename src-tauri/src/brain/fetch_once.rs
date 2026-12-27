//! A fetch that asks each thing once. A proposal that goes in without the model after all reads the
//! sources the intake already read, and the real port refuses a host asked again right away
//! (FR-088). It lives for one proposal.

use std::cell::RefCell;
use std::collections::HashMap;

use brain_core::ids::RepositoryPath;
use brain_core::ports::{FetchPort, Fetched, PortResult};

/// Keeps what `port` answered; a failure is not kept.
pub struct FetchOnce<'a> {
    port: &'a dyn FetchPort,
    fetched: RefCell<HashMap<String, Fetched>>,
    revisions: RefCell<HashMap<String, Vec<String>>>,
}

impl<'a> FetchOnce<'a> {
    pub fn new(port: &'a dyn FetchPort) -> Self {
        Self {
            port,
            fetched: RefCell::default(),
            revisions: RefCell::default(),
        }
    }
}

fn once<T: Clone>(
    kept: &RefCell<HashMap<String, T>>,
    key: String,
    ask: impl FnOnce() -> PortResult<T>,
) -> PortResult<T> {
    if let Some(found) = kept.borrow().get(&key) {
        return Ok(found.clone());
    }
    let answer = ask()?;
    kept.borrow_mut().insert(key, answer.clone());
    Ok(answer)
}

impl FetchPort for FetchOnce<'_> {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        once(&self.fetched, locator.to_owned(), || {
            self.port.fetch(locator)
        })
    }

    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>> {
        once(&self.revisions, locator.to_owned(), || {
            self.port.list_revisions(locator)
        })
    }

    fn fetch_file_at_revision(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> PortResult<Fetched> {
        let key = format!("{repository}\0{revision}\0{}", path.as_str());
        once(&self.fetched, key, || {
            self.port.fetch_file_at_revision(repository, revision, path)
        })
    }
}
