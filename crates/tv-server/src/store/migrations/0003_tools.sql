-- What a reply asked of the tools. The step holds tokens in place of real
-- values, like a message.
CREATE TABLE tool_steps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id INTEGER NOT NULL REFERENCES conversations ON DELETE CASCADE,
    question_id INTEGER NOT NULL REFERENCES messages ON DELETE CASCADE,
    -- NULL as long as there is no reply.
    reply_id INTEGER REFERENCES messages ON DELETE SET NULL,
    step_sealed BLOB NOT NULL
) STRICT;
CREATE INDEX tool_steps_conversation ON tool_steps (conversation_id);
CREATE INDEX tool_steps_question ON tool_steps (question_id);
CREATE INDEX tool_steps_reply ON tool_steps (reply_id);

-- Tools that a user turned on in a conversation. No row: none.
CREATE TABLE conversation_tools (
    conversation_id INTEGER NOT NULL REFERENCES conversations ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE REFERENCES users ON DELETE CASCADE,
    web INTEGER NOT NULL,
    code INTEGER NOT NULL,
    -- Code runs without asking each time.
    trusted INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, username)
) STRICT;
CREATE INDEX conversation_tools_user ON conversation_tools (username);
