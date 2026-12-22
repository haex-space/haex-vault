CREATE TABLE archive_location_report_crdt09 (
    id                TEXT PRIMARY KEY NOT NULL,
    sha256            TEXT NOT NULL REFERENCES blob (sha256),
    vault_device_uuid TEXT NOT NULL
        REFERENCES known_devices (vault_device_uuid) ON DELETE CASCADE,
    present           INTEGER NOT NULL CHECK (present IN (0, 1)),
    checked_at        TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO archive_location_report_crdt09
    (id, sha256, vault_device_uuid, present, checked_at)
SELECT id, sha256, vault_device_uuid, present, checked_at
FROM archive_location_report;
--> statement-breakpoint
DROP TABLE archive_location_report;
--> statement-breakpoint
ALTER TABLE archive_location_report_crdt09 RENAME TO archive_location_report;
--> statement-breakpoint
CREATE UNIQUE INDEX archive_location_report_merge
    ON archive_location_report (sha256, vault_device_uuid);
