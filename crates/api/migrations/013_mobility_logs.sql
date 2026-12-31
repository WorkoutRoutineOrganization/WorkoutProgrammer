-- The mobility drills that were done after a workout.
CREATE TABLE mobility_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- These work as in top_set_logs.
    program_id INTEGER REFERENCES programs (id) ON DELETE SET NULL,
    week INTEGER NOT NULL,
    day TEXT NOT NULL,
    -- Such as ankles.
    position TEXT NOT NULL,
    performed_on TEXT NOT NULL,
    -- What the program prescribed, kept for when it is deleted.
    step TEXT NOT NULL,
    name TEXT NOT NULL,
    planned_sets INTEGER NOT NULL,
    seconds_per_set INTEGER NOT NULL,
    sets_done INTEGER NOT NULL,
    -- NULL for drills without added weight.
    weight_kg REAL,
    UNIQUE (program_id, week, day, position)
);

-- For following one position over time, across programs.
CREATE INDEX mobility_logs_by_position ON mobility_logs (position, performed_on);
