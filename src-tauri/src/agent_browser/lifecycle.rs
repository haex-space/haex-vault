//! Starting the browser, watching it for an unexpected end and stopping it in order.

use super::cdp::{browser, Connection, Event};
use super::downloads::Claims;
use super::error::{BrowserError, Result};
use super::process::Launch;
use super::{dns, process};
use super::{save, AgentBrowser, Running, StartConfig, CLOSE_GRACE};
use crate::vault_gate::VaultGate;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;

impl AgentBrowser {
    pub(super) async fn start(&self, config: StartConfig) -> Result<Running> {
        if config.gate.as_ref().is_some_and(VaultGate::is_closing) {
            return Err(BrowserError::VaultClosed);
        }
        let zip = match config.store.load().await {
            Ok(zip) => {
                self.set_profile_problem(None);
                zip
            }
            Err(error) => {
                log::warn!("agent browser: starting with an empty profile: {error}");
                self.set_profile_problem(Some(error.to_string()));
                None
            }
        };
        let has_saved_profile = zip.is_some();
        let workdir = config.workdir.clone();
        let prepared = tokio::task::spawn_blocking(move || workdir.prepare(zip.as_deref()))
            .await
            .map_err(|e| BrowserError::Profile(e.to_string()))?;
        if let Err(error) = prepared {
            if !has_saved_profile {
                return Err(error);
            }
            // The empty profile of this run must not replace the one that did not unpack.
            config.store.keep_stored();
            let workdir = config.workdir.clone();
            tokio::task::spawn_blocking(move || workdir.prepare(None))
                .await
                .map_err(|e| BrowserError::Profile(e.to_string()))??;
            self.set_profile_problem(Some(error.to_string()));
        }
        // The choice of FR-048 goes into the profile; a browser that could not be told does not
        // start, since it would look names up otherwise than the user chose.
        if let Err(error) = dns::apply(&config.workdir.profile(), &config.dns) {
            let _ = config.workdir.remove();
            return Err(error);
        }
        let launch = Launch {
            executable: config.executable.clone(),
            workdir: config.workdir.profile(),
            downloads: config.workdir.downloads(),
            headless: config.headless,
        };
        let launched = match process::launch(config.os, &launch, self.claim()).await {
            Ok(launched) => launched,
            Err(error) => {
                let _ = config.workdir.remove();
                return Err(error);
            }
        };
        let launched_events = launched.events;
        let process = Arc::new(launched.process);
        let child = config
            .gate
            .as_ref()
            .map(|gate| gate.children().register(process.pid()));
        let run = Running {
            connection: launched.connection,
            process,
            workdir: config.workdir,
            store: Arc::new(config.store),
            product: launched.product,
            ending: Arc::new(AtomicBool::new(false)),
            _child: child,
        };
        self.watch(&run);
        tokio::spawn(refuse_unclaimed(
            Arc::clone(&run.connection),
            launched_events,
            self.download_claims(),
            run.workdir.downloads(),
        ));
        if let Some(watch) = self.filter_watch() {
            let connection = Arc::clone(&run.connection);
            tokio::spawn(async move { watch.cover_existing(&connection).await });
        }
        // ponytail: the profile is saved inside the close window of the vault (1 s before tasks
        // are aborted, spec 013). Ceiling: a large profile that takes longer is not saved on this
        // close; the one of the last orderly end (idle end, window closed) stays. Upgrade path:
        // save after each session as well.
        if let Some(gate) = config.gate {
            let browser = self.clone();
            let token = gate.token();
            if gate
                .spawn(async move {
                    token.cancelled().await;
                    if let Err(error) = browser.stop().await {
                        log::warn!("agent browser: ending with the vault: {error}");
                    }
                })
                .is_err()
            {
                run.ending.store(true, Ordering::SeqCst);
                run.process.kill();
                let _ = tokio::time::timeout(CLOSE_GRACE, run.process.wait()).await;
                run.connection.close();
                let workdir = run.workdir.clone();
                let _ = tokio::task::spawn_blocking(move || workdir.remove()).await;
                return Err(BrowserError::VaultClosed);
            }
        }
        Ok(run)
    }

    /// Saves the profile when the browser ends by itself in order (the user closed its window),
    /// and removes the working directory however it ended (contracts/agent-browser.md "Ende").
    pub(super) fn watch(&self, run: &Running) {
        let (process, ending, workdir, store, browser) = (
            Arc::clone(&run.process),
            Arc::clone(&run.ending),
            run.workdir.clone(),
            Arc::clone(&run.store),
            self.clone(),
        );
        tokio::spawn(async move {
            let success = process.wait().await;
            if ending.load(Ordering::SeqCst) {
                return;
            }
            // Serialize profile persistence and cleanup with `ensure`: after an unexpected exit it
            // may be starting a replacement that uses the same working directory.
            let mut running = browser.shared.running.lock().await;
            if !running
                .as_ref()
                .is_some_and(|run| Arc::ptr_eq(&run.process, &process))
                || ending.load(Ordering::SeqCst)
            {
                return;
            }
            if success {
                if let Err(error) = save(&workdir, &store).await {
                    log::warn!("agent browser: saving the profile: {error}");
                }
            } else {
                log::warn!("agent browser: the browser ended unexpectedly");
            }
            let _ = tokio::task::spawn_blocking(move || workdir.remove()).await;
            *running = None;
        });
    }

    /// Ends the browser in order: `Browser.close`, after [`CLOSE_GRACE`] the process, then the
    /// profile is saved and the working directory removed. Nothing runs: nothing to do. A browser
    /// that did not end in order saves nothing: the profile of the last orderly end stays, and the
    /// error says why.
    pub async fn stop(&self) -> Result<()> {
        let mut running = self.shared.running.lock().await;
        let Some(run) = running.take() else {
            return Ok(());
        };
        run.ending.store(true, Ordering::SeqCst);
        let closed = tokio::time::timeout(CLOSE_GRACE, async {
            let _ = browser::close(&run.connection).await;
            run.process.wait().await
        })
        .await;
        if closed.is_err() {
            run.process.kill();
        }
        run.connection.close();
        // A browser that had to be killed or ended with an error may have left its files half
        // written, so they are not saved.
        let saved = match closed {
            Ok(true) => save(&run.workdir, &run.store).await,
            Ok(false) => Err(BrowserError::Profile(
                "the browser ended with an error; the last saved profile stays".to_owned(),
            )),
            Err(_) => Err(BrowserError::Profile(format!(
                "the browser did not end within {} seconds; the last saved profile stays",
                CLOSE_GRACE.as_secs()
            ))),
        };
        let workdir = run.workdir.clone();
        let _ = tokio::task::spawn_blocking(move || workdir.remove()).await;
        saved
    }
}

/// Cancels every download no running `browser.download` call takes (research R11): a page cannot
/// fill the disk with a download nobody asked for. Ends with the connection.
async fn refuse_unclaimed(
    connection: Arc<Connection>,
    mut events: UnboundedReceiver<Event>,
    claims: Arc<Claims>,
    downloads_dir: PathBuf,
) {
    let mut refused = HashSet::new();
    while let Some(event) = events.recv().await {
        let params = &event.params;
        match event.method.as_str() {
            "Browser.downloadWillBegin" => {
                let (Some(guid), Some(frame)) =
                    (params["guid"].as_str(), params["frameId"].as_str())
                else {
                    continue;
                };
                if claims.wanted(guid, frame, event.sequence) {
                    continue;
                }
                refused.insert(guid.to_owned());
                log::info!("agent browser: cancelled a download no browser.download call started");
                let connection = Arc::clone(&connection);
                let guid = guid.to_owned();
                tokio::spawn(async move {
                    for attempt in 0..3 {
                        match browser::cancel_download(&connection, &guid).await {
                            Ok(()) => return,
                            Err(error) if attempt < 2 => {
                                log::warn!(
                                    "agent browser: cancelling unclaimed download {guid}, retrying: {error}"
                                );
                                tokio::time::sleep(std::time::Duration::from_millis(
                                    100 * (attempt + 1),
                                ))
                                .await;
                            }
                            Err(error) => {
                                log::warn!(
                                    "agent browser: cancelling unclaimed download {guid} failed: {error}"
                                );
                            }
                        }
                    }
                });
            }
            "Browser.downloadProgress" => {
                let Some(guid) = params["guid"].as_str() else {
                    continue;
                };
                let state = params["state"].as_str();
                if !matches!(state, Some("completed" | "canceled")) || !refused.contains(guid) {
                    continue;
                }
                let guid_path = PathBuf::from(guid);
                if guid_path.components().count() != 1 || guid_path.file_name().is_none() {
                    refused.remove(guid);
                    continue;
                }
                let path = params["filePath"]
                    .as_str()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| downloads_dir.join(guid));
                refused.remove(guid);
                if path.parent() != Some(downloads_dir.as_path()) {
                    log::warn!("agent browser: refused download ended outside its download folder");
                    continue;
                }
                let mut paths = vec![path];
                if state == Some("canceled") {
                    paths.push(downloads_dir.join(format!("{guid}.crdownload")));
                }
                drop(tokio::task::spawn_blocking(move || {
                    for path in paths {
                        if let Err(error) = std::fs::remove_file(path) {
                            if error.kind() != std::io::ErrorKind::NotFound {
                                log::warn!("agent browser: removing refused download: {error}");
                            }
                        }
                    }
                }));
            }
            _ => {}
        }
    }
}
