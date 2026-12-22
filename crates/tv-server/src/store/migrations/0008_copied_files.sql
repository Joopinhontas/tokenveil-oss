-- The files masked with a mapping: their names and the tokens of each copy, to
-- say what is missing when one comes back. The files themselves are not kept.
ALTER TABLE mapping_shares ADD COLUMN files_sealed BLOB;
