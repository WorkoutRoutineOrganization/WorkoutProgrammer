-- 1RMs that the user tested by lifting them. Unlike one_rep_maxes, which only has the
-- one that the plan's percentages use now, these are kept to follow a lift over time.
CREATE TABLE one_rep_max_tests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- A name and not a row in exercises, as in the other logs.
    exercise TEXT NOT NULL,
    lookup_name TEXT NOT NULL,
    -- The date where the user was, such as 2026-12-24.
    performed_on TEXT NOT NULL,
    weight_kg REAL NOT NULL,
    -- A day has one 1RM for a lift. Saving it again corrects it.
    UNIQUE (lookup_name, performed_on)
);
