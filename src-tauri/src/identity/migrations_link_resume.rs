//! SQL of migration `0073_link_resume` (spec 106, data-model.md): what lets a link that broke off
//! be continued. The new device keeps one resume record in its partly filled vault, and the main
//! device's pending record learns the new device's name and how far the transfer went.
//!
//! Every table here is `_no_sync` (ADR 0018), so [`super::migrations::HAEX_TRIGGER_VERSION`] stays.

/// The migration `0073_link_resume`; registered in [`super::migrations::haex_migration_source`].
///
/// `link_join_resume_no_sync` holds at most one row, enforced by the unique index on a constant:
/// a vault is filled by one link. `resume_secret` is key material and lives only in the encrypted
/// vault database.
pub const LINK_RESUME_0073: &str = r#"CREATE TABLE link_join_resume_no_sync (
  link_id BLOB NOT NULL CHECK (length(link_id) = 32),
  host_endpoint BLOB NOT NULL CHECK (length(host_endpoint) = 32),
  host_addr BLOB NOT NULL,
  resume_secret BLOB NOT NULL CHECK (length(resume_secret) = 32),
  total INTEGER NOT NULL CHECK (total >= 0),
  done INTEGER NOT NULL CHECK (done >= 0),
  started_at INTEGER NOT NULL,
  refusals INTEGER NOT NULL DEFAULT 0 CHECK (refusals >= 0)
);
--> statement-breakpoint
CREATE UNIQUE INDEX link_join_resume_single ON link_join_resume_no_sync ((1));
--> statement-breakpoint
ALTER TABLE pending_links_no_sync ADD COLUMN peer_name TEXT;
--> statement-breakpoint
ALTER TABLE pending_links_no_sync ADD COLUMN plan_total INTEGER;
--> statement-breakpoint
ALTER TABLE pending_links_no_sync ADD COLUMN plan_done INTEGER;"#;
