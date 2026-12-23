//! Prilepin's table, and the set and rep schemes chosen from it.
//!
//! | % of 1RM | Reps per set | Total reps | Optimal total |
//! |----------|--------------|------------|---------------|
//! | 55-65    | 3-6          | 18-30      | 24            |
//! | 70-80    | 3-6          | 12-24      | 18            |
//! | 80-90    | 2-4          | 10-20      | 15            |
//! | 90+      | 1-2          | 4-10       | 7             |
//!
//! The totals apply to one exercise in one workout.
//! Source: <https://torokhtiy.com/blogs/guides/prilepins-chart>

use serde::{Deserialize, Serialize};

/// Which row of the table the week uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Intensity {
    Light,
    Moderate,
    Heavy,
    Max,
}

/// Where in the row's total rep range the week lands: its minimum, its optimal
/// total, or its maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Volume {
    Low,
    Medium,
    High,
}

/// The work to do for one exercise in one workout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Prescription {
    pub sets: u8,
    pub reps: u8,
    pub percent_of_one_rep_max: u8,
}

/// Looks up the scheme for a week's settings.
///
/// The table gives ranges, not schemes, so several set and rep splits can reach
/// the same total. The splits here are this project's choice: they keep most
/// workouts to four to seven sets. Heavy with high volume is the exception,
/// because sets of four at 85% leave little in reserve.
pub fn prescribe(intensity: Intensity, volume: Volume) -> Prescription {
    // The middle of each row's range. The top row has no upper limit, so it
    // uses the bottom.
    let percent_of_one_rep_max = match intensity {
        Intensity::Light => 60,
        Intensity::Moderate => 75,
        Intensity::Heavy => 85,
        Intensity::Max => 90,
    };
    let (sets, reps) = match (intensity, volume) {
        (Intensity::Light, Volume::Low) => (6, 3),
        (Intensity::Light, Volume::Medium) => (6, 4),
        (Intensity::Light, Volume::High) => (6, 5),
        (Intensity::Moderate, Volume::Low) => (4, 3),
        (Intensity::Moderate, Volume::Medium) => (6, 3),
        (Intensity::Moderate, Volume::High) => (6, 4),
        (Intensity::Heavy, Volume::Low) => (5, 2),
        (Intensity::Heavy, Volume::Medium) => (5, 3),
        (Intensity::Heavy, Volume::High) => (10, 2),
        (Intensity::Max, Volume::Low) => (4, 1),
        (Intensity::Max, Volume::Medium) => (7, 1),
        (Intensity::Max, Volume::High) => (5, 2),
    };
    Prescription {
        sets,
        reps,
        percent_of_one_rep_max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scheme_matches_prilepins_table() {
        // (row, % range, reps per set, [minimum, optimal, maximum] total reps)
        let table = [
            (Intensity::Light, 55..=65, 3..=6, [18, 24, 30]),
            (Intensity::Moderate, 70..=80, 3..=6, [12, 18, 24]),
            (Intensity::Heavy, 80..=90, 2..=4, [10, 15, 20]),
            (Intensity::Max, 90..=100, 1..=2, [4, 7, 10]),
        ];
        for (intensity, percents, reps, totals) in table {
            for (volume, total) in [Volume::Low, Volume::Medium, Volume::High]
                .into_iter()
                .zip(totals)
            {
                let scheme = prescribe(intensity, volume);
                let context = format!("{intensity:?} {volume:?}: {scheme:?}");
                assert_eq!(scheme.sets * scheme.reps, total, "{context}");
                assert!(reps.contains(&scheme.reps), "{context}");
                assert!(
                    percents.contains(&scheme.percent_of_one_rep_max),
                    "{context}"
                );
            }
        }
    }
}
