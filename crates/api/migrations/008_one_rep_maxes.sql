-- The most the user can lift once, as they entered it, to show percentages in kg.
CREATE TABLE one_rep_maxes (
    -- A name and not a row in exercises, because a program can have exercises that
    -- aren't in the list.
    lookup_name TEXT PRIMARY KEY NOT NULL,
    exercise TEXT NOT NULL,
    weight_kg REAL NOT NULL,
    -- In UTC, such as 2026-12-24T19:02:30Z.
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
