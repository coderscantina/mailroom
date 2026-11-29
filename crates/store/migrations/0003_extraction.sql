-- Milestone 05: extracted links and codes. Upgrade behavior: existing mail keeps no row here
-- and reads as having no links and no codes, as its counts in `messages` already say.
--
-- Keyed by messages.rowid, one row per message with at least one link or code. The primary
-- link and code sit in their own columns, so a wait for one reads no JSON.
CREATE TABLE message_extract (
    message INTEGER PRIMARY KEY,
    -- JSON arrays of the API's Link and Code, in extraction order.
    links TEXT NOT NULL,
    codes TEXT NOT NULL,
    primary_link TEXT,
    primary_code TEXT
) STRICT;

-- Every way of deleting a message takes its extraction with it.
CREATE TRIGGER message_extract_delete AFTER DELETE ON messages BEGIN
    DELETE FROM message_extract WHERE message = old.rowid;
END;
