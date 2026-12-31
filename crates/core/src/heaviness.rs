//! How heavy the sets of a lift are: their average intensity, the reps with heavy
//! weights, and the INOL.

use serde::Serialize;

/// Reps from these percentages of the 1RM on are counted apart.
const HEAVY_PERCENT: f64 = 80.0;
const VERY_HEAVY_PERCENT: f64 = 90.0;

/// The highest percentage that INOL is calculated with. It has no limit close to 100%,
/// and no meaning from there on. This is what the heaviest planned sets have.
const MAX_INOL_PERCENT: f64 = 98.0;

/// Makes up for rounding in calculations with decimals.
const EPSILON: f64 = 1e-6;

/// Only has sets with a known percentage of the 1RM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Heaviness {
    pub reps: u32,
    /// The average of all reps. `None` without any.
    pub average_percent: Option<f64>,
    pub reps_at_80: u32,
    /// These are also in `reps_at_80`.
    pub reps_at_90: u32,
    pub inol: f64,
}

impl Heaviness {
    /// Adds equal sets.
    ///
    /// `margin` is how far below 80% or 90% they may be to count as that heavy, for
    /// weights that can't be loaded exactly.
    pub fn add(&mut self, sets: u8, reps: u8, percent: f64, margin: f64) {
        let added = u32::from(sets) * u32::from(reps);
        if added == 0 {
            return;
        }
        let earlier = self.average_percent.unwrap_or(0.0) * f64::from(self.reps);
        self.reps += added;
        self.average_percent = Some((earlier + percent * f64::from(added)) / f64::from(self.reps));
        let is_from = |limit: f64| percent + margin + EPSILON >= limit;
        if is_from(HEAVY_PERCENT) {
            self.reps_at_80 += added;
        }
        if is_from(VERY_HEAVY_PERCENT) {
            self.reps_at_90 += added;
        }
        self.inol += inol(added, percent);
    }
}

/// Hristo Hristov's intensity number of lifts, which combines volume and intensity.
fn inol(reps: u32, percent: f64) -> f64 {
    f64::from(reps) / (100.0 - percent.min(MAX_INOL_PERCENT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(groups: &[(u8, u8, f64)]) -> Heaviness {
        let mut heaviness = Heaviness::default();
        for &(sets, reps, percent) in groups {
            heaviness.add(sets, reps, percent, 0.0);
        }
        heaviness
    }

    #[test]
    fn every_rep_counts_the_same() {
        // A single and 4 x 3 backoff sets.
        let heaviness = of(&[(1, 1, 93.0), (4, 3, 80.0)]);
        assert_eq!(heaviness.reps, 13);
        assert!((heaviness.average_percent.unwrap() - 81.0).abs() < 1e-9);
        assert_eq!((heaviness.reps_at_80, heaviness.reps_at_90), (13, 1));
        assert!((heaviness.inol - (1.0 / 7.0 + 12.0 / 20.0)).abs() < 1e-9);
    }

    #[test]
    fn no_sets_have_no_average() {
        assert_eq!(of(&[(0, 5, 80.0)]), Heaviness::default());
    }

    #[test]
    fn weights_just_below_a_limit_need_a_margin() {
        let mut heaviness = Heaviness::default();
        heaviness.add(1, 2, 79.0, 0.0);
        assert_eq!(heaviness.reps_at_80, 0);
        heaviness.add(1, 3, 79.0, 1.0);
        assert_eq!((heaviness.reps_at_80, heaviness.reps_at_90), (3, 0));
    }

    #[test]
    fn inol_stays_finite_at_the_one_rep_max() {
        assert_eq!(of(&[(1, 1, 98.0)]).inol, 0.5);
        assert_eq!(of(&[(1, 1, 100.0)]).inol, 0.5);
        assert_eq!(of(&[(1, 1, 104.0)]).inol, 0.5);
    }
}
