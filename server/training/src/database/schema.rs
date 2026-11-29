// @generated automatically by Diesel CLI.

pub mod sql_types {
    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "activity_provider"))]
    pub struct ActivityProvider;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "journal_author"))]
    pub struct JournalAuthor;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "journal_kind"))]
    pub struct JournalKind;
}

diesel::table! {
    training_athlete_profile (id) {
        id -> Int2,
        text -> Text,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    training_goal (id) {
        id -> Uuid,
        name -> Text,
        event_date -> Date,
        sport -> Text,
        distance -> Int4,
        target_duration -> Int4,
        note -> Nullable<Text>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::JournalAuthor;
    use super::sql_types::JournalKind;

    training_journal_entry (id) {
        id -> Uuid,
        written_on -> Date,
        author -> JournalAuthor,
        kind -> JournalKind,
        text -> Text,
        review_on -> Nullable<Date>,
        resolved_at -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    training_phase (id) {
        id -> Uuid,
        goal_id -> Uuid,
        name -> Text,
        starts_on -> Date,
        ends_on -> Date,
        weekly_minutes -> Int4,
        hard_share -> Int2,
        focus -> Nullable<Text>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    training_preset (id) {
        id -> Uuid,
        name -> Text,
        body -> Jsonb,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    training_session (id) {
        id -> Uuid,
        on_date -> Date,
        body -> Jsonb,
        deleted_at -> Nullable<Timestamptz>,
        effort -> Nullable<Int2>,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ActivityProvider;

    training_session_source (session_id) {
        session_id -> Uuid,
        provider -> ActivityProvider,
        activity_id -> Text,
        average_heart_rate -> Nullable<Int2>,
        max_heart_rate -> Nullable<Int2>,
        elevation_gain -> Nullable<Int4>,
    }
}

diesel::joinable!(training_phase -> training_goal (goal_id));
diesel::joinable!(training_session_source -> training_session (session_id));

diesel::allow_tables_to_appear_in_same_query!(
    training_athlete_profile,
    training_goal,
    training_journal_entry,
    training_phase,
    training_preset,
    training_session,
    training_session_source,
);
