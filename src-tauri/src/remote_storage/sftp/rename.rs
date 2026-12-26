//! Renaming over an existing name (spec 050 research R3): plain SFTP rename refuses a target that
//! exists (OpenSSH), and russh-sftp does not speak `posix-rename@openssh.com`. haex-vault sends that
//! extension on its second channel when the server offers it; otherwise it moves the target file
//! aside, renames, and removes the old file only once the new one has its name. The short time
//! without a target is the "as far as the server allows" of the spec's edge case.

use russh_sftp::protocol::{Packet, StatusCode};
use uuid::Uuid;

use super::super::StorageError;
use super::connect::{sftp_error, Session};

/// The extension that renames over an existing file.
const POSIX_RENAME: &str = "posix-rename@openssh.com";

/// The start of the name a replaced file has until the new one is in its place. Not the prefix of
/// temporary files: listings delete those after a day, and this one must stay when a restore fails.
const REPLACED: &str = ".haex-replaced-";

/// `text` as an SSH string: its length, then its bytes.
fn ssh_string(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u32).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
}

/// Renames the file `from` to `to`, replacing a file at `to`.
pub(super) async fn rename_over(
    session: &Session,
    from: &str,
    to: &str,
) -> Result<(), StorageError> {
    if session.extensions.posix_rename {
        let mut data = Vec::new();
        ssh_string(&mut data, from);
        ssh_string(&mut data, to);
        return match session.raw.extended(POSIX_RENAME, data).await {
            Ok(Packet::Status(status)) if status.status_code == StatusCode::Ok => Ok(()),
            Ok(Packet::Status(status)) => Err(sftp_error(status.into())),
            Ok(_) => Err(StorageError::Protocol),
            Err(error) => Err(sftp_error(error)),
        };
    }
    match session.sftp.symlink_metadata(to).await.map_err(sftp_error) {
        Ok(attrs) if attrs.is_dir() => return Err(StorageError::Unsupported),
        Ok(_) => {}
        Err(StorageError::NotFound) => return rename_new(session, from, to).await,
        Err(error) => return Err(error),
    }
    let folder = to.rfind('/').map_or("", |slash| &to[..=slash]);
    let aside = format!("{folder}{REPLACED}{}", Uuid::new_v4());
    rename_new(session, to, &aside).await?;
    if let Err(error) = rename_new(session, from, to).await {
        if rename_new(session, &aside, to).await.is_err() {
            log::warn!("remote storage: a replaced SFTP file could not be put back");
        }
        return Err(error);
    }
    if session.sftp.remove_file(aside).await.is_err() {
        log::warn!("remote storage: a replaced SFTP file could not be removed");
    }
    Ok(())
}

/// Renames `from` (a file or a folder) to `to`, which must not exist.
pub(super) async fn rename_new(
    session: &Session,
    from: &str,
    to: &str,
) -> Result<(), StorageError> {
    session.sftp.rename(from, to).await.map_err(sftp_error)
}
