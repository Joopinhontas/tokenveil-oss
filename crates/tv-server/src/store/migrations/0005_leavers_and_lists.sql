-- Last time that the directory or the SSO provider vouched for the account.
-- NULL for a local account, which nobody else vouches for.
ALTER TABLE users ADD COLUMN confirmed_at REAL;
-- Why nobody vouches for it any more. Cleared by the next sign-in.
ALTER TABLE users ADD COLUMN closed TEXT
    CHECK (closed IN ('gone', 'disabled', 'not_in_group'));
-- The upgrade puts nobody outside: the delays start now. Counting from the
-- last sign-in would stop at once the keys of whoever was away for a week.
UPDATE users SET confirmed_at = unixepoch() WHERE source <> 'local';

-- What the directory gives to one entry and never again (entryUUID,
-- objectGUID): the name of somebody who left can go to somebody else.
-- NULL until the directory says it.
ALTER TABLE users ADD COLUMN directory_id TEXT;

-- Opened by the SSO provider, whatever the source of the account.
ALTER TABLE web_sessions ADD COLUMN sso INTEGER NOT NULL DEFAULT 0;
-- Digest of the name that the provider gives to its own session.
ALTER TABLE web_sessions ADD COLUMN sso_session TEXT;
UPDATE web_sessions SET sso = 1
    WHERE username IN (SELECT username FROM users WHERE source = 'oidc');

-- Protected terms that come and go together: an imported list, or what the
-- directory knows. One sealed document: fifty thousand rows would be opened
-- one by one.
CREATE TABLE term_lists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK (kind IN ('import', 'directory')),
    name_sealed BLOB NOT NULL,
    terms_sealed BLOB NOT NULL,
    terms INTEGER NOT NULL,
    updated_by TEXT NOT NULL,
    updated_at REAL NOT NULL
) STRICT;
CREATE UNIQUE INDEX term_lists_directory ON term_lists (kind) WHERE kind = 'directory';
