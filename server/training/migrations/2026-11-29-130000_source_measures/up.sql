ALTER TABLE "training_session_source"
  ADD COLUMN "average_heart_rate" SMALLINT,
  ADD COLUMN "max_heart_rate" SMALLINT,
  ADD COLUMN "elevation_gain" INTEGER,
  ADD CONSTRAINT "training_session_source_heart_rate_positive"
    CHECK ("average_heart_rate" > 0 AND "max_heart_rate" > 0),
  ADD CONSTRAINT "training_session_source_elevation_not_negative"
    CHECK ("elevation_gain" >= 0);
