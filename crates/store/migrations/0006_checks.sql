-- Milestone 09: the cached HTML and link checks. Upgrade behavior: existing mail has no row
-- here. Its HTML check runs on the first request, and its link check reads as never run.
--
-- Keyed by messages.rowid, at most one row per message. Deleting a message deletes its row.
CREATE TABLE message_checks (
    message INTEGER PRIMARY KEY,
    -- The caniemail revision and check version the HTML check ran with, and the API's
    -- HtmlCheck as JSON. A row with another version is computed again.
    html_version TEXT,
    html TEXT,
    -- When the last link check finished, Unix milliseconds, and its LinkCheck array as JSON.
    links_at INTEGER,
    links TEXT
) STRICT;
