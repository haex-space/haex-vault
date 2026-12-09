//! What a run needs in its folder and from the vault: lines written to stdin, attachments and the account credential.

use super::super::DelegateVendor;
use super::{credential_refused, not_connected};
use crate::adapters::{AdapterError, ChatRequest};
use crate::cli_tools::runtime::RunFolder;
use crate::passwords::binaries::sanitize_file_name;
use crate::providers::delegate_credential::{self, Read, KIND_DEVICE_CODE};
use crate::vault_gate::VaultDb;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;

pub(in super::super) async fn write_line(
    stdin: &mut ChildStdin,
    value: &Value,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await?;
    stdin.flush().await
}

/// Writes the attachments of the request into the run folder, where the program's own tools find
/// them by the names the prompt mentions.
pub(super) async fn write_attachments(
    req: &ChatRequest,
    run: &RunFolder,
) -> Result<(), AdapterError> {
    let mut index = 0;
    for message in &req.messages {
        for attachment in &message.attachments {
            let name = format!(
                "attachment-{index}-{}",
                sanitize_file_name(&attachment.name)
            );
            index += 1;
            tokio::fs::write(run.path().join(&name), &attachment.bytes)
                .await
                .map_err(|error| AdapterError::Http {
                    reason: format!(
                        "failed to write attachment {} for abacusai: {error}",
                        attachment.name
                    ),
                })?;
        }
    }
    Ok(())
}

/// The credential of the account in the open vault `db`, or why there is none.
pub(in super::super) async fn read_credential(
    db: Option<&VaultDb>,
) -> Result<delegate_credential::Credential, AdapterError> {
    let Some(db) = db else {
        return Err(not_connected());
    };
    match delegate_credential::read(
        db,
        DelegateVendor::Abacus.as_str(),
        delegate_credential::scope_of(DelegateVendor::Abacus.as_str()),
    )
    .await
    {
        Ok(Read::Ready(credential)) if credential.kind() == KIND_DEVICE_CODE => Ok(credential),
        Ok(Read::Ready(_)) => Err(credential_refused()),
        Ok(Read::Missing) => Err(not_connected()),
        Err(error) => Err(AdapterError::Http {
            reason: format!("the Abacus credential could not be read: {error}"),
        }),
    }
}
