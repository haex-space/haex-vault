//! Removes what a failed or cancelled run created, using the ledger of what went in.

use super::super::apply_extras::{self};
use super::{Control, Ledger, Phase, Progress};
use crate::passwords::{trash, TRASH_GROUP_ID};
use crate::vault_gate::VaultDb;
use haex_crdt::rusqlite::params;

/// Removes what the run created: entries (with everything on them) in reverse order, folders,
/// the binaries the run inserted, and the trash row if the run made it. A failing step is logged
/// and the rest goes on, so as much as possible is undone.
pub(super) async fn rollback(db: &VaultDb, ledger: &Ledger, control: &Control<'_>) {
    let total = (ledger.items.len() + ledger.groups.len() + ledger.binaries.len()) as u32;
    let mut done = 0u32;
    let emit = |done: u32| {
        (control.progress)(Progress {
            done,
            total,
            phase: Phase::Rollback,
        })
    };
    emit(0);
    for chunk in ledger.items.rchunks(200) {
        let ids = chunk.to_vec();
        let count = ids.len() as u32;
        let outcome = db
            .write(move |tx| {
                for id in ids.iter().rev() {
                    trash::purge_item(tx, id)?;
                }
                Ok(())
            })
            .await;
        if let Err(error) = outcome {
            log::warn!("passwords import rollback of entries failed: {error}");
        }
        done += count;
        emit(done);
    }
    let groups = ledger.groups.clone();
    let hashes = ledger.binaries.clone();
    let tag_colors = ledger.tag_colors.clone();
    let passkeys = ledger.passkeys.clone();
    let presets = ledger.presets.clone();
    let trash_created = ledger.trash_created;
    let initial_tags = ledger.initial_tags.clone();
    let group_count = groups.len() as u32;
    let hash_count = hashes.len() as u32;
    let outcome = db
        .write(move |tx| {
            apply_extras::undo(tx, &tag_colors, &passkeys, &presets)?;
            let tag_ids: Vec<String> =
                tx.query_map("SELECT id FROM haex_passwords_tags", params![], |r| {
                    r.get(0)
                })?;
            for id in tag_ids.iter().filter(|id| !initial_tags.contains(*id)) {
                let linked = tx
                    .query_row(
                        "SELECT COUNT(*) FROM haex_passwords_item_tags WHERE tag_id = ?1",
                        params![id],
                        |r| r.get::<_, i64>(0),
                    )?
                    .unwrap_or(0);
                if linked == 0 {
                    tx.execute("DELETE FROM haex_passwords_tags WHERE id = ?1", params![id])?;
                }
            }
            for id in groups.iter().rev() {
                tx.execute(
                    "DELETE FROM haex_passwords_groups WHERE id = ?1",
                    params![id],
                )?;
            }
            for hash in &hashes {
                tx.execute(
                    "DELETE FROM haex_passwords_binaries WHERE hash = ?1",
                    params![hash],
                )?;
            }
            if trash_created {
                tx.execute(
                    "DELETE FROM haex_passwords_groups WHERE id = ?1",
                    params![TRASH_GROUP_ID],
                )?;
            }
            Ok(())
        })
        .await;
    if let Err(error) = outcome {
        log::warn!("passwords import rollback of folders and binaries failed: {error}");
    }
    done += group_count + hash_count;
    emit(done);
}
