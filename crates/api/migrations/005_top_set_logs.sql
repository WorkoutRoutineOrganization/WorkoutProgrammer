-- What was actually lifted for a program's top sets.
CREATE TABLE top_set_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The planned top set this was. The program becomes NULL when it is deleted,
    -- so that the log stays part of the exercise's history.
    program_id INTEGER REFERENCES programs (id) ON DELETE SET NULL,
    -- Counted from 1.
    week INTEGER NOT NULL,
    day TEXT NOT NULL,
    -- A name and not a row in exercises, because a program can have exercises that
    -- aren't in the list.
    exercise TEXT NOT NULL,
    lookup_name TEXT NOT NULL,
    -- The date where the user was, such as 2026-12-24.
    performed_on TEXT NOT NULL,
    weight_kg REAL NOT NULL,
    reps INTEGER NOT NULL,
    rpe REAL NOT NULL,
    -- Each planned top set has one log. Logs of deleted programs don't clash,
    -- because NULLs are never equal.
    UNIQUE (program_id, week, day, lookup_name)
);

-- For following one exercise over time, across programs.
CREATE INDEX top_set_logs_by_exercise ON top_set_logs (lookup_name, performed_on);
