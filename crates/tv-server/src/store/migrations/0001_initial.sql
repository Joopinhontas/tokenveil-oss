-- Columns named "*_sealed" hold values encrypted with the master key.

CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value BLOB NOT NULL
) STRICT;

-- One JSON document per group of settings.
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value_sealed BLOB NOT NULL
) STRICT;

CREATE TABLE users (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    source TEXT NOT NULL CHECK (source IN ('local', 'ldap', 'oidc')),
    role TEXT NOT NULL DEFAULT 'user' CHECK (role IN ('user', 'admin')),
    password_hash TEXT,
    oidc_issuer TEXT,
    oidc_subject TEXT,
    -- Directory or SSO groups seen at the last login, as a JSON list.
    groups TEXT NOT NULL DEFAULT '[]',
    tenant TEXT,
    created_at REAL NOT NULL,
    last_login_at REAL,
    UNIQUE (oidc_issuer, oidc_subject)
) STRICT;

CREATE TABLE web_sessions (
    token_hash TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    created_at REAL NOT NULL,
    expires_at REAL NOT NULL
) STRICT;
CREATE INDEX web_sessions_user ON web_sessions (username);

CREATE TABLE preferences (
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (username, key)
) STRICT;

CREATE TABLE projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Owner.
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    name_sealed BLOB NOT NULL,
    description_sealed BLOB NOT NULL,
    instructions_sealed BLOB NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    -- What every employee may do, on top of the members.
    everyone TEXT CHECK (everyone IN ('use', 'edit')),
    -- Grows whenever the instructions or the knowledge change.
    revision INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL
) STRICT;
CREATE INDEX projects_user ON projects (username);

CREATE TABLE project_members (
    project_id INTEGER NOT NULL REFERENCES projects ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('use', 'edit')),
    PRIMARY KEY (project_id, username)
) STRICT;
CREATE INDEX project_members_user ON project_members (username);

-- A star belongs to the one who set it, also in a shared project.
CREATE TABLE project_stars (
    project_id INTEGER NOT NULL REFERENCES projects ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    PRIMARY KEY (project_id, username)
) STRICT;
CREATE INDEX project_stars_user ON project_stars (username);

-- Knowledge of a project: the text only, never the original file.
CREATE TABLE project_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('text', 'file')),
    name_sealed BLOB NOT NULL,
    content_sealed BLOB NOT NULL,
    -- Bytes as received, and an estimate for the context of a model.
    size INTEGER NOT NULL,
    tokens INTEGER NOT NULL,
    created_by TEXT NOT NULL,
    created_at REAL NOT NULL
) STRICT;
CREATE INDEX project_items_project ON project_items (project_id);

CREATE TABLE conversations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    -- Derived from what the user typed, so it may hold real values.
    title_sealed BLOB NOT NULL,
    -- Still the default title: the first message replaces it.
    untitled INTEGER NOT NULL DEFAULT 0,
    favorite INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL,
    mapping_sealed BLOB,
    -- Project that the conversation belongs to. Deleting a project must first
    -- take its values out of the mapping: see `Store::detach`.
    project_id INTEGER REFERENCES projects
) STRICT;
CREATE INDEX conversations_project ON conversations (project_id);
CREATE INDEX conversations_user ON conversations (username);

CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id INTEGER NOT NULL REFERENCES conversations ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    -- What was sent to or received from the provider.
    content_sealed BLOB NOT NULL,
    -- Sent without anonymisation, at the user's request.
    clear INTEGER NOT NULL,
    created_at REAL NOT NULL,
    provider TEXT,
    model TEXT,
    -- Contract that paid for a reply: a company connection, or 0 for the
    -- user's own account. NULL when unknown.
    connection_id INTEGER,
    -- Project items that a reply could read, as JSON: identifiers only.
    knowledge TEXT
) STRICT;
CREATE INDEX messages_conversation ON messages (conversation_id);

CREATE TABLE custom_terms (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    term_sealed BLOB NOT NULL,
    is_regex INTEGER NOT NULL,
    label TEXT NOT NULL,
    created_by TEXT,
    created_at REAL NOT NULL,
    locked INTEGER NOT NULL,
    -- NULL: applies to everyone.
    scope_username TEXT COLLATE NOCASE
) STRICT;

CREATE TABLE api_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    label TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    prefix TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('api', 'extension')),
    created_at REAL NOT NULL,
    last_used_at REAL,
    expires_at REAL,
    revoked INTEGER NOT NULL DEFAULT 0,
    calls_today INTEGER NOT NULL DEFAULT 0,
    calls_day TEXT
) STRICT;
CREATE INDEX api_keys_user ON api_keys (username);

CREATE TABLE mapping_shares (
    share_code TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    title_sealed BLOB,
    -- NULL once revoked or expired: the real values are then gone for good.
    mapping_sealed BLOB,
    preview_sealed BLOB NOT NULL,
    created_at REAL NOT NULL,
    expires_at REAL,
    revoked INTEGER NOT NULL DEFAULT 0,
    uses INTEGER NOT NULL DEFAULT 0,
    last_used_at REAL,
    export_allowed INTEGER NOT NULL
) STRICT;
CREATE INDEX mapping_shares_user ON mapping_shares (username);

CREATE TABLE file_jobs (
    job_id TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    ext TEXT NOT NULL,
    mapping_sealed BLOB NOT NULL,
    created_at REAL NOT NULL
) STRICT;
CREATE INDEX file_jobs_user ON file_jobs (username);

-- Sessions of the transparent gateway.
CREATE TABLE gateway_sessions (
    id TEXT PRIMARY KEY,
    mapping_sealed BLOB NOT NULL,
    updated_at REAL NOT NULL
) STRICT;

CREATE TABLE ldap_tenants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    group_dn TEXT NOT NULL
) STRICT;

-- AI accounts connected by an employee for personal use. Usable only while the
-- connection policy allows it.
CREATE TABLE personal_accounts (
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    provider TEXT NOT NULL,
    credentials_sealed BLOB NOT NULL,
    created_at REAL NOT NULL,
    PRIMARY KEY (username, provider)
) STRICT;

-- AI contracts connected by an administrator for the company.
CREATE TABLE connections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL,
    name TEXT NOT NULL,
    credentials_sealed BLOB NOT NULL,
    hint TEXT NOT NULL,
    -- JSON lists. An empty list means every model, or every user.
    allowed_models TEXT NOT NULL,
    groups TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL,
    -- Comes from the configuration of the server, so not editable.
    managed INTEGER NOT NULL DEFAULT 0,
    -- What the provider answered last, as far as the contract is concerned.
    state TEXT NOT NULL DEFAULT 'ok'
        CHECK (state IN ('ok', 'exhausted', 'revoked', 'unreachable')),
    detail TEXT NOT NULL DEFAULT '',
    checked_at REAL
) STRICT;
CREATE UNIQUE INDEX connections_default ON connections (is_default) WHERE is_default;

-- Tokens used, summed per day. Rows outlive the user and the connection.
CREATE TABLE usage_daily (
    day TEXT NOT NULL,
    username TEXT NOT NULL,
    -- 0 for a personal account.
    connection_id INTEGER NOT NULL,
    connection_name TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    requests INTEGER NOT NULL,
    input_tokens INTEGER NOT NULL,
    output_tokens INTEGER NOT NULL,
    PRIMARY KEY (day, username, connection_id, provider, model)
) STRICT, WITHOUT ROWID;

-- Who did what, without any real value. Rows outlive the user.
CREATE TABLE audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at REAL NOT NULL,
    username TEXT NOT NULL,
    event TEXT NOT NULL,
    target TEXT,
    conversation_id INTEGER,
    entity_counts TEXT NOT NULL,
    total_replaced INTEGER NOT NULL
) STRICT;
CREATE INDEX audit_log_event ON audit_log (event, id);

-- Every request to an AI provider, sent or blocked.
CREATE TABLE activity (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL COLLATE NOCASE,
    record TEXT NOT NULL
) STRICT;
CREATE INDEX activity_user ON activity (username, id);
