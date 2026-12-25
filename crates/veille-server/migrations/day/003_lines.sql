-- The lines of the log, gathered in compressed blocks of about 256 KiB: a row for each would take eight times more room.
-- "id": number of the first line of the block, in the order of reception. "level": the highest one. "size": of the texts.
-- "filter": what the block may hold, to search without reading it. NULL for an open block, which will be gathered with
-- the next ones. It comes before the block, which SQLite then reads only when it is asked for.
CREATE TABLE line (
    id INTEGER PRIMARY KEY, lines INTEGER NOT NULL, first_us INTEGER NOT NULL, last_us INTEGER NOT NULL,
    level INTEGER NOT NULL, size INTEGER NOT NULL, filter BLOB, block BLOB NOT NULL
);
CREATE INDEX line_open ON line (size) WHERE filter IS NULL;
