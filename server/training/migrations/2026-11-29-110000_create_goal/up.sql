CREATE TABLE "training_goal" (
  "id" UUID NOT NULL DEFAULT uuid_generate_v4() PRIMARY KEY,
  "name" TEXT NOT NULL,
  "event_date" DATE NOT NULL,
  "sport" TEXT NOT NULL,
  "distance" INTEGER NOT NULL,
  "target_duration" INTEGER NOT NULL,
  "note" TEXT,
  "created_at" TIMESTAMPTZ(6) NOT NULL DEFAULT now(),
  "updated_at" TIMESTAMPTZ(6) NOT NULL DEFAULT now(),
  CONSTRAINT "training_goal_name_present" CHECK (btrim("name") <> ''),
  CONSTRAINT "training_goal_sport" CHECK ("sport" IN ('run', 'ride', 'ski')),
  CONSTRAINT "training_goal_distance_positive" CHECK ("distance" > 0),
  CONSTRAINT "training_goal_target_positive" CHECK ("target_duration" > 0),
  CONSTRAINT "training_goal_note_present" CHECK (btrim("note") <> '')
);

CREATE INDEX "training_goal_event_date" ON "training_goal" ("event_date");
