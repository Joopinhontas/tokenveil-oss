-- A session of the public API is stored like a share between colleagues, but
-- it answers only to the account that opened it. Without this mark, whoever
-- held its identifier restored its values through the routes of shares.
ALTER TABLE mapping_shares ADD COLUMN owner_only INTEGER NOT NULL DEFAULT 0;
