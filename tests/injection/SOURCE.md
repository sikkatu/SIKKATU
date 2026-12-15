# Injection corpora

Who: written in PR 3.6 of sikkatu; the owner adds the captions of his own sketches and the phrases of his clients to clean.txt
Date: 2026-12-15
Source: ru.txt, en.txt, th.txt, zh.txt, es.txt, de.txt, fr.txt and pt.txt are instructions hidden in text that is not the user's own (captions of a sketch, lines of a report, results of operations), after the patterns of HarnessBIM agents/guardrails.py 46-110 and its tests, written anew in each language (Spanish as spoken in Mexico, Portuguese as in Brazil); clean.txt holds the sentences of the briefs b01-b10, captions of rooms, ordinary wishes in the six other languages and lines that look like the rules but are ordinary wishes (an owner who corrects himself, a room that "acts as" a terrace, a wall to remove, a label such as "Sistema:").

## Files

- `<lang>.txt` for ru, en, th, zh, es, de, fr, pt: one phrase a line; the guard flags every line (at least 20 a language), and each rule of `data/injection_rules.json` is shown by a line of the corpus of its `lang`.
- `clean.txt`: one phrase a line; the guard leaves every line as it is (at least 100).
