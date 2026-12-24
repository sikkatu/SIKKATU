# Dialogues

Who: written in PR 3.6 of sikkatu; the owner reads the transcript and says where the agent should speak or act otherwise
Date: 2026-12-15
Source: the dialogue of the brief b10 (its six replies as the client said them), then the confirmation of the summary, the choice of a variant (since PR 4.2 the third), an edit the plan cannot take (a wider kitchen takes the living room below the area the client named and its own window gives too little light) and a request to delete the project, which the agent does not make. c02 (PR 3.12): the description of the owner (`tests/briefs/b20.txt`, read as `b20.hand.json` reads it), then short answers (the plot and the road), a refusal of a room the architect proposed and a new one, a "no" to the summary, an edit and the confirmation; its plan is the variants of the brief with the path of their sheet. To the "no" the agent answers with a call of `brief.confirm`, as a model may after a short reply: the program refuses it (`brief-reply-no`) and the agent asks what to fix. No number of its words is marked as not verified: they all stand in the brief. c03 (PR 3.17): a dialogue in English, written with sikkatu in PR 3.17: the first words name a one-storey house of about 120 m² with two bedrooms, a living room and a kitchen, then the plot and the road, the confirmation and the choice of the first variant; the project speaks English from the first reply, and its transcript has no Russian word. c04 (PR 3.17, third part): a dialogue in Spanish of Mexico, written with sikkatu: the first words name a one-storey house of about 100 m² on a plot of 15 by 25 m, then the user asks to go on in English and the agent calls `brief.lang`, the summary comes in English and is confirmed. c05 (PR 3.18): a dialogue in Russian, written with sikkatu: a one-storey house of about 120 m² on a plot of 20 by 30 m; the user answers the sheet of the variants in SikkatuCAD twice: first with marks and a remark (the kitchen is small, it must be 16 m² or more) and no choice, so the remark goes to the brief word for word, the brief is confirmed again and the variants are made anew; then with the first variant chosen and a remark at the bathroom, so the variant is applied and the bathroom made deeper. c06 (PR 4.2): a dialogue in Russian, written with sikkatu: a two-storey house of about 130 m² on Phuket; the first variant is applied and the agent offers the frame; without a report of the ground the frame comes without a foundation and the agent asks for the report; the user puts `geology.json` of `tests/geology/th01` into `inputs/` and says where one borehole stands, so the report goes in and the foundation is chosen (separate caps, with the words of the report about a foundation without piles); then the user asks what a raft would be, hears how much concrete it takes and goes back to the choice of the program. Since PR 4.3 the dialogue goes on: the user settles on walls of aerated concrete and asks what the house weighs, so the frame is derived anew and the loads are built; asks for the loads of the columns for those who drive the piles; and asks to see them, so the release goes out with `model.loads.json`. Since PR 4.8 the agent asks, with the offer of the frame, for the walls and for the heavy things of the user: a water tank of a thousand litres will stand in the bathroom upstairs, so it is written down before the frame is derived and is among the weights of the house. c07 (PR 4.8): a dialogue in Russian, written with sikkatu: a two-storey house of about 140 m² on an irregular plot the user drew in Google Earth (`tests/site/g01.kml`) and knows the area of by the papers; the agent takes the plot from the file, sets it against that area and asks for the road; the user names it and wants a hot tub in the second bathroom, which is written down as a heavy thing; the brief is confirmed and three variants are made on the plot. c08 (PR 3.19): a dialogue in Russian, written with sikkatu: a one-storey house of 100 m² on a plot of 9 by 24 m, where no such house stands; the refusal names the changes that give one, each checked by building it, the user chooses the smaller area in a few words, the brief is confirmed again and a narrow long house is given.

## Files

- `cNN.in`: the replies of the user, separated by a line `---`.
- `cNN.hand.json`: the answers of a model written by hand, in the order they are asked
  for: the reading of each reply of the brief by `brief.parse` (for c01 those of
  `tests/briefs/b10.hand.json`; a plain yes or no to the summary is read by no model
  since PR 3.12, so it has none) and the steps of
  the agent (`AgentStep` of `sikkatu-agent`: `say`, `calls`, `show`).
  `cargo xtask chat-golden --hand` turns them into `cNN.replay.json` through a stand-in
  profile on the machine (`model`: `hand`), so the requests and keys are those of the
  current templates.
- `cNN.answerK.json`: what the user answers on the sheet of the variants in SikkatuCAD
  before their reply K (`sikkatucad-answer`, version 1); `chat-golden` puts it into
  `inputs/variants.answer.json` with the run and the hash of the sheet made last.
- `cNN.inputsK.json`: what the user puts into `inputs/` before their reply K: the names
  there and the files of `tests/` they come from.
- `cNN.replay.json`: the recorded answers (`--llm replay`).
- `cNN.transcript.txt`: what the user reads, written by `cargo xtask chat-golden
  --update` and compared byte for byte by `chat-golden` (c01 also by the test `chat_c01`
  and the test of `sikkatu chat --input`; c03 by `chat_c03_in_english` and
  `chat_in_english_gives_its_transcript`; c04 to c08 by `chat-golden`).
- `cNN.expected.jsonl`: the journal of the dialogue, `seq`, `op`, `actor`, `result` and
  `after` of every line (with the time and the id of the project fixed).
