# WorkoutProgrammer
A rewrite of the workoutroutinegenerator as an application

It creates one week of workouts from your exercises, the days you want to do them on, and the week's intensity and volume. Sets, reps and percentages follow Prilepin's table.

## Run it
With [Rust](https://rustup.rs) installed:

```
cargo run
```

Then open http://localhost:3000. Set the `PORT` environment variable to use another port.

Run the tests with `cargo test --workspace`.

## How a week is chosen
Intensity picks the row of [Prilepin's table](https://torokhtiy.com/blogs/guides/prilepins-chart), and volume picks the minimum, optimal or maximum total reps in that row. Each exercise gets this work on each of its days:

| Intensity | % of 1RM | Low volume | Medium volume | High volume |
|---|---|---|---|---|
| Light | 60 | 6 × 3 | 6 × 4 | 6 × 5 |
| Moderate | 75 | 4 × 3 | 6 × 3 | 6 × 4 |
| Heavy | 85 | 5 × 2 | 5 × 3 | 10 × 2 |
| Max | 90 | 4 × 1 | 7 × 1 | 5 × 2 |

The table sets the total reps and the allowed reps per set. How they are split into sets is this project's choice.

The table comes from training records of the snatch and the clean and jerk, so using it for other exercises is [an extrapolation](https://catalystathletics.com/article/2229/Prilepins-Table-for-Olympic-Weightlifting/). It also covers one exercise in one workout, and doesn't limit the total work across a workout or week.

## Layout
- `crates/core`: the generator, with no web code
- `crates/api`: the HTTP API, which also serves the page
- `frontend`: the web page

## API
`POST /api/week`

```json
{
  "intensity": "moderate",
  "volume": "medium",
  "exercises": [{ "name": "Snatch", "days": ["monday", "thursday"] }]
}
```

Intensity is `light`, `moderate`, `heavy` or `max`. Volume is `low`, `medium` or `high`. A request that can't be used returns an `error` message.
