//! The tools an agent calls on the training log: nine for sessions and six
//! for presets here, four for the goal and its phases in `goals.rs`, five for
//! the coach's memory in `journal.rs`, and the summary in `summary.rs`. The
//! weekly review prompt is in `review.rs`.

use std::sync::Arc;

use chrono::{Datelike, Duration, NaiveDate};
use deadpool_diesel::postgres::Pool;
use rmcp::handler::server::router::prompt::PromptRouter;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{ServerCapabilities, ServerConfig};
use rmcp::{prompt_handler, tool, tool_handler, tool_router, Json, ServerHandler};
use schemars::JsonSchema;
use serde::Serialize;

use crate::clock::Clock;
use crate::database::preset::{self, PresetStoreError};
use crate::database::session::{self, Feel, SessionStoreError};
use crate::domain::preset::{body_rejection, preset_name};
use crate::domain::session::Sport;
use crate::domain::week::{week_totals, WeekTotals};

use super::convert::{
    apply_update, body_from_input, changed_feel, feel, prepare_ride, prepare_run, prepare_ski,
    prepare_strength, update_body,
};
use super::input::{
    DeleteQuery, DistanceSession, LatestQuery, LogPresetQuery, PresetIdQuery, PresetInput,
    PresetUpdateQuery, PresetsQuery, RateQuery, SaveAsPresetQuery, SportName, StrengthSession,
    UpdateQuery, WeekQuery,
};
use super::render::{render, render_preset, RenderedPreset, RenderedSession};

#[derive(Clone)]
pub(crate) struct TrainingTools {
    pub(super) db: Pool,
    pub(super) clock: Arc<dyn Clock>,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

impl TrainingTools {
    pub(crate) fn new(db: Pool, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            tool_router: Self::tool_router()
                + Self::goal_router()
                + Self::journal_router()
                + Self::summary_router(),
            prompt_router: Self::review_prompts(),
        }
    }

    async fn saved(
        &self,
        prepared: Result<super::convert::PreparedSession, &'static str>,
        effort: Option<u8>,
        note: Option<&str>,
    ) -> Result<Json<RenderedSession>, String> {
        let prepared = prepared.map_err(str::to_string)?;
        let feel = feel(effort, note).map_err(str::to_string)?;
        let session = session::create(&self.db, prepared.on_date, prepared.body, feel)
            .await
            .map_err(explain)?;
        Ok(Json(render(&session)))
    }

    /// Why no preset has `name`, with the names there are, so the agent can
    /// try again without listing them first.
    async fn missing_preset(&self, name: &str) -> String {
        let mut text = format!("Preset \"{}\" not found.", name.trim());
        match preset::list(&self.db, None).await {
            Ok(presets) if presets.is_empty() => text.push_str(" There are no presets yet."),
            Ok(presets) => {
                let names: Vec<&str> = presets.iter().map(|preset| preset.name.as_str()).collect();
                text.push_str(&format!(" Presets: {}.", names.join(", ")));
            }
            Err(_) => {}
        }
        text
    }
}

#[tool_router(router = tool_router)]
impl TrainingTools {
    #[tool(
        description = "The Monday to Sunday week that contains a date, with each session and the week's figures. The date defaults to today in Europe/Oslo.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn week(&self, Parameters(query): Parameters<WeekQuery>) -> Result<Json<Week>, String> {
        let on_date = query.on_date.unwrap_or_else(|| self.clock.today());
        let from = monday_of(on_date);
        let to = from + Duration::days(6);
        let stored = session::list(&self.db, from, to).await.map_err(explain)?;
        let domain_sessions: Vec<crate::domain::session::Session> = stored
            .iter()
            .map(|session| crate::domain::session::Session {
                on_date: session.on_date,
                body: session.body.clone(),
            })
            .collect();
        let totals = week_totals(&domain_sessions, from);
        let sessions: Vec<RenderedSession> = stored.iter().map(render).collect();
        let text = describe_week(from, to, &totals, &sessions);
        Ok(Json(Week {
            from,
            to,
            run_minutes: f64::from(totals.run_seconds) / 60.0,
            ride_minutes: f64::from(totals.ride_seconds) / 60.0,
            ski_kilometres: f64::from(totals.ski_metres) / 1000.0,
            ski_minutes: f64::from(totals.ski_seconds) / 60.0,
            strength_sessions: totals.strength_sessions,
            sessions,
            text,
        }))
    }

    #[tool(
        description = "The newest session of one sport on or before a date. The date defaults to today in Europe/Oslo.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn latest_session(
        &self,
        Parameters(query): Parameters<LatestQuery>,
    ) -> Result<Json<Latest>, String> {
        let through = query.through.unwrap_or_else(|| self.clock.today());
        let sport = sport(query.sport);
        let stored = session::latest(&self.db, sport, through)
            .await
            .map_err(explain)?;
        let session = stored.as_ref().map(render);
        let text = match &session {
            Some(session) => session.text.clone(),
            None => format!("No {} on or before {through}.", sport.as_str()),
        };
        Ok(Json(Latest { session, text }))
    }

    #[tool(
        description = "Log a run. Distance is kilometres and time is minutes, for the whole session. Blocks outline it in order: steady parts (warmup, cooldown, tempo) and repeats. With blocks, a distance or time left out is what the blocks add up to; one given may be more, never less. Effort (1 to 10) and a note say how it felt.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn log_run(
        &self,
        Parameters(input): Parameters<DistanceSession>,
    ) -> Result<Json<RenderedSession>, String> {
        self.saved(
            prepare_run(&input, self.clock.as_ref()),
            input.effort,
            input.note.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Log a ride. Distance is kilometres and time is minutes, for the whole session. Blocks outline it in order: steady parts (warmup, cooldown, tempo) and repeats. With blocks, a distance or time left out is what the blocks add up to; one given may be more, never less. Effort (1 to 10) and a note say how it felt.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn log_ride(
        &self,
        Parameters(input): Parameters<DistanceSession>,
    ) -> Result<Json<RenderedSession>, String> {
        self.saved(
            prepare_ride(&input, self.clock.as_ref()),
            input.effort,
            input.note.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Log a ski. Distance is kilometres and time is minutes, for the whole session. Blocks outline it in order: steady parts (warmup, cooldown, tempo) and repeats. With blocks, a distance or time left out is what the blocks add up to; one given may be more, never less. Effort (1 to 10) and a note say how it felt.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn log_ski(
        &self,
        Parameters(input): Parameters<DistanceSession>,
    ) -> Result<Json<RenderedSession>, String> {
        self.saved(
            prepare_ski(&input, self.clock.as_ref()),
            input.effort,
            input.note.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Log a strength session as blocks in order: exercises, and steady blocks for a warmup such as the rower. A set is reps and an optional weight in kilograms, or a hold in seconds. Effort (1 to 10) and a note say how it felt.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn log_strength(
        &self,
        Parameters(input): Parameters<StrengthSession>,
    ) -> Result<Json<RenderedSession>, String> {
        self.saved(
            prepare_strength(&input, self.clock.as_ref()),
            input.effort,
            input.note.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Change one session. A field that is omitted stays as it is, and the sport stays the same. Blocks, when given, replace every block; a distance or time that was only what the old blocks added up to follows the new ones. An empty note removes the note.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_session(
        &self,
        Parameters(query): Parameters<UpdateQuery>,
    ) -> Result<Json<RenderedSession>, String> {
        let stored = session::find(&self.db, query.id).await.map_err(explain)?;
        let prepared =
            apply_update(stored.on_date, &stored.body, &query.change()).map_err(str::to_string)?;
        let feel = changed_feel(&stored_feel(&stored), query.effort, query.note.as_deref())
            .map_err(str::to_string)?;
        let saved = session::update(&self.db, query.id, prepared.on_date, prepared.body, feel)
            .await
            .map_err(explain)?;
        Ok(Json(render(&saved)))
    }

    #[tool(
        description = "Say how a logged session felt: effort 1 to 10 (easy 1–4, moderate 5–6, hard 7–10) and an optional note. A note replaces the old one, an empty note removes it, and an omitted one stays. The date and body stay. Use it for sessions imported from Garmin, which come without an effort.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn rate_session(
        &self,
        Parameters(query): Parameters<RateQuery>,
    ) -> Result<Json<RenderedSession>, String> {
        let stored = session::find(&self.db, query.id).await.map_err(explain)?;
        let feel = changed_feel(
            &stored_feel(&stored),
            Some(query.effort),
            query.note.as_deref(),
        )
        .map_err(str::to_string)?;
        let saved = session::rate(&self.db, query.id, feel)
            .await
            .map_err(explain)?;
        Ok(Json(render(&saved)))
    }

    #[tool(
        description = "Delete one session.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_session(
        &self,
        Parameters(query): Parameters<DeleteQuery>,
    ) -> Result<Json<RenderedSession>, String> {
        let stored = session::find(&self.db, query.id).await.map_err(explain)?;
        session::delete(&self.db, query.id).await.map_err(explain)?;
        let mut rendered = render(&stored);
        rendered.text = format!("Deleted. {}", rendered.text);
        Ok(Json(rendered))
    }

    #[tool(
        description = "The presets: named sessions with no date, kept to log the same session again. All of them, or those of one sport.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn list_presets(
        &self,
        Parameters(query): Parameters<PresetsQuery>,
    ) -> Result<Json<Presets>, String> {
        let stored = preset::list(&self.db, query.sport.map(sport))
            .await
            .map_err(|err| explain_preset(err, ""))?;
        let presets: Vec<RenderedPreset> = stored.iter().map(render_preset).collect();
        let text = describe_presets(&presets);
        Ok(Json(Presets { presets, text }))
    }

    #[tool(
        description = "Save a preset: a name and a session with no date. Distance is kilometres and time is minutes, as in the log tools. Blocks work as in the log tools; a strength preset needs an exercise block. Names are unique regardless of case.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_preset(
        &self,
        Parameters(input): Parameters<PresetInput>,
    ) -> Result<Json<RenderedPreset>, String> {
        let name = preset_name(&input.name).map_err(str::to_string)?;
        let body = body_from_input(
            sport(input.sport),
            input.distance_km,
            input.minutes,
            &input.blocks,
        )
        .map_err(str::to_string)?;
        if let Some(message) = body_rejection(&body) {
            return Err(message.to_string());
        }
        let saved = preset::create(&self.db, name.clone(), body)
            .await
            .map_err(|err| explain_preset(err, &name))?;
        Ok(Json(render_preset(&saved)))
    }

    #[tool(
        description = "Change one preset. A field that is omitted stays as it is, and the sport stays the same. Sessions already logged from it don't change.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_preset(
        &self,
        Parameters(query): Parameters<PresetUpdateQuery>,
    ) -> Result<Json<RenderedPreset>, String> {
        let stored = preset::find(&self.db, query.id)
            .await
            .map_err(|err| explain_preset(err, ""))?;
        let name = match &query.name {
            Some(name) => preset_name(name).map_err(str::to_string)?,
            None => stored.name.clone(),
        };
        let body = update_body(&stored.body, &query.change()).map_err(str::to_string)?;
        if let Some(message) = body_rejection(&body) {
            return Err(message.to_string());
        }
        let saved = preset::update(&self.db, query.id, name.clone(), body)
            .await
            .map_err(|err| explain_preset(err, &name))?;
        Ok(Json(render_preset(&saved)))
    }

    #[tool(
        description = "Delete one preset. Sessions already logged from it stay.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_preset(
        &self,
        Parameters(query): Parameters<PresetIdQuery>,
    ) -> Result<Json<RenderedPreset>, String> {
        let stored = preset::find(&self.db, query.id)
            .await
            .map_err(|err| explain_preset(err, ""))?;
        preset::delete(&self.db, query.id)
            .await
            .map_err(|err| explain_preset(err, ""))?;
        let mut rendered = render_preset(&stored);
        rendered.text = format!("Deleted. {}", rendered.text);
        Ok(Json(rendered))
    }

    #[tool(
        description = "Log a session from a preset, by its id or its name (regardless of case). The session is a copy: change it afterwards with update_session. The date defaults to today in Europe/Oslo.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn log_preset(
        &self,
        Parameters(query): Parameters<LogPresetQuery>,
    ) -> Result<Json<RenderedSession>, String> {
        let stored = match (query.id, &query.name) {
            (Some(id), None) => preset::find(&self.db, id)
                .await
                .map_err(|err| explain_preset(err, ""))?,
            (None, Some(name)) => {
                match preset::find_by_name(&self.db, name.trim().to_string()).await {
                    Ok(found) => found,
                    Err(PresetStoreError::NotFound) => return Err(self.missing_preset(name).await),
                    Err(err) => return Err(explain_preset(err, name)),
                }
            }
            _ => return Err("Give the preset's id or its name, not both".to_string()),
        };
        let on_date = query.on_date.unwrap_or_else(|| self.clock.today());
        let feel = feel(query.effort, query.note.as_deref()).map_err(str::to_string)?;
        let session = session::create(&self.db, on_date, stored.body.clone(), feel)
            .await
            .map_err(explain)?;
        let mut rendered = render(&session);
        rendered.text = format!("Logged from preset \"{}\". {}", stored.name, rendered.text);
        Ok(Json(rendered))
    }

    #[tool(
        description = "Keep a logged session as a new preset, under a name. The session stays as it is.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn save_session_as_preset(
        &self,
        Parameters(query): Parameters<SaveAsPresetQuery>,
    ) -> Result<Json<RenderedPreset>, String> {
        let name = preset_name(&query.name).map_err(str::to_string)?;
        let stored = session::find(&self.db, query.session_id)
            .await
            .map_err(explain)?;
        if let Some(message) = body_rejection(&stored.body) {
            return Err(message.to_string());
        }
        let saved = preset::create(&self.db, name.clone(), stored.body)
            .await
            .map_err(|err| explain_preset(err, &name))?;
        Ok(Json(render_preset(&saved)))
    }
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for TrainingTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .build(),
        )
        .with_instructions(INSTRUCTIONS)
    }
}

const INSTRUCTIONS: &str = "The owner's training log, and the memory of the owner's coach. Distance is kilometres and time is minutes. A week runs Monday to Sunday, Europe/Oslo. \
A session can say how it felt: effort 1 to 10 (easy 1–4, moderate 5–6, hard 7–10) and a note; load is effort × minutes. Sessions imported from Garmin come without an effort: ask the owner and use rate_session. \
A preset is a named session with no date for a session the owner repeats, such as a strength routine or an interval set. To log one, use log_preset with its name; list_presets shows them all. A session is outlined by blocks in order: steady parts, repeats, or exercises. Name a warmup block exactly warmup and a cooldown block exactly cooldown. \
The goal is an event with a target time (get_goal, set_goal), split into phases with weekly hours and a share of hard sessions (set_phase). training_summary has the weeks as numbers against those targets; use it rather than adding up sessions. \
The coach's memory is the athlete profile (get_profile, set_profile) and the journal of dated observations, decisions and questions (list_journal, add_journal_entry, resolve_journal_entry). Read both before judging the training, and write back what was decided. \
To review the training, start from the weekly_review prompt; it lists the steps.";

#[derive(Debug, Serialize, JsonSchema)]
struct Week {
    from: NaiveDate,
    to: NaiveDate,
    sessions: Vec<RenderedSession>,
    run_minutes: f64,
    ride_minutes: f64,
    ski_kilometres: f64,
    ski_minutes: f64,
    strength_sessions: u32,
    text: String,
}

#[derive(Debug, Serialize, JsonSchema)]
struct Presets {
    presets: Vec<RenderedPreset>,
    text: String,
}

#[derive(Debug, Serialize, JsonSchema)]
struct Latest {
    session: Option<RenderedSession>,
    text: String,
}

pub(super) fn sport(name: SportName) -> Sport {
    match name {
        SportName::Run => Sport::Run,
        SportName::Ride => Sport::Ride,
        SportName::Ski => Sport::Ski,
        SportName::Strength => Sport::Strength,
    }
}

fn stored_feel(stored: &session::Session) -> Feel {
    Feel {
        effort: stored.effort,
        note: stored.note.clone(),
    }
}

fn explain(err: SessionStoreError) -> String {
    match err {
        SessionStoreError::NotFound => "Session not found".to_string(),
        SessionStoreError::Connection | SessionStoreError::Unknown => {
            "Couldn't reach the training log.".to_string()
        }
    }
}

fn explain_preset(err: PresetStoreError, name: &str) -> String {
    match err {
        PresetStoreError::NotFound => "Preset not found".to_string(),
        PresetStoreError::NameTaken => format!("A preset named \"{name}\" already exists"),
        PresetStoreError::Connection | PresetStoreError::Unknown => {
            "Couldn't reach the training log.".to_string()
        }
    }
}

fn describe_presets(presets: &[RenderedPreset]) -> String {
    if presets.is_empty() {
        return "No presets.".to_string();
    }
    let mut text = if presets.len() == 1 {
        "1 preset.".to_string()
    } else {
        format!("{} presets.", presets.len())
    };
    for preset in presets {
        text.push(' ');
        text.push_str(&preset.text);
    }
    text
}

fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

fn describe_week(
    monday: NaiveDate,
    sunday: NaiveDate,
    totals: &WeekTotals,
    sessions: &[RenderedSession],
) -> String {
    let mut text = format!(
        "Week of {monday} to {sunday}. Run {}. Ride {}. Ski {} km in {}. Strength {}.",
        minutes(totals.run_seconds),
        minutes(totals.ride_seconds),
        kilometres(totals.ski_metres),
        minutes(totals.ski_seconds),
        totals.strength_sessions,
    );
    if sessions.is_empty() {
        text.push_str(" Nothing logged this week.");
        return text;
    }
    for session in sessions {
        text.push(' ');
        text.push_str(&session.text);
    }
    text
}

fn minutes(seconds: u32) -> String {
    let whole = seconds / 60;
    let rest = seconds % 60;
    if rest == 0 {
        format!("{whole} min")
    } else {
        format!("{whole}:{rest:02}")
    }
}

fn kilometres(metres: u32) -> String {
    let whole = metres / 1000;
    let fraction = metres % 1000;
    if fraction == 0 {
        return whole.to_string();
    }
    format!("{whole}.{fraction:03}")
        .trim_end_matches('0')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn the_week_starts_on_monday() {
        let sunday = date(2026, 11, 8);
        let monday = date(2026, 11, 2);
        assert_eq!(monday_of(sunday), monday);
        assert_eq!(monday_of(monday), monday);
    }

    #[test]
    fn an_empty_week_names_the_week_and_the_zeros() {
        let text = describe_week(
            date(2026, 11, 2),
            date(2026, 11, 8),
            &WeekTotals::default(),
            &[],
        );
        assert_eq!(
            text,
            "Week of 2026-11-02 to 2026-11-08. Run 0 min. Ride 0 min. Ski 0 km in 0 min. Strength 0. Nothing logged this week."
        );
    }

    #[test]
    fn a_logged_week_keeps_the_zeros_and_the_session() {
        let session = RenderedSession {
            id: Uuid::nil(),
            on_date: date(2026, 11, 8),
            sport: "run".to_string(),
            kilometres: Some(10.0),
            minutes: Some(57.0),
            pace: Some("5:42 /km".to_string()),
            speed_kmh: None,
            blocks: Vec::new(),
            effort: None,
            load: None,
            note: None,
            source: None,
            average_heart_rate: None,
            max_heart_rate: None,
            elevation_gain_m: None,
            text: "Run on 2026-11-08, 10 km in 57 min, 5:42 /km.".to_string(),
        };
        let text = describe_week(
            date(2026, 11, 2),
            date(2026, 11, 8),
            &WeekTotals {
                run_seconds: 3_420,
                ..WeekTotals::default()
            },
            &[session],
        );
        assert_eq!(
            text,
            "Week of 2026-11-02 to 2026-11-08. Run 57 min. Ride 0 min. Ski 0 km in 0 min. Strength 0. Run on 2026-11-08, 10 km in 57 min, 5:42 /km."
        );
    }
}
