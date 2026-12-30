//! Where haex-vault's folder dialog starts (spec 131): at the folder the extension names, else at the
//! one the person last let it read on this device. Remembering grants nothing.

use std::path::Path;

use haex_crdt::rusqlite::params;

use super::super::folder_requests::Asker;
use super::super::{resolve, touches_denied, FsEnvironment, Reach};
use crate::extensions::bridge::dispatch::CallContext;
use crate::storage::query::Query;

pub(super) fn asker(ctx: &CallContext) -> Asker {
    Asker {
        frame: ctx.session.frame.clone(),
        extension_id: ctx.session.extension_id,
        page: ctx.session.page(),
    }
}

fn remembered(ctx: &CallContext) -> Option<String> {
    let id = ctx.session.extension_id.to_string();
    ctx.db
        .read_blocking(move |q| {
            q.query_row(
                "SELECT path FROM extension_folder_choices_no_sync WHERE extension_id = ?1",
                &[&id],
                |r| r.get::<_, String>(0),
            )
        })
        .ok()
        .flatten()
}

/// The first of `asked` and the remembered folder that exists and is not one of haex-vault's own
/// places; `None` starts at the overview.
pub(super) fn start_folder(
    ctx: &CallContext,
    environment: &FsEnvironment,
    asked: Option<String>,
) -> Option<String> {
    asked.into_iter().chain(remembered(ctx)).find_map(|path| {
        let path = resolve(&path).ok()?;
        (path.is_dir() && !touches_denied(environment, &path, Reach::Path))
            // Without Windows' `\\?\` prefix, which the dialog's places do not have either.
            .then(|| dunce::simplified(&path).to_string_lossy().into_owned())
    })
}

pub(super) fn remember(ctx: &CallContext, folder: &Path) {
    let (id, path) = (
        ctx.session.extension_id.to_string(),
        folder.to_string_lossy().into_owned(),
    );
    let written = ctx.db.write_blocking(move |tx| {
        tx.execute(
            "INSERT INTO extension_folder_choices_no_sync (extension_id, path) VALUES (?1, ?2) \
             ON CONFLICT(extension_id) DO UPDATE SET path = excluded.path",
            params![id, path],
        )?;
        Ok(())
    });
    if let Err(error) = written {
        log::warn!("extensions: the chosen folder was not remembered: {error}");
    }
}
