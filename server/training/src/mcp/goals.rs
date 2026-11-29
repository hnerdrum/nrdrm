//! The goal tools: read the goal training is for now, and set one.

use chrono::NaiveDate;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router, Json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::goal::{self, Goal, GoalStoreError};
use crate::database::phase::{self, Phase, PhaseStoreError};
use crate::domain::goal::{current, GoalDraft};
use crate::domain::phase::PhaseDraft;
use crate::router::phases::checked;

use super::input::SportName;
use super::tools::{sport, TrainingTools};

const TARGET_FORMAT: &str = "A target time is h:mm:ss or h:mm, such as 3:45:00";
const NEW_GOAL: &str = "A new goal needs a name, event_date, sport, distance_km and target";

/// A goal to create, or with `id` the goal to change. When changing, a field
/// that is omitted stays as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct GoalInput {
    #[serde(default)]
    pub id: Option<Uuid>,
    /// Such as "Birkebeinerrennet 2027".
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub event_date: Option<NaiveDate>,
    /// `run`, `ride` or `ski`.
    #[serde(default)]
    pub sport: Option<SportName>,
    #[serde(default)]
    pub distance_km: Option<f64>,
    /// The finish time to beat, `h:mm:ss` or `h:mm`.
    #[serde(default)]
    pub target: Option<String>,
    /// Where the target came from. An empty note removes it.
    #[serde(default)]
    pub note: Option<String>,
}

/// A goal in the units an agent reads back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RenderedGoal {
    pub id: Uuid,
    pub name: String,
    pub event_date: NaiveDate,
    pub sport: String,
    pub kilometres: f64,
    /// `h:mm:ss`.
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_pace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_speed_kmh: Option<f64>,
    /// Negative once the event is past.
    pub days_to_go: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub text: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CurrentGoal {
    goal: Option<RenderedGoal>,
    /// The goal's phases, in order.
    phases: Vec<RenderedPhase>,
    text: String,
}

/// A phase to create, or with `id` the phase to change. When changing, a
/// field that is omitted stays as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct PhaseInput {
    #[serde(default)]
    pub id: Option<Uuid>,
    /// The goal it belongs to; the current goal when omitted.
    #[serde(default)]
    pub goal_id: Option<Uuid>,
    /// Such as "Base", "Build", "Race-specific" or "Taper".
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub starts_on: Option<NaiveDate>,
    /// On or before the goal's event.
    #[serde(default)]
    pub ends_on: Option<NaiveDate>,
    /// Hours a week to train, such as 7.5.
    #[serde(default)]
    pub weekly_hours: Option<f64>,
    /// Percent of sessions that should be hard (effort 7–10), 0 to 100.
    #[serde(default)]
    pub hard_percent: Option<u8>,
    /// What the phase is for, in words. An empty focus removes it.
    #[serde(default)]
    pub focus: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct PhaseIdQuery {
    pub id: Uuid,
}

/// A phase in the units an agent reads back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RenderedPhase {
    pub id: Uuid,
    pub goal_id: Uuid,
    pub name: String,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub weekly_hours: f64,
    pub hard_percent: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// Today falls in it.
    pub current: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

#[tool_router(router = goal_router, vis = "pub(crate)")]
impl TrainingTools {
    #[tool(
        description = "The goal training is for now: the one with the nearest event on or after today, with its target time and pace, the days to go, and its phases in order with the current one marked.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn get_goal(
        &self,
        Parameters(_): Parameters<NoInput>,
    ) -> Result<Json<CurrentGoal>, String> {
        let today = self.clock.today();
        let goals = goal::list(&self.db).await.map_err(explain_goal)?;
        let Some(found) = current(&goals, today, |goal| &goal.draft) else {
            return Ok(Json(CurrentGoal {
                goal: None,
                phases: Vec::new(),
                text: "No goal ahead. Set one with set_goal.".to_string(),
            }));
        };
        let phases: Vec<RenderedPhase> = phase::list(&self.db, found.id)
            .await
            .map_err(explain_phase)?
            .iter()
            .map(|phase| render_phase(phase, today))
            .collect();
        let goal = render_goal(found, today);
        let mut text = goal.text.clone();
        if phases.is_empty() {
            text.push_str("\nNo phases yet. Add them with set_phase.");
        } else {
            text.push_str("\nPhases:");
            for phase in &phases {
                text.push('\n');
                text.push_str(&phase.text);
            }
        }
        Ok(Json(CurrentGoal {
            goal: Some(goal),
            phases,
            text,
        }))
    }

    #[tool(
        description = "Set a phase of a goal: a dated part of the training (such as base, build, race-specific, taper) with weekly hours, the percent of sessions that should be hard (effort 7–10) and a focus in words. Phases of one goal don't overlap and end on or before the event. Without id it creates a phase of goal_id, or of the current goal; with id it changes that phase, and omitted fields stay.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn set_phase(
        &self,
        Parameters(input): Parameters<PhaseInput>,
    ) -> Result<Json<RenderedPhase>, String> {
        let today = self.clock.today();
        let saved = match input.id {
            Some(id) => {
                let stored = phase::find(&self.db, id).await.map_err(explain_phase)?;
                let draft = changed_phase(stored.draft, &input)?;
                let draft = checked(&self.db, stored.goal_id, draft, Some(id))
                    .await
                    .map_err(|err| err.message())?;
                phase::update(&self.db, id, draft).await
            }
            None => {
                let goal_id = match input.goal_id {
                    Some(goal_id) => goal_id,
                    None => {
                        let goals = goal::list(&self.db).await.map_err(explain_goal)?;
                        current(&goals, today, |goal| &goal.draft)
                            .map(|goal| goal.id)
                            .ok_or_else(|| {
                                "No goal ahead. Set one with set_goal first.".to_string()
                            })?
                    }
                };
                let draft = checked(&self.db, goal_id, new_phase(&input)?, None)
                    .await
                    .map_err(|err| err.message())?;
                phase::create(&self.db, goal_id, draft).await
            }
        }
        .map_err(explain_phase)?;
        Ok(Json(render_phase(&saved, today)))
    }

    #[tool(
        description = "Delete one phase of a goal.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_phase(
        &self,
        Parameters(query): Parameters<PhaseIdQuery>,
    ) -> Result<Json<RenderedPhase>, String> {
        let stored = phase::find(&self.db, query.id)
            .await
            .map_err(explain_phase)?;
        phase::delete(&self.db, query.id)
            .await
            .map_err(explain_phase)?;
        let mut rendered = render_phase(&stored, self.clock.today());
        rendered.text = format!("Deleted. {}", rendered.text);
        Ok(Json(rendered))
    }

    #[tool(
        description = "Set a goal: an event with a name, date, sport (run, ride or ski), distance in kilometres and a target finish time (h:mm:ss), with a note on where the target came from. Without id it creates a goal; with id it changes that goal, and omitted fields stay.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn set_goal(
        &self,
        Parameters(input): Parameters<GoalInput>,
    ) -> Result<Json<RenderedGoal>, String> {
        let today = self.clock.today();
        let saved = match input.id {
            Some(id) => {
                let stored = goal::find(&self.db, id).await.map_err(explain_goal)?;
                let draft = changed(stored.draft, &input)?;
                goal::update(&self.db, id, draft).await
            }
            None => goal::create(&self.db, new_draft(&input)?).await,
        }
        .map_err(explain_goal)?;
        Ok(Json(render_goal(&saved, today)))
    }
}

fn new_draft(input: &GoalInput) -> Result<GoalDraft, String> {
    let (Some(name), Some(event_date), Some(sport_name), Some(distance_km), Some(target)) = (
        &input.name,
        input.event_date,
        input.sport,
        input.distance_km,
        &input.target,
    ) else {
        return Err(NEW_GOAL.to_string());
    };
    GoalDraft {
        name: name.clone(),
        event_date,
        sport: sport(sport_name),
        distance: metres(distance_km)?,
        target_duration: parse_target(target)?,
        note: input.note.clone(),
    }
    .accepted()
    .map_err(str::to_string)
}

fn changed(stored: GoalDraft, input: &GoalInput) -> Result<GoalDraft, String> {
    GoalDraft {
        name: input.name.clone().unwrap_or(stored.name),
        event_date: input.event_date.unwrap_or(stored.event_date),
        sport: input.sport.map(sport).unwrap_or(stored.sport),
        distance: match input.distance_km {
            Some(km) => metres(km)?,
            None => stored.distance,
        },
        target_duration: match &input.target {
            Some(target) => parse_target(target)?,
            None => stored.target_duration,
        },
        note: match &input.note {
            Some(note) => Some(note.clone()),
            None => stored.note,
        },
    }
    .accepted()
    .map_err(str::to_string)
}

const NEW_PHASE: &str =
    "A new phase needs a name, starts_on, ends_on, weekly_hours and hard_percent";

fn new_phase(input: &PhaseInput) -> Result<PhaseDraft, String> {
    let (Some(name), Some(starts_on), Some(ends_on), Some(hours), Some(hard_share)) = (
        &input.name,
        input.starts_on,
        input.ends_on,
        input.weekly_hours,
        input.hard_percent,
    ) else {
        return Err(NEW_PHASE.to_string());
    };
    Ok(PhaseDraft {
        name: name.clone(),
        starts_on,
        ends_on,
        weekly_minutes: weekly_minutes(hours)?,
        hard_share,
        focus: input.focus.clone(),
    })
}

fn changed_phase(stored: PhaseDraft, input: &PhaseInput) -> Result<PhaseDraft, String> {
    Ok(PhaseDraft {
        name: input.name.clone().unwrap_or(stored.name),
        starts_on: input.starts_on.unwrap_or(stored.starts_on),
        ends_on: input.ends_on.unwrap_or(stored.ends_on),
        weekly_minutes: match input.weekly_hours {
            Some(hours) => weekly_minutes(hours)?,
            None => stored.weekly_minutes,
        },
        hard_share: input.hard_percent.unwrap_or(stored.hard_share),
        focus: match &input.focus {
            Some(focus) => Some(focus.clone()),
            None => stored.focus,
        },
    })
}

fn weekly_minutes(hours: f64) -> Result<u32, String> {
    let minutes = (hours * 60.0).round();
    if !minutes.is_finite() || minutes < 1.0 || minutes > f64::from(u32::MAX) {
        return Err("Give the weekly hours, more than 0 and at most 40".to_string());
    }
    Ok(minutes as u32)
}

pub(crate) fn render_phase(phase: &Phase, today: NaiveDate) -> RenderedPhase {
    let draft = &phase.draft;
    let current = draft.contains(today);
    let hours = f64::from(draft.weekly_minutes) / 60.0;
    let hours = (hours * 100.0).round() / 100.0;
    let mut text = format!(
        "{}: {} to {}, {} h a week, {} % hard",
        draft.name, draft.starts_on, draft.ends_on, hours, draft.hard_share
    );
    if current {
        text.push_str(" (now)");
    }
    text.push('.');
    if let Some(focus) = &draft.focus {
        text.push_str(&format!(" Focus: {focus}"));
    }
    RenderedPhase {
        id: phase.id,
        goal_id: phase.goal_id,
        name: draft.name.clone(),
        starts_on: draft.starts_on,
        ends_on: draft.ends_on,
        weekly_hours: hours,
        hard_percent: draft.hard_share,
        focus: draft.focus.clone(),
        current,
        text,
    }
}

fn explain_phase(err: PhaseStoreError) -> String {
    match err {
        PhaseStoreError::NotFound => "Phase not found".to_string(),
        PhaseStoreError::Connection | PhaseStoreError::Unknown => {
            "Couldn't reach the training log.".to_string()
        }
    }
}

fn metres(kilometres: f64) -> Result<u32, String> {
    let metres = (kilometres * 1000.0).round();
    if !metres.is_finite() || metres < 1.0 || metres > f64::from(i32::MAX) {
        return Err("A goal needs a distance in kilometres".to_string());
    }
    Ok(metres as u32)
}

/// Seconds from `h:mm:ss` or `h:mm`.
pub(crate) fn parse_target(text: &str) -> Result<u32, String> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    let numbers: Option<Vec<u32>> = parts.iter().map(|part| part.parse().ok()).collect();
    let seconds = match numbers.as_deref() {
        Some([hours, minutes, seconds])
            if *minutes < 60 && *seconds < 60 && parts[1].len() == 2 && parts[2].len() == 2 =>
        {
            hours * 3600 + minutes * 60 + seconds
        }
        Some([hours, minutes]) if *minutes < 60 && parts[1].len() == 2 => {
            hours * 3600 + minutes * 60
        }
        _ => return Err(TARGET_FORMAT.to_string()),
    };
    if seconds == 0 {
        return Err(TARGET_FORMAT.to_string());
    }
    Ok(seconds)
}

pub(crate) fn format_target(seconds: u32) -> String {
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub(crate) fn render_goal(goal: &Goal, today: NaiveDate) -> RenderedGoal {
    let draft = &goal.draft;
    let target = format_target(draft.target_duration);
    let target_pace = draft
        .target_pace()
        .map(|pace| format!("{}:{:02} /km", pace.minutes, pace.seconds));
    let target_speed_kmh = draft
        .target_speed_kmh()
        .map(|speed| (speed * 10.0).round() / 10.0);
    let days_to_go = draft.days_to_go(today);
    let kilometres = f64::from(draft.distance) / 1000.0;
    let mut text = format!(
        "{}, {}, {} km on {}, target {target}",
        draft.name,
        draft.sport.as_str(),
        format_km(kilometres),
        draft.event_date
    );
    if let Some(pace) = &target_pace {
        text.push_str(&format!(" ({pace})"));
    }
    if let Some(speed) = target_speed_kmh {
        text.push_str(&format!(" ({speed} km/h)"));
    }
    text.push_str(&match days_to_go {
        0 => ", today.".to_string(),
        1 => ", 1 day to go.".to_string(),
        days if days > 1 => format!(", {days} days to go."),
        days => format!(", {} days ago.", -days),
    });
    if let Some(note) = &draft.note {
        text.push_str(&format!(" Note: \"{note}\""));
    }
    RenderedGoal {
        id: goal.id,
        name: draft.name.clone(),
        event_date: draft.event_date,
        sport: draft.sport.as_str().to_string(),
        kilometres,
        target,
        target_pace,
        target_speed_kmh,
        days_to_go,
        note: draft.note.clone(),
        text,
    }
}

fn format_km(kilometres: f64) -> String {
    format!("{kilometres:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

pub(crate) fn explain_goal(err: GoalStoreError) -> String {
    match err {
        GoalStoreError::NotFound => "Goal not found".to_string(),
        GoalStoreError::Connection | GoalStoreError::Unknown => {
            "Couldn't reach the training log.".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::session::Sport;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn a_target_is_hours_minutes_and_seconds() {
        assert_eq!(parse_target("3:45:00"), Ok(13_500));
        assert_eq!(parse_target(" 3:45 "), Ok(13_500));
        assert_eq!(parse_target("0:42:30"), Ok(2_550));
        for bad in [
            "",
            "3",
            "3:5",
            "3:60:00",
            "3:45:7",
            "a:45:00",
            "0:00:00",
            "3:45:00:00",
        ] {
            assert_eq!(parse_target(bad), Err(TARGET_FORMAT.to_string()), "{bad}");
        }
        assert_eq!(format_target(13_500), "3:45:00");
        assert_eq!(format_target(2_550), "0:42:30");
    }

    #[test]
    fn a_goal_reads_back_with_its_pace_and_countdown() {
        let goal = Goal {
            id: Uuid::nil(),
            draft: GoalDraft {
                name: "Birkebeinerrennet 2027".into(),
                event_date: date(2027, 3, 20),
                sport: Sport::Ski,
                distance: 54_000,
                target_duration: 13_500,
                note: Some("The mark was 3:45–4:00 lately.".into()),
            },
        };
        let rendered = render_goal(&goal, date(2026, 11, 29));
        assert_eq!(rendered.target, "3:45:00");
        assert_eq!(rendered.target_pace.as_deref(), Some("4:10 /km"));
        assert_eq!(rendered.days_to_go, 111);
        assert_eq!(
            rendered.text,
            "Birkebeinerrennet 2027, ski, 54 km on 2027-03-20, target 3:45:00 (4:10 /km), 111 days to go. Note: \"The mark was 3:45–4:00 lately.\""
        );
        assert!(render_goal(&goal, date(2027, 3, 22))
            .text
            .contains(", 2 days ago."));
    }

    #[test]
    fn a_new_goal_needs_every_field() {
        let input = GoalInput {
            name: Some("Birken".into()),
            event_date: Some(date(2027, 3, 20)),
            sport: Some(SportName::Ski),
            distance_km: Some(54.0),
            ..Default::default()
        };
        assert_eq!(new_draft(&input), Err(NEW_GOAL.to_string()));
        let full = GoalInput {
            target: Some("3:45:00".into()),
            ..input
        };
        assert_eq!(new_draft(&full).unwrap().target_duration, 13_500);
    }
}
