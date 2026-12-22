-- Remote servers whose tools the conversations may use. The address never
-- changes: what was reviewed, and the accounts, belong to it.
CREATE TABLE connectors (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    -- 'oauth': each user signs in. 'key': one key for all. 'none'.
    auth TEXT NOT NULL CHECK (auth IN ('oauth', 'key', 'none')),
    enabled INTEGER NOT NULL DEFAULT 0,
    -- It may receive real values in place of tokens.
    real_values INTEGER NOT NULL DEFAULT 0,
    -- JSON list of the exact hosts that may be inside the company network.
    private_hosts TEXT NOT NULL DEFAULT '[]',
    key_sealed BLOB,
    -- Identity of this application at the authorization server.
    client_sealed BLOB,
    created_at REAL NOT NULL
) STRICT;

-- Tools that the server described. Nothing is usable before an administrator
-- has read the very definition that the server gives.
CREATE TABLE connector_tools (
    connector_id INTEGER NOT NULL REFERENCES connectors ON DELETE CASCADE,
    name TEXT NOT NULL,
    -- The latest definition received, and its digest.
    definition_sealed BLOB NOT NULL,
    digest TEXT NOT NULL,
    -- Digest of the definition that was reviewed.
    reviewed TEXT,
    usable INTEGER NOT NULL DEFAULT 0,
    -- The administrator says that it only reads. Otherwise each call asks.
    reads INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (connector_id, name)
) STRICT;

-- The account of one user at one server.
CREATE TABLE connector_accounts (
    connector_id INTEGER NOT NULL REFERENCES connectors ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    tokens_sealed BLOB NOT NULL,
    connected_at REAL NOT NULL,
    PRIMARY KEY (connector_id, username)
) STRICT;
CREATE INDEX connector_accounts_user ON connector_accounts (username);

-- Connectors that a user turned on in a conversation.
CREATE TABLE conversation_connectors (
    conversation_id INTEGER NOT NULL REFERENCES conversations ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    connector_id INTEGER NOT NULL REFERENCES connectors ON DELETE CASCADE,
    PRIMARY KEY (conversation_id, username, connector_id)
) STRICT;
CREATE INDEX conversation_connectors_user ON conversation_connectors (username);
CREATE INDEX conversation_connectors_connector ON conversation_connectors (connector_id);
