//! Estimates a 1RM from a set that wasn't a max, and tells whether it still goes up.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::intensity::hardest_percent_at;
use crate::program::Day;

/// The lowest RPE that gives an estimate. The more reps are left, the worse people
/// judge how many.
const MIN_RPE: f64 = 7.0;

/// The most reps to failure that give an estimate. That is a top set of 12 at RPE 7.
const MAX_REPS_TO_FAILURE: f64 = 15.0;

/// The logged weeks that a lift needs in a block before it can have stalled.
const MIN_WEEKS_TO_JUDGE: usize = 5;

/// The 1RM that a set points to, in the unit of its weight. `None` when the set was
/// too easy or too long to tell.
///
/// The RPE gives the reps that were left. The Max curve then gives the percentage
/// for the reps that would have been possible, as it does for planned top sets.
pub fn estimate_one_rep_max(weight: f64, reps: u8, rpe: f64) -> Option<f64> {
    let reps_to_failure = f64::from(reps) + 10.0 - rpe;
    if rpe < MIN_RPE || reps < 1 || reps_to_failure > MAX_REPS_TO_FAILURE {
        return None;
    }
    // One rep with none left is a 1RM, but the curve is at 97.6% there. Going to 100%
    // from two reps down fixes that and leaves the percentages of planned top sets.
    let percent = if reps_to_failure < 2.0 {
        let two_reps = hardest_percent_at(2.0);
        100.0 - (100.0 - two_reps) * (reps_to_failure - 1.0)
    } else {
        hardest_percent_at(reps_to_failure)
    };
    Some(weight * 100.0 / percent)
}

/// The weeks with an estimate that a block needs to compare its start with its end.
const MIN_WEEKS_TO_COMPARE: usize = 4;

/// How much the estimate must change over a block, in percent, to call it a change.
///
/// Tested 1RMs typically vary by about 4.2% between tests. Hopkins suggests 1.5 to 2
/// times that for the difference between two single tests. Averages of two weeks vary
/// less by a factor of the square root of 2, which makes it 4.5 to 5.9%.
const CLEAR_CHANGE_PERCENT: f64 = 5.0;

/// Whether a lift got stronger over a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Up,
    /// The change is too small to tell from the usual variation.
    Unclear,
    Down,
}

/// How a lift's estimated 1RM changed over a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrengthChange {
    /// The averages of the first and the last two weeks.
    pub first: f64,
    pub last: f64,
    pub percent: f64,
    pub outcome: Outcome,
}

/// Compares the last two weeks of a block with the first two, from the estimates for the
/// weeks that have one. `None` with too few of them.
pub fn strength_change(estimates: &[f64]) -> Option<StrengthChange> {
    if estimates.len() < MIN_WEEKS_TO_COMPARE {
        return None;
    }
    let first = average(estimates[..2].iter().copied());
    let last = average(estimates[estimates.len() - 2..].iter().copied());
    let percent = 100.0 * (last - first) / first;
    let outcome = if percent >= CLEAR_CHANGE_PERCENT {
        Outcome::Up
    } else if percent <= -CLEAR_CHANGE_PERCENT {
        Outcome::Down
    } else {
        Outcome::Unclear
    };
    Some(StrengthChange {
        first,
        last,
        percent,
        outcome,
    })
}

/// How a lift is doing in a block of repeated weeks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiftState {
    /// There are too few logged weeks to tell.
    TooEarly,
    Progressing,
    Stalled,
}

/// Combines the estimates from each day of a repeated week into one for the week.
/// Weeks without any get `None`.
///
/// Days have different top sets, and some give higher estimates than others. A missed
/// day would then look like a change in strength. So each day is only compared with
/// itself in other weeks: the result is the first week's average, times the average
/// change of the days since then.
pub fn weekly_estimates(weeks: &[BTreeMap<Day, f64>]) -> Vec<Option<f64>> {
    // What each day would have given in the first week.
    let mut baselines: BTreeMap<Day, f64> = BTreeMap::new();
    let mut first_average = 0.0;
    let mut change = 1.0;
    weeks
        .iter()
        .map(|days| {
            if days.is_empty() {
                return None;
            }
            if baselines.is_empty() {
                first_average = average(days.values().copied());
            }
            let known: Vec<f64> = days
                .iter()
                .filter_map(|(day, estimate)| Some(estimate / baselines.get(day)?))
                .collect();
            if !known.is_empty() {
                change = average(known.into_iter());
            }
            // Days that are new get a baseline that agrees with the others.
            for (&day, &estimate) in days {
                baselines.entry(day).or_insert(estimate / change);
            }
            Some(first_average * change)
        })
        .collect()
}

/// Whether a lift still goes up, from its estimates for the logged weeks of a block.
///
/// It has stalled when the average of its last two weeks isn't above that of any two
/// weeks in a row before them. Single estimates vary by about as much as a few weeks
/// of progress, so "no new best in two weeks" would often stop a block too early.
pub fn lift_state(estimates: &[f64]) -> LiftState {
    if estimates.len() < MIN_WEEKS_TO_JUDGE {
        return LiftState::TooEarly;
    }
    let pairs: Vec<f64> = estimates
        .windows(2)
        .map(|pair| average(pair.iter().copied()))
        .collect();
    // The pair before the last one shares a week with it.
    let (last, earlier) = (pairs[pairs.len() - 1], &pairs[..pairs.len() - 2]);
    if earlier.iter().any(|&pair| pair >= last) {
        LiftState::Stalled
    } else {
        LiftState::Progressing
    }
}

/// The average of at least one number.
fn average(numbers: impl ExactSizeIterator<Item = f64>) -> f64 {
    let count = numbers.len() as f64;
    numbers.sum::<f64>() / count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rounded(weight: f64, reps: u8, rpe: f64) -> f64 {
        estimate_one_rep_max(weight, reps, rpe).unwrap().round()
    }

    #[test]
    fn a_single_with_nothing_left_is_a_one_rep_max() {
        assert_eq!(rounded(180.0, 1, 10.0), 180.0);
    }

    #[test]
    fn lifting_what_was_planned_gives_the_planned_one_rep_max() {
        // The guide weights of heavy top sets at RPE 8 and volume top sets at RPE 9.
        for (percent, reps, rpe) in [
            (93.0, 1, 8.0),
            (88.0, 3, 8.0),
            (84.0, 5, 8.0),
            (80.0, 8, 9.0),
            (72.0, 12, 9.0),
        ] {
            let estimate = estimate_one_rep_max(2.0 * percent, reps, rpe).unwrap();
            assert!((estimate - 200.0).abs() < 1.5, "{reps} reps: {estimate}");
        }
    }

    #[test]
    fn a_harder_set_at_the_same_weight_means_a_lower_one_rep_max() {
        let estimates: Vec<f64> = (14..=20)
            .map(|half_rpe| estimate_one_rep_max(100.0, 1, f64::from(half_rpe) / 2.0).unwrap())
            .collect();
        assert!(estimates.is_sorted_by(|easier, harder| easier > harder));
    }

    #[test]
    fn easy_and_very_long_sets_give_no_estimate() {
        assert_eq!(estimate_one_rep_max(100.0, 3, 6.5), None);
        assert!(estimate_one_rep_max(100.0, 12, 7.0).is_some());
        assert_eq!(estimate_one_rep_max(100.0, 16, 10.0), None);
    }

    fn week(days: &[(Day, f64)]) -> BTreeMap<Day, f64> {
        days.iter().copied().collect()
    }

    fn rounded_weeks(weeks: &[BTreeMap<Day, f64>]) -> Vec<Option<f64>> {
        weekly_estimates(weeks)
            .into_iter()
            .map(|estimate| estimate.map(f64::round))
            .collect()
    }

    #[test]
    fn a_missed_day_does_not_change_the_weeks_estimate() {
        let both = week(&[(Day::Monday, 180.0), (Day::Friday, 220.0)]);
        let weeks = [
            both.clone(),
            week(&[(Day::Monday, 180.0)]),
            BTreeMap::new(),
            week(&[(Day::Friday, 242.0)]),
            both,
        ];
        assert_eq!(
            rounded_weeks(&weeks),
            [Some(200.0), Some(200.0), None, Some(220.0), Some(200.0)]
        );
    }

    #[test]
    fn a_day_that_is_logged_later_joins_at_the_strength_of_that_week() {
        let weeks = [
            week(&[(Day::Monday, 100.0)]),
            week(&[(Day::Monday, 110.0), (Day::Friday, 90.0)]),
            week(&[(Day::Friday, 90.0)]),
        ];
        assert_eq!(
            rounded_weeks(&weeks),
            [Some(100.0), Some(110.0), Some(110.0)]
        );
    }

    #[test]
    fn a_lift_stalls_when_two_weeks_are_no_better_than_two_before() {
        assert_eq!(lift_state(&[]), LiftState::TooEarly);
        assert_eq!(lift_state(&[100.0; 4]), LiftState::TooEarly);
        assert_eq!(lift_state(&[100.0; 5]), LiftState::Stalled);
        let rising = [100.0, 101.0, 102.0, 103.0, 104.0];
        assert_eq!(lift_state(&rising), LiftState::Progressing);
        let peaked = [100.0, 102.0, 104.0, 104.0, 103.0, 103.0];
        assert_eq!(lift_state(&peaked), LiftState::Stalled);
    }

    #[test]
    fn one_very_good_week_is_not_a_stall() {
        let lucky = [100.0, 101.0, 105.0, 103.0, 104.0];
        assert_eq!(lift_state(&lucky), LiftState::Progressing);
    }

    #[test]
    fn a_block_needs_four_weeks_to_compare_its_start_with_its_end() {
        assert_eq!(strength_change(&[100.0, 110.0, 120.0]), None);
        let change = strength_change(&[99.0, 101.0, 90.0, 107.0, 109.0]).unwrap();
        assert_eq!((change.first, change.last), (100.0, 108.0));
        assert!((change.percent - 8.0).abs() < 1e-9);
        assert_eq!(change.outcome, Outcome::Up);
    }

    #[test]
    fn small_changes_over_a_block_are_unclear() {
        let outcome = |last| {
            let change = strength_change(&[100.0, 100.0, last, last]).unwrap();
            change.outcome
        };
        assert_eq!(outcome(105.0), Outcome::Up);
        assert_eq!(outcome(104.9), Outcome::Unclear);
        assert_eq!(outcome(95.1), Outcome::Unclear);
        assert_eq!(outcome(95.0), Outcome::Down);
    }
}
