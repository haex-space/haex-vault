//! What only the tests need of `drives`: helpers that are no part of the app.

use super::*;

/// The rules every drive keeps (data-model.md "Invarianten"); for the tests of each backend.
pub(crate) fn invariants_hold(drive: &Drive) -> bool {
    let mounted = drive.state == DriveState::Mounted;
    mounted == drive.path.is_some()
        && (drive.kind != DriveKind::System || drive.release == DriveRelease::None)
        && (mounted
            || (drive.release == DriveRelease::None
                && drive.total.is_none()
                && drive.free.is_none()))
        && (drive.state != DriveState::Locked || drive.encrypted)
}
