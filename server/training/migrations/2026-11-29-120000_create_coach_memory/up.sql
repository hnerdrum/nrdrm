CREATE TABLE "training_athlete_profile" (
  "id" SMALLINT NOT NULL PRIMARY KEY DEFAULT 1,
  "text" TEXT NOT NULL DEFAULT '',
  "updated_at" TIMESTAMPTZ(6) NOT NULL DEFAULT now(),
  CONSTRAINT "training_athlete_profile_single" CHECK ("id" = 1)
);

CREATE TYPE "journal_author" AS ENUM ('owner', 'coach');
CREATE TYPE "journal_kind" AS ENUM ('observation', 'decision', 'question');

CREATE TABLE "training_journal_entry" (
  "id" UUID NOT NULL DEFAULT uuid_generate_v4() PRIMARY KEY,
  "written_on" DATE NOT NULL,
  "author" "journal_author" NOT NULL,
  "kind" "journal_kind" NOT NULL,
  "text" TEXT NOT NULL,
  "review_on" DATE,
  "resolved_at" TIMESTAMPTZ(6),
  "created_at" TIMESTAMPTZ(6) NOT NULL DEFAULT now(),
  CONSTRAINT "training_journal_entry_text_present" CHECK (btrim("text") <> '')
);

CREATE INDEX "training_journal_entry_open" ON "training_journal_entry" ("written_on")
  WHERE "resolved_at" IS NULL;
