//! A goal is an event the owner trains for: a name, a date, a sport, a
//! distance and a target time, with a note on where the target came from.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::session::{Pace, Sport};

/// The longest name a goal may have, in characters.
pub const NAME_LIMIT: usize = 80;
/// The longest note a goal may have, in characters.
pub const NOTE_LIMIT: usize = 1000;

const NAME: &str = "Name the goal";
const NAME_TOO_LONG: &str = "A goal name is at most 80 characters";
const SPORT: &str = "A goal is a run, ride or ski";
const DISTANCE: &str = "A goal needs a distance";
const TARGET: &str = "A goal needs a target time";
const NOTE_TOO_LONG: &str = "A goal note is at most 1000 characters";

/// A goal as it is stored, without its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoalDraft {
    pub name: String,
    pub event_date: NaiveDate,
    pub sport: Sport,
    /// Metres.
    pub distance: u32,
    /// Seconds.
    pub target_duration: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl GoalDraft {
    /// The draft as it is stored: name and note trimmed, a blank note none.
    pub fn accepted(self) -> Result<Self, &'static str> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(NAME);
        }
        if name.chars().count() > NAME_LIMIT {
            return Err(NAME_TOO_LONG);
        }
        if self.sport == Sport::Strength {
            return Err(SPORT);
        }
        if self.distance == 0 {
            return Err(DISTANCE);
        }
        if self.target_duration == 0 {
            return Err(TARGET);
        }
        let note = match self.note.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(note) if note.chars().count() > NOTE_LIMIT => return Err(NOTE_TOO_LONG),
            Some(note) => Some(note.to_string()),
        };
        Ok(Self {
            name: name.to_string(),
            note,
            ..self
        })
    }

    /// The pace the target asks for, per kilometre, for a run or ski.
    pub fn target_pace(&self) -> Option<Pace> {
        if self.sport == Sport::Ride || self.distance == 0 {
            return None;
        }
        let distance = u64::from(self.distance);
        let seconds_per_km = (u64::from(self.target_duration) * 1000 + distance / 2) / distance;
        Some(Pace {
            minutes: (seconds_per_km / 60) as u32,
            seconds: (seconds_per_km % 60) as u32,
        })
    }

    /// The speed the target asks for on a ride, in km/h.
    pub fn target_speed_kmh(&self) -> Option<f64> {
        if self.sport != Sport::Ride || self.target_duration == 0 {
            return None;
        }
        Some(f64::from(self.distance) * 3.6 / f64::from(self.target_duration))
    }

    /// Days from `today` to the event; negative once it is past.
    pub fn days_to_go(&self, today: NaiveDate) -> i64 {
        (self.event_date - today).num_days()
    }
}

/// The goal training is for now: the one with the nearest event on or after
/// `today`.
pub fn current<T>(goals: &[T], today: NaiveDate, draft: impl Fn(&T) -> &GoalDraft) -> Option<&T> {
    goals
        .iter()
        .filter(|goal| draft(goal).event_date >= today)
        .min_by_key(|goal| draft(goal).event_date)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn birken() -> GoalDraft {
        GoalDraft {
            name: "  Birkebeinerrennet 2027 ".into(),
            event_date: date(2027, 3, 20),
            sport: Sport::Ski,
            distance: 54_000,
            target_duration: 13_500,
            note: Some("  The mark was 3:45–4:00 lately.  ".into()),
        }
    }

    #[test]
    fn a_goal_is_trimmed() {
        let goal = birken().accepted().unwrap();
        assert_eq!(goal.name, "Birkebeinerrennet 2027");
        assert_eq!(goal.note.as_deref(), Some("The mark was 3:45–4:00 lately."));
        let blank = GoalDraft {
            note: Some("   ".into()),
            ..birken()
        };
        assert_eq!(blank.accepted().unwrap().note, None);
    }

    #[test]
    fn a_goal_needs_a_name_a_distance_and_a_target() {
        let reject = |goal: GoalDraft| goal.accepted().unwrap_err();
        assert_eq!(
            reject(GoalDraft {
                name: " ".into(),
                ..birken()
            }),
            NAME
        );
        assert_eq!(
            reject(GoalDraft {
                name: "x".repeat(81),
                ..birken()
            }),
            NAME_TOO_LONG
        );
        assert_eq!(
            reject(GoalDraft {
                sport: Sport::Strength,
                ..birken()
            }),
            SPORT
        );
        assert_eq!(
            reject(GoalDraft {
                distance: 0,
                ..birken()
            }),
            DISTANCE
        );
        assert_eq!(
            reject(GoalDraft {
                target_duration: 0,
                ..birken()
            }),
            TARGET
        );
        assert_eq!(
            reject(GoalDraft {
                note: Some("x".repeat(1001)),
                ..birken()
            }),
            NOTE_TOO_LONG
        );
    }

    #[test]
    fn the_target_has_a_pace_or_a_speed() {
        let pace = birken().target_pace().unwrap();
        assert_eq!((pace.minutes, pace.seconds), (4, 10));
        assert_eq!(birken().target_speed_kmh(), None);
        let ride = GoalDraft {
            sport: Sport::Ride,
            distance: 90_000,
            target_duration: 10_800,
            ..birken()
        };
        assert_eq!(ride.target_pace().map(|pace| pace.minutes), None);
        assert_eq!(ride.target_speed_kmh(), Some(30.0));
    }

    #[test]
    fn days_to_go_count_down_to_the_event() {
        assert_eq!(birken().days_to_go(date(2026, 11, 29)), 111);
        assert_eq!(birken().days_to_go(date(2027, 3, 20)), 0);
        assert_eq!(birken().days_to_go(date(2027, 3, 21)), -1);
    }

    #[test]
    fn the_current_goal_is_the_nearest_ahead() {
        let past = GoalDraft {
            event_date: date(2026, 9, 1),
            ..birken()
        };
        let far = GoalDraft {
            event_date: date(2028, 3, 18),
            ..birken()
        };
        let goals = vec![far.clone(), past, birken()];
        let found = current(&goals, date(2026, 11, 29), |goal| goal).unwrap();
        assert_eq!(found.event_date, date(2027, 3, 20));
        assert_eq!(
            current(&goals, date(2027, 3, 20), |goal| goal)
                .unwrap()
                .event_date,
            date(2027, 3, 20)
        );
        assert_eq!(current(&goals, date(2028, 3, 19), |goal| goal), None);
    }
}
