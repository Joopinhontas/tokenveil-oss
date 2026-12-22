-- The question carries the text of a file, as the server judged it: by the
-- header that the page writes, or by the lines it read from that file itself.
-- Never from the header alone, which anybody can type or leave out.
ALTER TABLE messages ADD COLUMN document INTEGER NOT NULL DEFAULT 0;
