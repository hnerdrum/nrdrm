ALTER TABLE "training_session"
  ADD COLUMN "effort" SMALLINT,
  ADD COLUMN "note" TEXT,
  ADD CONSTRAINT "training_session_effort_range" CHECK ("effort" BETWEEN 1 AND 10),
  ADD CONSTRAINT "training_session_note_present" CHECK (btrim("note") <> '');
