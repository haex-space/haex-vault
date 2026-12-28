//! Copying one file between the places: the checks around it, the transfer and the transaction that records it.

use super::super::model::SyncRuleSide;
use super::super::place::{split, Facts};
use super::super::store::{self, Seen, StateRow};
use super::{changed_meanwhile, seen, set_side, StepError, Target, HASH_AFTER_COPY};
use crate::files::local::edit::check_new_path;
use crate::files::transfer::local::Outcome;
use crate::files::transfer::remote::Side;
use crate::files::transfer::sync_copy::{transfer_one, OneTransfer};
use crate::files::transfer::TransferOp;
use crate::files::{FilesError, FilesErrorCode};

/// Copies `path` from `from` to the other side, checks that the source did not change since it
/// was `planned`, and notes both sides as they are now (FR-014 to FR-016).
pub(super) async fn copy(
    target: &Target<'_>,
    from: SyncRuleSide,
    path: &str,
    planned: &Facts,
    replaces: bool,
) -> Result<(), StepError> {
    let result = copy_inner(target, from, path, planned, replaces).await;
    if result.is_err() {
        target.progress.copy_failed();
    }
    result
}

pub(super) async fn copy_inner(
    target: &Target<'_>,
    from: SyncRuleSide,
    path: &str,
    planned: &Facts,
    replaces: bool,
) -> Result<(), StepError> {
    let (source, sink) = (target.place(from), target.place(from.other()));
    let (folder, _) = split(path);
    // The transfer checks the file's own name; folders it would make on the way are checked here.
    let folders = &target.listing(from.other()).folders;
    check_new_path(path, |folder| folders.contains(folder))?;
    if replaces {
        // The plan decided from its listing; a file changed since then is not written over.
        still_listed(target, from.other(), path).await?;
    } else if matches!(sink.side(), Side::Device) {
        // Refuses a folder name that would lead out of the place before anything is written.
        sink.stat(path).await?;
    }
    let one = Owned {
        from: source.side(),
        path: source.full_path(path),
        to: sink.side(),
        folder: sink.full_path(folder),
        replaces,
        // The plan listed the target for this run: a file it does not expect there is sent
        // without looking for it in an object storage first; one it expects (`replaces`) is
        // checked.
        known_free: !replaces,
        decrypts: target.rule.allow_decrypted,
    };
    let cancel = target.cancel.clone();
    let progress = target.progress.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        let handle = tokio::runtime::Handle::current();
        transfer_one(&one.borrowed(), &handle, &cancel, &mut |done| {
            progress.bytes(done.bytes_done);
        })
    })
    .await
    .map_err(|_| FilesError::new(FilesErrorCode::Unsupported, "the copy stopped"))?;
    match outcome {
        Outcome::Done => {}
        Outcome::Cancelled => return Err(StepError::Cancelled),
        Outcome::Failed(error) => return Err(error.into()),
    }
    // Asked first, so that an edit of the copy while the source is checked is noticed.
    let copied = sink.stat(path).await?.ok_or_else(changed_meanwhile)?;
    // A source that changed while it was copied is copied again by the next run.
    let now = source.stat(path).await?;
    if now.as_ref().map(seen) != Some(seen(planned)) {
        discard(target, from, path, &copied, replaces.then(|| seen(planned))).await;
        return Err(changed_meanwhile().into());
    }
    if copied.size != planned.size {
        // The copy's own facts never equal the source's, so the next run copies again.
        discard(target, from, path, &copied, replaces.then(|| seen(&copied))).await;
        return Err(FilesError::new(
            FilesErrorCode::Broken,
            "the copy has another size than the file",
        )
        .into());
    }
    let hash = match planned.hash.clone() {
        Some(hash) => Some(hash),
        None if matches!(source.side(), Side::Device) && planned.size <= HASH_AFTER_COPY => {
            source.hash(path, target.cancel).await.ok()
        }
        None => None,
    };
    let mut row = StateRow {
        path: path.to_owned(),
        source: None,
        target: None,
        kept: false,
        hash,
    };
    set_side(&mut row, from, Some(seen(planned)));
    set_side(&mut row, from.other(), Some(seen(&copied)));
    write(target, move |tx, device, rule| {
        store::put_state(tx, device, rule, &row)
    })
    .await?;
    target.progress.file_done(planned.size);
    Ok(())
}

/// Refuses unless the file at `path` on `side` is still the one the run listed: what a step writes
/// over or trashes has to be what the plan decided on.
pub(super) async fn still_listed(
    target: &Target<'_>,
    side: SyncRuleSide,
    path: &str,
) -> Result<(), FilesError> {
    let now = target.place(side).stat(path).await?;
    if now.as_ref().map(seen) != target.listing(side).files.get(path).map(seen) {
        return Err(changed_meanwhile());
    }
    Ok(())
}

/// Takes back a copy that must not count (spec 061 edge cases). One that replaced nothing is
/// removed. One that replaced a file cannot be undone: the state notes it for its side and
/// `replaced`, which the source no longer equals, for the source, so the next run writes over it
/// instead of setting it aside as a conflict. A file that is no longer the one that was `copied` is
/// somebody's edit: it stays, and the next run finds it changed.
pub(super) async fn discard(
    target: &Target<'_>,
    from: SyncRuleSide,
    path: &str,
    copied: &Facts,
    replaced: Option<Seen>,
) {
    let sink = target.place(from.other());
    match sink.stat(path).await {
        Ok(Some(now)) if seen(&now) == seen(copied) => {}
        _ => {
            log::warn!("file_sync: a copy that must not count changed meanwhile and stays");
            return;
        }
    }
    let Some(source) = replaced else {
        if let Err(error) = sink.delete(path).await {
            log::warn!(
                "file_sync: a copy could not be taken back: {}",
                error.message
            );
        }
        return;
    };
    let mut row = StateRow {
        path: path.to_owned(),
        source: None,
        target: None,
        kept: false,
        hash: None,
    };
    set_side(&mut row, from, Some(source));
    set_side(&mut row, from.other(), Some(seen(copied)));
    // `write` logs what fails.
    let _ = write(target, move |tx, device, rule| {
        store::put_state(tx, device, rule, &row)
    })
    .await;
}

/// [`OneTransfer`] with owned parts, to move onto the blocking thread.
pub(super) struct Owned {
    pub(super) from: Side,
    pub(super) path: String,
    pub(super) to: Side,
    pub(super) folder: String,
    pub(super) replaces: bool,
    pub(super) known_free: bool,
    pub(super) decrypts: bool,
}

impl Owned {
    pub(super) fn borrowed(&self) -> OneTransfer<'_> {
        OneTransfer {
            op: TransferOp::Copy,
            from: &self.from,
            path: &self.path,
            to: &self.to,
            folder: &self.folder,
            replaces: self.replaces,
            known_free: self.known_free,
            decrypts: self.decrypts,
        }
    }
}

/// Writes in one transaction for the rule of `target`.
pub(super) async fn write(
    target: &Target<'_>,
    work: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>, &str, &str) -> crate::error::Result<()>
        + Send
        + 'static,
) -> Result<(), FilesError> {
    let (device, rule) = (target.device.to_owned(), target.rule.id.clone());
    target
        .db
        .write(move |tx| Ok(work(tx, &device, &rule)?))
        .await
        .map_err(|error| {
            log::warn!("file_sync: the state could not be written: {error}");
            FilesError::new(
                FilesErrorCode::Unsupported,
                "the state could not be written",
            )
        })
}
