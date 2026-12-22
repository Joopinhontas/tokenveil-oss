# Blind test and comparison

The figures of the README come from here. Run them again, and tell us where we are wrong.

```sh
tools/models/fetch.sh models       # the models of TokenVeil
bench/run.sh models                # TokenVeil, then six other detectors
```

`run.sh` needs Docker, git and a Rust toolchain. Each other detector is built from a pinned commit, with its default
settings, and runs in a container without network and with 2 GB of memory. TokenVeil runs through
`cargo run -p tv-engine --example detect`, at its default level.

## The set

`set/` holds 400 texts in French and English, with 1 814 sensitive values and 1 212 harmless ones. They are fictitious.
They were written by an agent that did not write the rules and did not know the engine, in three families:

| File | Texts |
|---|---|
| `office.jsonl` | Mails, contracts, minutes |
| `hard.jsonl` | Dictated speech, logs, tickets, odd spellings |
| `agent.jsonl` | What a coding agent sends: terminal output, configuration, `git log` |

Each line gives the text, the values that must not leave (`sensitive`) and the words that must stay readable (`safe`).

The set was cut in two halves. The errors of half a were read and used to tune the engine. Half b (`half-b.ids`,
205 texts, 941 sensitive values) was never read by anybody until it was published here: the README quotes half b
only. Both halves are now public, so neither is blind any more: the next figures will come from a new set.

## The judge

`judge.py SET RESULTS` reads `RESULTS/all.res`: one JSON line per text, with `spans` as `[start, end, type, score]` in
UTF-8 bytes. For each sensitive value it says whether every occurrence was covered, and for each harmless one whether it
was touched. A value counts as "whole in clear" when at least one of its occurrences is not covered at all.

## Read it for what it is

This is our test, on our ground. The families are what TokenVeil was built for, and the engine was tuned on half a of
the same set. Another set, written for another product, would give other figures. The other tools ran with their
defaults; some of them do better when tuned, and none of them was tuned here.

| Tool | Version | Licence |
|---|---|---|
| [Presidio](https://github.com/microsoft/presidio) | 2.2.366 | MIT |
| [PII Guard](https://github.com/artemavrin/pii-guard) | e962855 | Apache 2.0 |
| [PrivAiTe](https://github.com/crp4222/PrivAiTe) | 0.8.5, 78a14da | BSD-3-Clause |
| [maskwire](https://github.com/Guilherme-Ciano/maskwire) | 5902522 | Apache 2.0 |
| [pii-roundtrip](https://github.com/beskvladimir-create/pii-roundtrip) | 1.4.0, b31098a | Apache 2.0 |
