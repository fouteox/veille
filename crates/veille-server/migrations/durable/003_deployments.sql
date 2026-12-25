-- The versions of the application, numbered in the order in which Veille met them. "seen_at": when, in seconds.
CREATE TABLE deployment (id INTEGER PRIMARY KEY, release TEXT NOT NULL UNIQUE, seen_at INTEGER NOT NULL);

-- Those that the issues already know.
INSERT INTO deployment (release, seen_at)
SELECT release, 0 FROM (SELECT first_release AS release FROM issue UNION SELECT last_release FROM issue)
WHERE release <> '';

-- The last source whose version was read in the file of each day. Null, the file is read again for its versions alone.
ALTER TABLE tracked ADD COLUMN source INTEGER;

-- The last version met when the issue was resolved at the next deployment: the later ones alone can bring it back.
-- Null for any other choice.
ALTER TABLE issue ADD COLUMN after_deployment INTEGER;
CREATE INDEX issue_waiting ON issue (type, entry_kind, entry_key, query_key, class, location, after_deployment)
    WHERE after_deployment IS NOT NULL;

-- The last occurrence that counts: "latest" leaves out those of the versions that an issue no longer looks at.
ALTER TABLE issue ADD COLUMN counted_us INTEGER GENERATED ALWAYS AS (json_extract(latest, '$[0]'));

-- The oldest issues leave every ten seconds: without it, all of them would be read each time.
CREATE INDEX issue_last ON issue (last_us);
