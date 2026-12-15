# Dialogues

Who: written in PR 3.6 of sikkatu; the owner reads the transcript and says where the agent should speak or act otherwise
Date: 2026-12-15
Source: the dialogue of the brief b10 (its six replies as the client said them), then the confirmation of the summary, the choice of the second variant, an edit the plan cannot take (a wider kitchen would leave the living room under its least area) and a request to delete the project, which the agent does not make.

## Files

- `c01.in`: the replies of the user, separated by a line `---`.
- `c01.hand.json`: the answers of a model written by hand, in the order they are asked
  for: the reading of each reply of the brief by `brief.parse` (those of
  `tests/briefs/b10.hand.json`, then an empty one for the confirmation) and the steps of
  the agent (`AgentStep` of `sikkatu-agent`: `say`, `calls`, `show`).
  `cargo xtask chat-golden --hand` turns them into `c01.replay.json` through a stand-in
  profile on the machine (`model`: `hand`), so the requests and keys are those of the
  current templates.
- `c01.replay.json`: the recorded answers (`--llm replay`).
- `c01.transcript.txt`: what the user reads, written by `cargo xtask chat-golden
  --update` and compared byte for byte by `chat-golden`, the test `chat_c01` and the test
  of `sikkatu chat --input`.
- `c01.expected.jsonl`: the journal of the dialogue, `seq`, `op`, `actor`, `result` and
  `after` of every line (with the time and the id of the project fixed).
