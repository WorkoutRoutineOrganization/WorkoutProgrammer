-- How many volume dropsets followed a top set.

-- What the program prescribed, or NULL if it had no dropsets there. Kept with the
-- log, because the number done says little without it and programs can be deleted.
ALTER TABLE top_set_logs ADD COLUMN planned_dropsets INTEGER;

-- NULL until it is logged, which isn't the same as doing none.
ALTER TABLE top_set_logs ADD COLUMN dropsets_done INTEGER;

-- Top sets of more than 5 reps are followed by dropsets.
UPDATE top_set_logs SET planned_dropsets = (
    SELECT exercise.value ->> '$.sets'
    FROM programs,
         json_each(programs.program, '$.weeks[' || (top_set_logs.week - 1) || '].workouts') AS workout,
         json_each(workout.value, '$.exercises') AS exercise
    WHERE programs.id = top_set_logs.program_id
      AND workout.value ->> '$.day' = top_set_logs.day
      AND lower(exercise.value ->> '$.name') = lower(top_set_logs.exercise)
      AND exercise.value ->> '$.top_set.reps' > 5
);
