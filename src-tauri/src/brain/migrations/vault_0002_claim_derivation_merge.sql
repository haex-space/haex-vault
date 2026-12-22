CREATE TABLE claim_derivation_crdt09 (
    id            TEXT PRIMARY KEY NOT NULL,
    claim_id      TEXT NOT NULL REFERENCES claim (id),
    from_claim_id TEXT NOT NULL REFERENCES claim (id),
    CHECK (claim_id <> from_claim_id)
);
--> statement-breakpoint
INSERT INTO claim_derivation_crdt09 (id, claim_id, from_claim_id)
SELECT id, claim_id, from_claim_id FROM claim_derivation;
--> statement-breakpoint
DROP TABLE claim_derivation;
--> statement-breakpoint
ALTER TABLE claim_derivation_crdt09 RENAME TO claim_derivation;
--> statement-breakpoint
CREATE UNIQUE INDEX claim_derivation_merge
    ON claim_derivation (claim_id, from_claim_id);
--> statement-breakpoint
CREATE TRIGGER claim_derivation_append_only BEFORE UPDATE ON claim_derivation
WHEN NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id
  OR NEW.from_claim_id IS NOT OLD.from_claim_id
BEGIN
    SELECT RAISE(ABORT, 'claim_derivation: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER claim_derivation_never_deleted BEFORE DELETE ON claim_derivation
BEGIN
    SELECT RAISE(ABORT, 'claim_derivation: append-only');
END;
