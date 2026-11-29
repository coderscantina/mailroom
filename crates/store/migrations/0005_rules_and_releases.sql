-- Milestone 08: tag rules per inbox and the releases of a message. Upgrade behavior: both
-- tables start empty. Existing inboxes have no rules, so their mail keeps the tags it has,
-- and existing mail reads as never released. Nothing is retagged.

-- An inbox's rules in the order they run at ingest.
CREATE TABLE inbox_rules (
    inbox_id INTEGER NOT NULL REFERENCES inboxes (id),
    position INTEGER NOT NULL,
    -- A query in the search language.
    q TEXT NOT NULL,
    -- JSON array of normalized tag names.
    tags TEXT NOT NULL,
    PRIMARY KEY (inbox_id, position)
) STRICT, WITHOUT ROWID;

-- One row per release, keyed by messages.rowid. Never holds relay credentials.
CREATE TABLE message_releases (
    id BLOB PRIMARY KEY,
    message INTEGER NOT NULL,
    at INTEGER NOT NULL,
    -- JSON array of the recipients.
    rcpt_to TEXT NOT NULL,
    from_header TEXT,
    subject_prefix TEXT,
    ok INTEGER NOT NULL,
    reply TEXT NOT NULL
) STRICT;

CREATE INDEX message_releases_message ON message_releases (message);
