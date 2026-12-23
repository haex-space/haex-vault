-- Rebuild the brain tables that use inline UNIQUE constraints: haex-crdt 0.9 requires fully
-- NOT NULL unique keys to use explicit `_merge` indexes. Defer foreign keys while the source tables
-- are replaced; the copied rows restore every referenced id before this migration commits.
PRAGMA defer_foreign_keys = ON;
--> statement-breakpoint
DROP TRIGGER claim_frame_targets_frame;
--> statement-breakpoint
DROP TRIGGER source_version_not_removed;
--> statement-breakpoint
DROP TRIGGER repository_version_requires_revision;
--> statement-breakpoint
DROP TRIGGER document_version_requires_size;
--> statement-breakpoint
DROP TRIGGER source_version_append_only;
--> statement-breakpoint
DROP TRIGGER source_version_removal_only;
--> statement-breakpoint
DROP TRIGGER full_copy_removal_records_hashes;
--> statement-breakpoint
DROP TRIGGER full_copy_extraction_removal_records_hashes;
--> statement-breakpoint
DROP TRIGGER full_copy_holds_the_original;
--> statement-breakpoint
DROP TRIGGER full_copy_not_of_a_repository;
--> statement-breakpoint
DROP TRIGGER proposal_immutable_columns;
--> statement-breakpoint
DROP TRIGGER source_extraction_path_for_repositories;
--> statement-breakpoint
CREATE TABLE source_version_crdt09 (
    id                 TEXT PRIMARY KEY NOT NULL,
    source_id          TEXT NOT NULL REFERENCES source (id),
    archive_hash       TEXT NOT NULL
        CHECK (length(archive_hash) = 64 AND glob('*[^0-9a-f]*', archive_hash) = 0),
    byte_size          INTEGER CHECK (byte_size >= 0),
    content_type       TEXT CHECK (length(trim(content_type)) > 0),
    retrieved_at       TEXT NOT NULL,
    retrieved_from     TEXT NOT NULL,
    acquired_on_device TEXT NOT NULL CHECK (length(trim(acquired_on_device)) > 0),
    revision           TEXT,
    page_count         INTEGER CHECK (page_count >= 1)
);
--> statement-breakpoint
INSERT INTO source_version_crdt09
    (id, source_id, archive_hash, byte_size, content_type, retrieved_at, retrieved_from,
     acquired_on_device, revision, page_count)
SELECT id, source_id, archive_hash, byte_size, content_type, retrieved_at, retrieved_from,
       acquired_on_device, revision, page_count
FROM source_version;
--> statement-breakpoint
DROP TABLE source_version;
--> statement-breakpoint
ALTER TABLE source_version_crdt09 RENAME TO source_version;
--> statement-breakpoint
CREATE UNIQUE INDEX source_version_merge ON source_version (source_id, archive_hash);
--> statement-breakpoint
CREATE INDEX source_version_source ON source_version (source_id);
--> statement-breakpoint
CREATE INDEX source_version_archive_hash ON source_version (archive_hash);
--> statement-breakpoint
CREATE TRIGGER source_extraction_path_for_repositories BEFORE INSERT ON source_extraction
WHEN (NEW.path IS NOT NULL) <> EXISTS (
    SELECT 1 FROM source_version v JOIN source s ON s.id = v.source_id
    WHERE v.id = NEW.source_version_id AND s.type = 'repository')
BEGIN
    SELECT RAISE(ABORT, 'source_extraction: a path names a repository file, and only that');
END;
--> statement-breakpoint
CREATE TRIGGER source_version_not_removed BEFORE INSERT ON source_version
WHEN EXISTS (
    SELECT 1 FROM removed_content WHERE id = NEW.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: permanently removed');
END;
--> statement-breakpoint
CREATE TRIGGER repository_version_requires_revision BEFORE INSERT ON source_version
WHEN EXISTS (SELECT 1 FROM source WHERE id = NEW.source_id AND type = 'repository')
  AND length(trim(coalesce(NEW.revision, ''))) = 0
BEGIN
    SELECT RAISE(ABORT, 'source_version: repository revision is required');
END;
--> statement-breakpoint
CREATE TRIGGER document_version_requires_size BEFORE INSERT ON source_version
WHEN EXISTS (SELECT 1 FROM source WHERE id = NEW.source_id AND type <> 'repository')
  AND NEW.byte_size IS NULL
BEGIN
    SELECT RAISE(ABORT, 'source_version: the byte size is required');
END;
--> statement-breakpoint
CREATE TRIGGER source_version_append_only BEFORE UPDATE ON source_version
WHEN NEW.id IS NOT OLD.id OR NEW.source_id IS NOT OLD.source_id
  OR NEW.archive_hash IS NOT OLD.archive_hash OR NEW.byte_size IS NOT OLD.byte_size
  OR NEW.content_type IS NOT OLD.content_type OR NEW.retrieved_at IS NOT OLD.retrieved_at
  OR NEW.retrieved_from IS NOT OLD.retrieved_from
  OR NEW.acquired_on_device IS NOT OLD.acquired_on_device OR NEW.revision IS NOT OLD.revision
  OR NEW.page_count IS NOT OLD.page_count
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, a changed re-fetch is a new version');
END;
--> statement-breakpoint
CREATE TRIGGER source_version_removal_only BEFORE DELETE ON source_version
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TABLE wiki_crdt09 (
    id        TEXT PRIMARY KEY NOT NULL,
    expert_id TEXT NOT NULL REFERENCES expert (id)
);
--> statement-breakpoint
INSERT INTO wiki_crdt09 (id, expert_id) SELECT id, expert_id FROM wiki;
--> statement-breakpoint
DROP TABLE wiki;
--> statement-breakpoint
ALTER TABLE wiki_crdt09 RENAME TO wiki;
--> statement-breakpoint
CREATE UNIQUE INDEX wiki_merge ON wiki (expert_id);
--> statement-breakpoint
CREATE TABLE page_crdt09 (
    id                  TEXT PRIMARY KEY NOT NULL,
    origin_id           TEXT NOT NULL,
    wiki_id             TEXT NOT NULL REFERENCES wiki (id),
    title               TEXT NOT NULL CHECK (length(trim(title)) > 0),
    kind                TEXT NOT NULL CHECK (kind IN ('concept', 'frame', 'definition', 'overview')),
    current_revision_id TEXT
);
--> statement-breakpoint
INSERT INTO page_crdt09 (id, origin_id, wiki_id, title, kind, current_revision_id)
SELECT id, origin_id, wiki_id, title, kind, current_revision_id FROM page;
--> statement-breakpoint
DROP TABLE page;
--> statement-breakpoint
ALTER TABLE page_crdt09 RENAME TO page;
--> statement-breakpoint
CREATE UNIQUE INDEX page_merge ON page (wiki_id, title);
--> statement-breakpoint
CREATE TABLE page_link_crdt09 (
    id        TEXT PRIMARY KEY NOT NULL,
    from_page TEXT NOT NULL REFERENCES page (id),
    to_page   TEXT NOT NULL REFERENCES page (id)
);
--> statement-breakpoint
INSERT INTO page_link_crdt09 (id, from_page, to_page)
SELECT id, from_page, to_page FROM page_link;
--> statement-breakpoint
DROP TABLE page_link;
--> statement-breakpoint
ALTER TABLE page_link_crdt09 RENAME TO page_link;
--> statement-breakpoint
CREATE UNIQUE INDEX page_link_merge ON page_link (from_page, to_page);
--> statement-breakpoint
CREATE TRIGGER page_link_append_only BEFORE UPDATE ON page_link
WHEN NEW.id IS NOT OLD.id OR NEW.from_page IS NOT OLD.from_page
  OR NEW.to_page IS NOT OLD.to_page
BEGIN
    SELECT RAISE(ABORT, 'page_link: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER page_link_never_deleted BEFORE DELETE ON page_link
BEGIN
    SELECT RAISE(ABORT, 'page_link: append-only');
END;
--> statement-breakpoint
CREATE TABLE structured_value_crdt09 (
    id                TEXT PRIMARY KEY NOT NULL,
    claim_revision_id TEXT NOT NULL REFERENCES claim_revision (id),
    subject           TEXT NOT NULL,
    property          TEXT,
    value             TEXT NOT NULL,
    scope             TEXT NOT NULL,
    qualifiers        TEXT NOT NULL,
    polarity          TEXT NOT NULL CHECK (polarity IN ('affirmed', 'negated')),
    qualification     TEXT NOT NULL,
    bound_qualifiers  TEXT NOT NULL,
    position          TEXT,
    subject_key       TEXT NOT NULL,
    property_key      TEXT
);
--> statement-breakpoint
INSERT INTO structured_value_crdt09
    (id, claim_revision_id, subject, property, value, scope, qualifiers, polarity,
     qualification, bound_qualifiers, position, subject_key, property_key)
SELECT id, claim_revision_id, subject, property, value, scope, qualifiers, polarity,
       qualification, bound_qualifiers, position, subject_key, property_key
FROM structured_value;
--> statement-breakpoint
DROP TABLE structured_value;
--> statement-breakpoint
ALTER TABLE structured_value_crdt09 RENAME TO structured_value;
--> statement-breakpoint
CREATE UNIQUE INDEX structured_value_merge ON structured_value (claim_revision_id);
--> statement-breakpoint
CREATE INDEX structured_value_lookup ON structured_value (subject_key, property_key);
--> statement-breakpoint
CREATE TRIGGER structured_value_append_only BEFORE UPDATE ON structured_value
WHEN NEW.id IS NOT OLD.id OR NEW.claim_revision_id IS NOT OLD.claim_revision_id
  OR NEW.subject IS NOT OLD.subject OR NEW.property IS NOT OLD.property
  OR NEW.value IS NOT OLD.value OR NEW.scope IS NOT OLD.scope
  OR NEW.qualifiers IS NOT OLD.qualifiers OR NEW.polarity IS NOT OLD.polarity
  OR NEW.qualification IS NOT OLD.qualification
  OR NEW.bound_qualifiers IS NOT OLD.bound_qualifiers OR NEW.position IS NOT OLD.position
  OR NEW.subject_key IS NOT OLD.subject_key OR NEW.property_key IS NOT OLD.property_key
BEGIN
    SELECT RAISE(ABORT, 'structured_value: append-only, belongs to an immutable revision');
END;
--> statement-breakpoint
CREATE TRIGGER structured_value_removal_only BEFORE DELETE ON structured_value
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.claim_revision_id AND kind = 'claim_revision')
BEGIN
    SELECT RAISE(ABORT, 'structured_value: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TABLE claim_quote_crdt09 (
    id       TEXT PRIMARY KEY NOT NULL,
    claim_id TEXT NOT NULL REFERENCES claim (id),
    quote_id TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO claim_quote_crdt09 (id, claim_id, quote_id)
SELECT id, claim_id, quote_id FROM claim_quote;
--> statement-breakpoint
DROP TABLE claim_quote;
--> statement-breakpoint
ALTER TABLE claim_quote_crdt09 RENAME TO claim_quote;
--> statement-breakpoint
CREATE UNIQUE INDEX claim_quote_merge ON claim_quote (claim_id, quote_id);
--> statement-breakpoint
CREATE INDEX claim_quote_quote ON claim_quote (quote_id);
--> statement-breakpoint
CREATE TRIGGER claim_quote_append_only BEFORE UPDATE ON claim_quote
WHEN NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id OR NEW.quote_id IS NOT OLD.quote_id
BEGIN
    SELECT RAISE(ABORT, 'claim_quote: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER claim_quote_never_deleted BEFORE DELETE ON claim_quote
BEGIN
    SELECT RAISE(ABORT, 'claim_quote: append-only, support is never withdrawn');
END;
--> statement-breakpoint
CREATE TABLE claim_frame_crdt09 (
    id       TEXT PRIMARY KEY NOT NULL,
    claim_id TEXT NOT NULL REFERENCES claim (id),
    frame_id TEXT NOT NULL REFERENCES page (id),
    basis    TEXT NOT NULL CHECK (basis IN ('stated_by_source', 'inferred'))
);
--> statement-breakpoint
INSERT INTO claim_frame_crdt09 (id, claim_id, frame_id, basis)
SELECT id, claim_id, frame_id, basis FROM claim_frame;
--> statement-breakpoint
DROP TABLE claim_frame;
--> statement-breakpoint
ALTER TABLE claim_frame_crdt09 RENAME TO claim_frame;
--> statement-breakpoint
CREATE UNIQUE INDEX claim_frame_merge ON claim_frame (claim_id, frame_id);
--> statement-breakpoint
CREATE TRIGGER claim_frame_targets_frame BEFORE INSERT ON claim_frame
WHEN NOT EXISTS (SELECT 1 FROM page WHERE id = NEW.frame_id AND kind = 'frame')
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: target page is not a frame');
END;
--> statement-breakpoint
CREATE TRIGGER claim_frame_append_only BEFORE UPDATE ON claim_frame
WHEN NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id OR NEW.frame_id IS NOT OLD.frame_id
  OR NEW.basis IS NOT OLD.basis
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER claim_frame_never_deleted BEFORE DELETE ON claim_frame
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: append-only');
END;
--> statement-breakpoint
CREATE TABLE proposal_payload_removal_crdt09 (
    id                 TEXT PRIMARY KEY NOT NULL,
    proposal_id        TEXT NOT NULL REFERENCES proposal (id),
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id)
);
--> statement-breakpoint
INSERT INTO proposal_payload_removal_crdt09 (id, proposal_id, removed_content_id)
SELECT id, proposal_id, removed_content_id FROM proposal_payload_removal;
--> statement-breakpoint
DROP TABLE proposal_payload_removal;
--> statement-breakpoint
ALTER TABLE proposal_payload_removal_crdt09 RENAME TO proposal_payload_removal;
--> statement-breakpoint
CREATE UNIQUE INDEX proposal_payload_removal_merge
    ON proposal_payload_removal (proposal_id, removed_content_id);
--> statement-breakpoint
CREATE TRIGGER proposal_payload_removal_append_only BEFORE UPDATE ON proposal_payload_removal
WHEN NEW.id IS NOT OLD.id OR NEW.proposal_id IS NOT OLD.proposal_id
  OR NEW.removed_content_id IS NOT OLD.removed_content_id
BEGIN
    SELECT RAISE(ABORT, 'proposal_payload_removal: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER proposal_payload_removal_never_deleted BEFORE DELETE ON proposal_payload_removal
BEGIN
    SELECT RAISE(ABORT, 'proposal_payload_removal: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER proposal_immutable_columns BEFORE UPDATE ON proposal
WHEN NEW.id IS NOT OLD.id OR NEW.actor_kind IS NOT OLD.actor_kind
  OR NEW.actor_ref IS NOT OLD.actor_ref OR NEW.actor_level IS NOT OLD.actor_level
  OR (NEW.claim_draft IS NOT OLD.claim_draft AND NOT (
      NEW.claim_draft = '{}' AND EXISTS (
          SELECT 1 FROM proposal_payload_removal r WHERE r.proposal_id = OLD.id)))
  OR NEW.source_ref IS NOT OLD.source_ref
  OR NEW.proposed_at IS NOT OLD.proposed_at
BEGIN
    SELECT RAISE(ABORT, 'proposal: only the stage columns change in place');
END;
--> statement-breakpoint
CREATE TABLE removed_content_blob_crdt09 (
    id                 TEXT PRIMARY KEY NOT NULL,
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id),
    sha256             TEXT NOT NULL
        CHECK (length(sha256) = 64 AND glob('*[^0-9a-f]*', sha256) = 0)
);
--> statement-breakpoint
INSERT INTO removed_content_blob_crdt09 (id, removed_content_id, sha256)
SELECT id, removed_content_id, sha256 FROM removed_content_blob;
--> statement-breakpoint
DROP TABLE removed_content_blob;
--> statement-breakpoint
ALTER TABLE removed_content_blob_crdt09 RENAME TO removed_content_blob;
--> statement-breakpoint
CREATE UNIQUE INDEX removed_content_blob_merge
    ON removed_content_blob (removed_content_id, sha256);
--> statement-breakpoint
CREATE TRIGGER removed_content_blob_append_only BEFORE UPDATE ON removed_content_blob
WHEN NEW.id IS NOT OLD.id OR NEW.removed_content_id IS NOT OLD.removed_content_id
  OR NEW.sha256 IS NOT OLD.sha256
BEGIN
    SELECT RAISE(ABORT, 'removed_content_blob: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER removed_content_blob_never_deleted BEFORE DELETE ON removed_content_blob
BEGIN
    SELECT RAISE(ABORT, 'removed_content_blob: append-only');
END;
--> statement-breakpoint
CREATE TABLE full_copy_crdt09 (
    id                TEXT PRIMARY KEY NOT NULL,
    source_version_id TEXT NOT NULL REFERENCES source_version (id),
    original_blob     TEXT NOT NULL REFERENCES blob (sha256),
    requested_at      TEXT NOT NULL,
    made_on_device    TEXT NOT NULL CHECK (length(trim(made_on_device)) > 0)
);
--> statement-breakpoint
INSERT INTO full_copy_crdt09 (id, source_version_id, original_blob, requested_at, made_on_device)
SELECT id, source_version_id, original_blob, requested_at, made_on_device FROM full_copy;
--> statement-breakpoint
DROP TABLE full_copy;
--> statement-breakpoint
ALTER TABLE full_copy_crdt09 RENAME TO full_copy;
--> statement-breakpoint
CREATE UNIQUE INDEX full_copy_merge ON full_copy (source_version_id);
--> statement-breakpoint
CREATE TRIGGER full_copy_holds_the_original BEFORE INSERT ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM source_version WHERE id = NEW.source_version_id
      AND archive_hash = NEW.original_blob)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: the original must be the bytes the version was fingerprinted from');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_not_of_a_repository BEFORE INSERT ON full_copy
WHEN EXISTS (
    SELECT 1 FROM source_version v JOIN source s ON s.id = v.source_id
    WHERE v.id = NEW.source_version_id AND s.type = 'repository')
BEGIN
    SELECT RAISE(ABORT, 'full_copy: a repository version has none, its commit can be fetched again');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_append_only BEFORE UPDATE ON full_copy
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.original_blob IS NOT OLD.original_blob OR NEW.requested_at IS NOT OLD.requested_at
  OR NEW.made_on_device IS NOT OLD.made_on_device
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_removal_only BEFORE DELETE ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TABLE full_copy_extraction_crdt09 (
    id                   TEXT PRIMARY KEY NOT NULL,
    source_version_id    TEXT NOT NULL REFERENCES full_copy (source_version_id),
    source_extraction_id TEXT NOT NULL REFERENCES source_extraction (id),
    text_blob            TEXT NOT NULL REFERENCES blob (sha256)
);
--> statement-breakpoint
INSERT INTO full_copy_extraction_crdt09
    (id, source_version_id, source_extraction_id, text_blob)
SELECT id, source_version_id, source_extraction_id, text_blob FROM full_copy_extraction;
--> statement-breakpoint
DROP TABLE full_copy_extraction;
--> statement-breakpoint
ALTER TABLE full_copy_extraction_crdt09 RENAME TO full_copy_extraction;
--> statement-breakpoint
CREATE UNIQUE INDEX full_copy_extraction_merge
    ON full_copy_extraction (source_version_id, source_extraction_id);
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_of_its_version BEFORE INSERT ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM source_extraction
    WHERE id = NEW.source_extraction_id AND source_version_id = NEW.source_version_id)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: the extraction belongs to another version');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_append_only BEFORE UPDATE ON full_copy_extraction
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.source_extraction_id IS NOT OLD.source_extraction_id
  OR NEW.text_blob IS NOT OLD.text_blob
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_only BEFORE DELETE ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_records_hashes BEFORE DELETE ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content_blob
    WHERE removed_content_id = OLD.source_version_id AND sha256 = OLD.text_blob)
  AND NOT EXISTS (
    SELECT 1 FROM full_copy WHERE source_version_id <> OLD.source_version_id
      AND original_blob = OLD.text_blob
    UNION ALL
    SELECT 1 FROM full_copy_extraction WHERE source_version_id <> OLD.source_version_id
      AND text_blob = OLD.text_blob)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: record the file hashes in removed_content_blob before removal');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_removal_records_hashes BEFORE DELETE ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content_blob
    WHERE removed_content_id = OLD.source_version_id AND sha256 = OLD.original_blob)
  AND NOT EXISTS (
    SELECT 1 FROM full_copy WHERE source_version_id <> OLD.source_version_id
      AND original_blob = OLD.original_blob
    UNION ALL
    SELECT 1 FROM full_copy_extraction WHERE source_version_id <> OLD.source_version_id
      AND text_blob = OLD.original_blob)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: record the file hashes in removed_content_blob before removal');
END;
--> statement-breakpoint
CREATE TABLE relies_on_crdt09 (
    id                TEXT PRIMARY KEY NOT NULL,
    source_id         TEXT NOT NULL REFERENCES source (id),
    primary_source_id TEXT NOT NULL REFERENCES source (id),
    CHECK (source_id <> primary_source_id)
);
--> statement-breakpoint
INSERT INTO relies_on_crdt09 (id, source_id, primary_source_id)
SELECT id, source_id, primary_source_id FROM relies_on;
--> statement-breakpoint
DROP TABLE relies_on;
--> statement-breakpoint
ALTER TABLE relies_on_crdt09 RENAME TO relies_on;
--> statement-breakpoint
CREATE UNIQUE INDEX relies_on_merge ON relies_on (source_id, primary_source_id);
--> statement-breakpoint
CREATE TRIGGER relies_on_append_only BEFORE UPDATE ON relies_on
WHEN NEW.id IS NOT OLD.id OR NEW.source_id IS NOT OLD.source_id
  OR NEW.primary_source_id IS NOT OLD.primary_source_id
BEGIN
    SELECT RAISE(ABORT, 'relies_on: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER relies_on_never_deleted BEFORE DELETE ON relies_on
BEGIN
    SELECT RAISE(ABORT, 'relies_on: append-only');
END;
