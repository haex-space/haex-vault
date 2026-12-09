//! The `outputs` table (data-model.md): content stored whole because an event carries only a
//! bounded preview of it, and the reference of the file an output was uploaded as
//! (contracts/protocol.md, "Outputs").

use haex_crdt::rusqlite::{params, OptionalExtension, Row};

use super::hxcf::FileKey;
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::limits::OUTPUT_MAX_BYTES;

/// What the host keeps of an output's file before and after its upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputFile {
    pub key: FileKey,
    /// SHA-256 of the ciphertext, lower-case hex: the file's name on the server.
    pub sha256: String,
    /// SHA-256 of the plaintext, lower-case hex: what the chat's reader checks.
    pub plain_sha256: String,
    /// Where the blob store put it (`BlobStore::place`).
    pub place: String,
    /// Set once the upload ended.
    pub url: Option<String>,
    /// The high-water time of the first upload attempt.
    pub since: i64,
}

/// An output of a session that has a file, as the deletion sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledOutput {
    pub session_id: String,
    pub output_id: String,
    pub file: OutputFile,
}

const FILE_COLUMNS: &str = "file_key, file_sha256, plain_sha256, file_place, file_url, file_since";

fn file_from(row: &Row<'_>, at: usize) -> Result<Option<OutputFile>, StoreError> {
    let key: Option<Vec<u8>> = row.get(at)?;
    let Some(key) = key else {
        return Ok(None);
    };
    let missing = || StoreError::Corrupt("an output file is half recorded");
    Ok(Some(OutputFile {
        key: FileKey::from_bytes(&key)?,
        sha256: row.get::<_, Option<String>>(at + 1)?.ok_or_else(missing)?,
        plain_sha256: row.get::<_, Option<String>>(at + 2)?.ok_or_else(missing)?,
        place: row.get::<_, Option<String>>(at + 3)?.ok_or_else(missing)?,
        url: row.get(at + 4)?,
        since: row.get::<_, Option<i64>>(at + 5)?.ok_or_else(missing)?,
    }))
}

impl Tx<'_> {
    /// Stores content whole under an id of the session, cut at `OUTPUT_MAX_BYTES`; whether it was
    /// cut is kept with it.
    pub fn insert_output(
        &self,
        session_id: &str,
        output_id: &str,
        kind: &str,
        data: &[u8],
    ) -> Result<(), StoreError> {
        let cut = data.len() > OUTPUT_MAX_BYTES;
        let kept = &data[..data.len().min(OUTPUT_MAX_BYTES)];
        self.tx.execute(
            "INSERT INTO outputs (session_id, output_id, kind, data, cut) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, output_id, kind, kept, cut],
        )?;
        Ok(())
    }

    /// The size of a stored output, whether it was cut, and its file if it has one; `None` when
    /// the session has no output with this id. The content itself is not read.
    pub fn output_meta(
        &self,
        session_id: &str,
        output_id: &str,
    ) -> Result<Option<(u64, bool, Option<OutputFile>)>, StoreError> {
        self.tx
            .query_row(
                &format!(
                    "SELECT length(data), cut, {FILE_COLUMNS} FROM outputs \
                     WHERE session_id = ?1 AND output_id = ?2"
                ),
                params![session_id, output_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, bool>(1)?,
                        file_from(row, 2),
                    ))
                },
            )
            .optional()?
            .map(|(size, cut, file)| Ok((u64::try_from(size).unwrap_or(0), cut, file?)))
            .transpose()
    }

    /// The content of a stored output.
    pub fn output_data(&self, session_id: &str, output_id: &str) -> Result<Vec<u8>, StoreError> {
        self.tx
            .query_row(
                "SELECT data FROM outputs WHERE session_id = ?1 AND output_id = ?2",
                params![session_id, output_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::Corrupt("an output to read does not exist"))
    }

    /// Records the file of an output before its first upload attempt.
    pub fn set_output_file(
        &self,
        session_id: &str,
        output_id: &str,
        file: &OutputFile,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "UPDATE outputs SET file_key = ?3, file_sha256 = ?4, plain_sha256 = ?5, \
             file_place = ?6, file_url = ?7, file_since = ?8 \
             WHERE session_id = ?1 AND output_id = ?2",
            params![
                session_id,
                output_id,
                file.key.to_bytes(),
                file.sha256,
                file.plain_sha256,
                file.place,
                file.url,
                file.since
            ],
        )?;
        Ok(())
    }

    /// Records where an uploaded file can be fetched; `false` when the output no longer has the
    /// file `sha256` (it was deleted meanwhile).
    pub fn set_output_url(
        &self,
        session_id: &str,
        output_id: &str,
        sha256: &str,
        url: &str,
    ) -> Result<bool, StoreError> {
        Ok(self.tx.execute(
            "UPDATE outputs SET file_url = ?4 \
             WHERE session_id = ?1 AND output_id = ?2 AND file_sha256 = ?3",
            params![session_id, output_id, sha256, url],
        )? == 1)
    }

    /// Forgets the file `sha256` of an output once it was deleted; `false` when the output has
    /// another file (or none) by now.
    pub fn clear_output_file(
        &self,
        session_id: &str,
        output_id: &str,
        sha256: &str,
    ) -> Result<bool, StoreError> {
        Ok(self.tx.execute(
            "UPDATE outputs SET file_key = NULL, file_sha256 = NULL, plain_sha256 = NULL, \
             file_place = NULL, file_url = NULL, file_since = NULL \
             WHERE session_id = ?1 AND output_id = ?2 AND file_sha256 = ?3",
            params![session_id, output_id, sha256],
        )? == 1)
    }

    /// The outputs whose first upload attempt began at or before `before`, oldest first.
    pub fn filed_outputs_since_before(&self, before: i64) -> Result<Vec<FiledOutput>, StoreError> {
        let mut statement = self.tx.prepare(&format!(
            "SELECT session_id, output_id, {FILE_COLUMNS} FROM outputs \
             WHERE file_since IS NOT NULL AND file_since <= ?1 ORDER BY file_since"
        ))?;
        let rows = statement.query_map(params![before], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                file_from(row, 2),
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (session_id, output_id, file) = row?;
            if let Some(file) = file? {
                found.push(FiledOutput {
                    session_id,
                    output_id,
                    file,
                });
            }
        }
        Ok(found)
    }
}
