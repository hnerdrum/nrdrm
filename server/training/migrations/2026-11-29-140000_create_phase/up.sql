CREATE TABLE "training_phase" (
  "id" UUID NOT NULL DEFAULT uuid_generate_v4() PRIMARY KEY,
  "goal_id" UUID NOT NULL REFERENCES "training_goal" ("id") ON DELETE CASCADE,
  "name" TEXT NOT NULL,
  "starts_on" DATE NOT NULL,
  "ends_on" DATE NOT NULL,
  "weekly_minutes" INTEGER NOT NULL,
  "hard_share" SMALLINT NOT NULL,
  "focus" TEXT,
  "created_at" TIMESTAMPTZ(6) NOT NULL DEFAULT now(),
  "updated_at" TIMESTAMPTZ(6) NOT NULL DEFAULT now(),
  CONSTRAINT "training_phase_name_present" CHECK (btrim("name") <> ''),
  CONSTRAINT "training_phase_dates_in_order" CHECK ("starts_on" <= "ends_on"),
  CONSTRAINT "training_phase_weekly_minutes_positive" CHECK ("weekly_minutes" > 0),
  CONSTRAINT "training_phase_hard_share_percent" CHECK ("hard_share" BETWEEN 0 AND 100),
  CONSTRAINT "training_phase_focus_present" CHECK (btrim("focus") <> '')
);

CREATE INDEX "training_phase_goal" ON "training_phase" ("goal_id", "starts_on");
