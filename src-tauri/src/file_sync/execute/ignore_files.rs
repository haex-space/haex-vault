//! Merging and preserving the exclusion files of both places when a run meets them.

use super::super::ignore::{union_text, IGNORE_FILE, MAX_BYTES};
use super::super::model::SyncRuleSide;
use super::super::place::Facts;
use super::super::run_log::{RunItem, SyncRuleRunAction};
use super::super::store::{self, StateRow};
use super::{changed_meanwhile, copy, seen, write, Executed, StepError, Target};
use crate::files::FilesError;

/// Both exclusion files go aside and to the other side; the union of their patterns becomes the
/// exclusion file of both places (FR-039).
pub(super) async fn merge_ignore(
    target: &Target<'_>,
    aside_source: &str,
    aside_target: &str,
    done: &mut Executed,
) -> Result<(), StepError> {
    let (source_place, target_place) = (
        target.place(SyncRuleSide::Source),
        target.place(SyncRuleSide::Target),
    );
    let text_source = source_place.read_text(IGNORE_FILE, MAX_BYTES).await?;
    let text_target = target_place.read_text(IGNORE_FILE, MAX_BYTES).await?;
    let (Some(text_source), Some(text_target)) = (text_source, text_target) else {
        return Err(changed_meanwhile().into());
    };
    let union = union_text(&text_source, &text_target);
    // Keep both originals live until their conflict copies exist on both places. If writing either
    // union fails, the next run can still read both exclusion sets from the original files.
    let set_source = preserve_ignore(
        target,
        SyncRuleSide::Source,
        &text_source,
        aside_source,
        done,
    )
    .await?;
    done.counts.conflicts += 1;
    let set_target = preserve_ignore(
        target,
        SyncRuleSide::Target,
        &text_target,
        aside_target,
        done,
    )
    .await?;
    copy(
        target,
        SyncRuleSide::Source,
        aside_source,
        &set_source,
        false,
    )
    .await?;
    done.bytes += set_source.size;
    done.items.push(RunItem::new(
        SyncRuleRunAction::Copy,
        SyncRuleSide::Target,
        aside_source,
    ));
    done.counts.copied += 1;
    copy(
        target,
        SyncRuleSide::Target,
        aside_target,
        &set_target,
        false,
    )
    .await?;
    done.bytes += set_target.size;
    done.items.push(RunItem::new(
        SyncRuleRunAction::Copy,
        SyncRuleSide::Source,
        aside_target,
    ));
    done.counts.copied += 1;
    // Edited since the union was built: writing it would drop that edit.
    for (place, text) in [(source_place, &text_source), (target_place, &text_target)] {
        if place.read_text(IGNORE_FILE, MAX_BYTES).await?.as_ref() != Some(text) {
            return Err(changed_meanwhile().into());
        }
    }
    source_place.write_text(IGNORE_FILE, &union).await?;
    done.items.push(RunItem::new(
        SyncRuleRunAction::Copy,
        SyncRuleSide::Source,
        IGNORE_FILE,
    ));
    target_place.write_text(IGNORE_FILE, &union).await?;
    done.items.push(RunItem::new(
        SyncRuleRunAction::Copy,
        SyncRuleSide::Target,
        IGNORE_FILE,
    ));
    let row = StateRow {
        path: IGNORE_FILE.to_owned(),
        source: source_place.stat(IGNORE_FILE).await?.as_ref().map(seen),
        target: target_place.stat(IGNORE_FILE).await?.as_ref().map(seen),
        kept: false,
        hash: None,
    };
    write(target, move |tx, device, rule| {
        store::put_state(tx, device, rule, &row)
    })
    .await?;
    Ok(())
}

pub(super) async fn preserve_ignore(
    target: &Target<'_>,
    side: SyncRuleSide,
    text: &str,
    aside: &str,
    done: &mut Executed,
) -> Result<Facts, FilesError> {
    let place = target.place(side);
    if place.stat(aside).await?.is_some() {
        return Err(changed_meanwhile());
    }
    place.write_text(aside, text).await?;
    done.conflict_copies.push(aside.to_owned());
    done.items.push(
        RunItem::new(SyncRuleRunAction::ConflictCopy, side, IGNORE_FILE).detail(aside.to_owned()),
    );
    place.stat(aside).await?.ok_or_else(changed_meanwhile)
}
