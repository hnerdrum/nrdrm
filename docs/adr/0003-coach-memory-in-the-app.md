# The coach's memory lives in the training app, not in a model

Status: accepted (2026-11-20). See `.scratch/training-coach/spec.md`.

The owner wants an AI to judge whether training is on track for a goal (the mark in Birkebeinerrennet 2027) and to suggest changes. That needs memory across weeks: what was decided, why, and when to look again. A chat assistant's own memory (a Claude Project, a chat history) is tied to one product and one model, and the app can't read it.

We keep that memory in the training database: an athlete profile, a journal of dated observations, decisions and questions, plus the goal and its phases. The coach reads and writes it over MCP. The model is swappable: we start with Claude over MCP, and an in-app scheduled review (for example on an EU-hosted model in the `agents` service) can later read and write the same memory.

Numbers are computed by the server (the summary), not by the model. Models are unreliable at arithmetic over many sessions, and the same numbers should reach every coach.

We considered a vector store or embeddings for retrieval. We turned it down: a season is a few hundred sessions and a short journal, which fits in one prompt.
