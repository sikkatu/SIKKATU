# The trace of a session

Who: written in PR 4.7 of sikkatu; the owner reads the summary and says whether it is clear without an explanation
Date: 2026-12-23
Source: a made-up stretch of a dialogue, in the form the program writes: the words of the user read by the model, a release the checks did not let through because the plan is older than the brief, a reply of the dialogue, and a generation of the plan that was cut off.

## Files

- `events.jsonl`: the events of the trace, a line each: the six of the plan (`llm`, `op`,
  a refused `op`, `check`, `gate`, `llm`) with the beginnings that go before them
  (`start`, `ask`), and the beginning of an operation that never ended.
- `expected.txt`: what `sikkatu trace summary` prints for them in Russian, for a project
  that has spent 118240 tokens of its 3000000 in all. `cargo xtask trace-golden --update`
  writes it; the test `trace_summary` of `sikkatu-agent` compares it byte for byte.
