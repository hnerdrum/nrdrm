# Recipes

Postgres-backed recipe API. Persistence goes through [Poppy](https://github.com/hnerdrum/poppy): this app owns the Schema, a thin codegen executable, and the generated Client.

## Language

**Schema**:
The Haskell description of models, relations, and unique constraints. It is the input to codegen and the source of truth for the Client. You write it as a builder (tables, columns, relations), not as `data` types.
_Avoid_: persist models, schema.prisma, entity defs, row types as authoring

**Client**:
The generated per-model API used by application code to query and write.
_Avoid_: query builder, repository, DAO

**Include**:
A query-time combinator tree — one function per relation — passed as `include_` on the query record. Writes take the same combinator as the returned shape. The Client result type is the named ADT for that tree.
_Avoid_: join, eager load, populate, preset, includeGraph

**Codegen**:
The tool that turns a Schema into table types and a Client.
_Avoid_: Template Haskell splice, persist quasi-quoter

**Runtime**:
The library the generated Client (and hand-written code) calls at query time.
_Avoid_: core, engine, backend

**Drift**:
A mismatch between the Schema and the live Postgres catalog (tables, columns, nullability, keys, uniques, enums).
_Avoid_: migration, schema diff

# Training

The owner's training log: sessions of running, riding, skiing and strength, a web app and an MCP server. "Preset" in the Recipes section above (under **Include**) is unrelated.

## Language

**Session**:
One logged workout on a date. Its body is a sport, for a run, ride or ski the distance and time it took, and an ordered list of blocks. A body with no blocks is a steady session.
_Avoid_: activity (that is a Garmin record a session may be imported from), workout

**Block**:
One part of a session body, in order: a steady stretch (warmup, cooldown, easy, tempo), a set of repeats, or an exercise with its sets. A run, ride or ski takes steady and repeats blocks; strength takes steady and exercise blocks. Blocks outline the session and may add up to less than its distance and time, never more.
_Avoid_: segment, step, phase, lap (that is a Garmin record), interval (repeats are one kind of block)

**Preset**:
A named session body with no date, kept to start new sessions from. Logging a session from a preset copies the body; changing the preset later leaves logged sessions alone.
_Avoid_: template, routine, workout, plan, favourite

**Effort**:
How hard a whole session felt, 1–10, set by the owner after the session. Easy is 1–4, moderate 5–6, hard 7–10. It sits beside the body, not in it, so a preset has none.
_Avoid_: RPE (fine in conversation; the code says effort), intensity, feel

**Load**:
Effort × minutes of a session. Computed, never stored. A session with no effort, or no time (strength), has no load.
_Avoid_: TSS, training load (that is a Garmin number we don't have), stress

**Goal**:
An event the owner trains for: a name, a date, a sport (run, ride or ski), a distance and a target time, with a note on where the target came from. "The goal" is the one with the nearest event on or after today.
_Avoid_: target (that is the time inside a goal), race, objective

**Phase**:
A dated part of the training towards a goal (base, build, race-specific, taper), with weekly targets for hours and for the share of hard sessions, and a focus in words. Phases of one goal do not overlap and end on or before the event.
_Avoid_: block (that is part of a session body), period, cycle, plan, week

**Summary**:
Weeks of training reduced to numbers by the server: hours by sport, load, sessions by effort band, the longest session, each week against the phase that covers most of it, and averages over full weeks. The coach reads it rather than adding up sessions.
_Avoid_: report, analysis, stats

**Athlete profile**:
One text the owner and the coach keep about the owner: injuries, available days, equipment, technique, what has worked. Durable facts only; dated decisions go in the journal.
_Avoid_: bio, settings, memory

**Journal entry**:
A dated observation, decision or question, written by the owner or the coach. It may have a date to look at it again (it is due from then), and it is resolved when it no longer applies. The profile and the journal are the coach's memory between reviews.
_Avoid_: note (that is on a session), log (that is the sessions), memory

**Measures**:
Numbers the watch recorded for a session imported from Garmin: average and max heart rate and elevation gain. They sit on the session's source. Context only; nothing is computed from them, since wrist heart rate on a basic watch is rough.
_Avoid_: metrics, stats
