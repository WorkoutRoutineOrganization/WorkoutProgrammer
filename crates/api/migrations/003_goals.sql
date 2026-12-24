-- Goals now say what an exercise is trained for, not what kind of lift it is.
-- Each exercise keeps its reps. Bodybuilding keeps its name.
UPDATE exercises SET goal = CASE goal
    WHEN 'olympic_lift' THEN 'competition'
    WHEN 'pull' THEN 'max_power'
    WHEN 'strength' THEN 'general_strength'
END
WHERE goal IN ('olympic_lift', 'pull', 'strength');
