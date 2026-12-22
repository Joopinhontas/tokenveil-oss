-- The identifier that the directory gives now to the name of this account,
-- when it is not the one it was opened with: somebody else has the name, or
-- the company made its directory again. Only an administrator can tell.
ALTER TABLE users ADD COLUMN directory_new_id TEXT;
-- Whether the account was closed already when that was seen: its person had
-- left before, and the name may well belong to a newcomer.
ALTER TABLE users ADD COLUMN directory_new_late INTEGER NOT NULL DEFAULT 0;
