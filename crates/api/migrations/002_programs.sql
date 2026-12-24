CREATE TABLE programs (
    -- AUTOINCREMENT never reuses the number of a deleted program, so a page that
    -- is still open can't rename or delete a newer one by mistake.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    -- The name in lowercase, so that names differing only in case are the same.
    lookup_name TEXT NOT NULL UNIQUE,
    -- In UTC, such as 2026-12-24T19:02:30Z.
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    -- The weeks and exercises the program was made from, as JSON.
    settings TEXT NOT NULL,
    -- The sets, reps and percentages, as JSON. They are stored as well as the
    -- settings so that a saved program stays the same when the rules change.
    program TEXT NOT NULL
);
