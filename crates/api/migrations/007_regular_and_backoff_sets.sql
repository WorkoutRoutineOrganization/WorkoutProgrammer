-- How many backoff sets followed a top set. As with dropsets, the planned number is
-- NULL if there were none there, and the number done is NULL until it is logged.
ALTER TABLE top_set_logs ADD COLUMN planned_backoff_sets INTEGER;
ALTER TABLE top_set_logs ADD COLUMN backoff_sets_done INTEGER;

-- Top sets of up to 5 reps are followed by backoff sets.
UPDATE top_set_logs SET planned_backoff_sets = (
    SELECT exercise.value ->> '$.sets'
    FROM programs,
         json_each(programs.program, '$.weeks[' || (top_set_logs.week - 1) || '].workouts') AS workout,
         json_each(workout.value, '$.exercises') AS exercise
    WHERE programs.id = top_set_logs.program_id
      AND workout.value ->> '$.day' = top_set_logs.day
      AND lower(exercise.value ->> '$.name') = lower(top_set_logs.exercise)
      AND exercise.value ->> '$.top_set.reps' <= 5
);

-- What was actually lifted for a program's exercises without a top set. One row
-- covers all sets of an exercise in a workout.
CREATE TABLE regular_set_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- These work as in top_set_logs.
    program_id INTEGER REFERENCES programs (id) ON DELETE SET NULL,
    week INTEGER NOT NULL,
    day TEXT NOT NULL,
    exercise TEXT NOT NULL,
    lookup_name TEXT NOT NULL,
    performed_on TEXT NOT NULL,
    -- 0 for an exercise done with bodyweight alone.
    weight_kg REAL NOT NULL,
    -- What the program prescribed, kept for when it is deleted.
    planned_sets INTEGER NOT NULL,
    sets_done INTEGER NOT NULL,
    reps INTEGER NOT NULL,
    -- NULL if not given, which doesn't mean that they were the same as the others.
    last_set_reps INTEGER,
    last_set_rpe REAL,
    UNIQUE (program_id, week, day, lookup_name)
);

-- For following one exercise over time, across programs.
CREATE INDEX regular_set_logs_by_exercise ON regular_set_logs (lookup_name, performed_on);
