-- Milestone 02: the first schema. Upgrade behavior: none, it creates every table. Later
-- migrations must keep existing mail readable, and a database with a migration this binary
-- does not know is refused at startup.
--
-- Times are Unix milliseconds in UTC. Message ids are ULIDs as 16 big-endian bytes, so
-- comparing two ids compares their arrival order.

CREATE TABLE inboxes (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    -- Retention caps. NULL turns a cap off.
    max_messages INTEGER DEFAULT 1000,
    max_age_hours INTEGER DEFAULT 168,
    plus_address_tags INTEGER NOT NULL DEFAULT 1,
    -- Kept by the writer in the transaction that changes messages, so lists never count.
    total INTEGER NOT NULL DEFAULT 0,
    unread INTEGER NOT NULL DEFAULT 0,
    latest_at INTEGER
) STRICT;

-- The summary a list shows, plus what only the SMTP session knows. Bodies and parts are cut
-- from the raw message on read.
CREATE TABLE messages (
    rowid INTEGER PRIMARY KEY,
    id BLOB NOT NULL,
    inbox_id INTEGER NOT NULL REFERENCES inboxes (id),
    received_at INTEGER NOT NULL,
    date INTEGER,
    message_id TEXT,
    subject TEXT NOT NULL,
    -- JSON: { from, to, cc, bcc, reply_to }, each address { name, address }.
    addresses TEXT NOT NULL,
    snippet TEXT NOT NULL,
    size INTEGER NOT NULL,
    attachment_count INTEGER NOT NULL,
    -- Filled by extraction in milestone 05.
    link_count INTEGER NOT NULL DEFAULT 0,
    code_count INTEGER NOT NULL DEFAULT 0,
    has_html INTEGER NOT NULL,
    read INTEGER NOT NULL DEFAULT 0,
    mail_from TEXT NOT NULL,
    -- JSON array of the envelope recipients.
    rcpt_to TEXT NOT NULL,
    smtp_username TEXT,
    client_addr TEXT,
    helo TEXT,
    parse_error TEXT
) STRICT;

CREATE UNIQUE INDEX messages_id ON messages (id);
CREATE INDEX messages_inbox ON messages (inbox_id, id);
CREATE INDEX messages_message_id ON messages (message_id);

CREATE TABLE message_tags (
    message INTEGER NOT NULL,
    position INTEGER NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (message, position)
) STRICT, WITHOUT ROWID;

CREATE INDEX message_tags_tag ON message_tags (tag, message);

-- The message as received, zstd-compressed, keyed by messages.rowid. Its own table keeps
-- the blobs out of every scan of the summaries.
CREATE TABLE raw (
    message INTEGER PRIMARY KEY,
    zstd BLOB NOT NULL
) STRICT;

-- Keyed by messages.rowid. Contentless: only the index is stored, the text is not.
CREATE VIRTUAL TABLE search USING fts5 (
    subject,
    sender,
    recipients,
    cc,
    bcc,
    body,
    html_text,
    headers,
    content = '',
    contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2'
);
