//! Copying one file between the places: the checks around it, the transfer and the transaction that records it.

use super::super::model::SyncRuleSide;
use super::super::place::{split, Facts};
use super::super::store::{self, StateRow};
use super::{changed_meanwhile, seen, set_side, StepError, Target, HASH_AFTER_COPY};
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
    // A source that changed while it was copied is copied again by the next run.
    let now = source.stat(path).await?;
    if now.as_ref().map(seen) != Some(seen(planned)) {
        return Err(changed_meanwhile().into());
    }
    let copied = sink.stat(path).await?.ok_or_else(changed_meanwhile)?;
    if copied.size != planned.size {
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
