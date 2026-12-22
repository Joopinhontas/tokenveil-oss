-- What a person lets the AI remember from one conversation to the next. Theirs
-- alone: no query gives a line to anybody else.

-- Since when the person has had it on. NULL: off, as it is at first.
ALTER TABLE users ADD COLUMN memory_since REAL;

CREATE TABLE memory_lines (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    -- NULL: for the conversations out of any project.
    project_id INTEGER REFERENCES projects ON DELETE CASCADE,
    -- The person has not said yet whether to keep it: it is used nowhere.
    proposed INTEGER NOT NULL,
    line_sealed BLOB NOT NULL,
    -- Where the person said it, as long as that conversation exists.
    conversation_id INTEGER REFERENCES conversations ON DELETE SET NULL,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL
) STRICT;
CREATE INDEX memory_lines_user ON memory_lines (username);
CREATE INDEX memory_lines_project ON memory_lines (project_id);
CREATE INDEX memory_lines_conversation ON memory_lines (conversation_id);

-- Opened without memory: none is read there, and none is written.
ALTER TABLE conversations ADD COLUMN without_memory INTEGER NOT NULL DEFAULT 0;
-- Last message that was read to look for something to remember.
ALTER TABLE conversations ADD COLUMN remembered_to INTEGER NOT NULL DEFAULT 0;

-- What the readers must know about a reply. `memory` is the number of lines
-- that went with it, on the question too.
ALTER TABLE messages ADD COLUMN memory INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN truncated INTEGER NOT NULL DEFAULT 0;
-- The page saw a whole text being pasted into the question: not the words of
-- its author, as far as anybody knows.
ALTER TABLE messages ADD COLUMN pasted INTEGER NOT NULL DEFAULT 0;
-- Tools that the provider refused: the reply was made without them.
ALTER TABLE messages ADD COLUMN left_out TEXT CHECK (left_out IN ('tools', 'connectors'));
