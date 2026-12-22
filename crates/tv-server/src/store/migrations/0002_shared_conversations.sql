-- A conversation of a project that the members may read and continue.
ALTER TABLE conversations ADD COLUMN shared INTEGER NOT NULL DEFAULT 0;

-- Who wrote a message, or who asked for a reply. Kept after the account is
-- gone: the conversation belongs to all who can read it.
ALTER TABLE messages ADD COLUMN author TEXT COLLATE NOCASE NOT NULL DEFAULT '';
UPDATE messages SET author =
    (SELECT username FROM conversations c WHERE c.id = messages.conversation_id);

-- Last message that a user has seen in a conversation.
CREATE TABLE conversation_reads (
    conversation_id INTEGER NOT NULL REFERENCES conversations ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    read_to INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, username)
) STRICT;
CREATE INDEX conversation_reads_user ON conversation_reads (username);
