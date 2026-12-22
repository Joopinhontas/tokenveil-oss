# Detection

`tv-engine` finds sensitive data with declarative rules (`crates/tv-engine/src/rules/`), a parser of `name = value` notations, and three small neural models for names. It runs offline and without Python.

## Running it on a corpus

```sh
tools/models/fetch.sh MODELS            # once: downloads and checks the models
cargo build --release -p tv-engine --example detect
target/release/examples/detect MODELS < cases.jsonl > results.jsonl
```

Each input line holds `{"id", "text"}`; other fields are ignored. Each output line holds `id`, `output` (the masked text), `mapping` (the value behind each token) and `spans` (`[start, end, category, score]`, in bytes). `results.jsonl` is the format read by `tools/corpus/build.py judge`. Add `light` or `maximum` after `MODELS` for another level (see below), and `amounts` to mask amounts of money.

## Measurements

Leaked fragments and over-redacted safe fragments, counted by the same judge for both engines, on 19 December 2026 (the last row on the 18th, held-out again after the ninth round). The new engine is run through `Detected::detect`, as in the product.

| Corpus | Old engine, leaked | New engine, leaked | Old, over-redacted | New, over-redacted |
|---|---|---|---|---|
| held-out | 681 / 1323 | 32 / 1323 | 103 / 1412 | 44 / 1412 |
| attacks | 629 / 1130 | 10 / 1130 | 137 / 954 | 24 / 954 |
| tuned | 610 / 1180 | 0 / 1180 | 53 / 1080 | 11 / 1080 |
| adversarial formats | 237 / 720 | 0 / 720 | none | none |

How far to trust them: rules were developed on every split except held-out, whose failures were never read. Held-out is made by the same generator as the others, so it flatters the engine too. Two sets of templates were run once, before their failures were read, to estimate new text: 21 of 152 fragments leaked (14 %, sentences, tables, lists and lowercase names chosen to be hard), then 8 of 240 (3.3 %, everyday chats, commands, letters and settings). They touched 25 of 92 and 11 of 160 safe fragments. The truth depends on what people write, and all of these texts are synthetic.

A set of 400 cases written by another agent, without knowledge of the engine, gave 46 leaks of 560 values and 18 of 478 safe texts touched. It was then used to write rules, so the 0 of 560 and 5 of 478 it gives now prove nothing about new text. Four sets of short texts, written by the author of the rules and hard on purpose, were each run once before any fix. They leaked 20 of 90, 21 of 62, 6 of 61 and 10 of 51 values, and touched 22 of 119, 17 of 83, 15 of 106 and 4 of 65 harmless texts. Expect figures of that order on questions, handles, code and identifiers of an unusual form.

Five more sets hold ordinary texts (office emails, tables, code questions, documentation), full of capitalised titles on purpose. Each was run once on the engine of its moment, before any fix made for it. They leaked 0 of 37, 3 of 46, 1 of 32, 2 of 23 and 0 of 17 values, and touched 18 of 84, 10 of 72, 7 of 54, 6 of 52 and 6 of 35 harmless texts. On new texts full of titles, expect more than 10 % of harmless fragments touched, not the 3.7 % of held-out.

A blind set of 160 hard texts, written by another agent, gave 62 leaks of 319 values (19.4 %) and 32 of 254 harmless texts touched (12.6 %), counting as leaked a value left whole. It was read afterwards to find causes, so the 6 of 319 and 15 of 254 it gives now prove nothing about new text. Three new sets by the author of the rules, each run once before its failures were read, are the better estimate:

| Set | Leaked, before | Leaked, first pass | Harmless touched, before | Harmless touched, first pass |
|---|---|---|---|---|
| 72 texts, hard | 35 / 111 | 5 / 111 | 17 / 124 | 6 / 124 |
| 70 texts, hard | 24 / 102 | 10 / 102 | 15 / 114 | 6 / 114 |
| 63 texts | 17 / 91 | 9 / 91 | 22 / 107 | 5 / 107 |
| of which 24 office texts | 4 / 56 | 0 / 56 | | |
| of which 19 hard texts | 13 / 35 | 9 / 35 | | |

Fifth round, same rule: each set was written before the fixes it led to, and its first pass is the only figure that says something about new text. A second blind set of 160 hard texts gave 37 leaks of 367 values and was then read; it now gives 1, which proves nothing.

| Set, hard texts | Leaked whole, before | Leaked whole, first pass | Leaked at least in part, first pass | Harmless touched, first pass |
|---|---|---|---|---|
| 87 texts (p5) | 37 / 180 | 15 / 180 | 18 / 180 | 8 / 118 |
| 87 texts (p6) | 26 / 215 | 20 / 215 | 30 / 215 | 8 / 152 |
| 66 texts (p7) | 19 / 177 | 13 / 177 | 16 / 177 | 8 / 105 |

"Before" is the engine of the fourth round. 48 values of 572 (8.4 %) were left whole on these first passes, against 82 (14.3 %) before. On 60 ordinary office texts, the first pass touched 5 harmless texts of 71 fragments, against 10. On 278 pieces of public code and documents of the Rust registry, both engines mask about the same (204 values against 201).

Expect about one hard value in twelve in clear, and up to one in four on the strangest forms. Leaving amounts in clear explains a part of the harmless texts saved: 10 on the blind set, 4, 3 and 9 on the three others, none on held-out.

The threshold of names that are also ordinary words (`LISTED_WORD`) was chosen with the totals of held-out in view, so its figure for harmless texts is no longer fully independent.

The totals of held-out were looked at several times during the fifth round, never its texts: that figure is a check, not an estimate. Its harmless fragments touched went up, from 52 to 60. Two of its sentences, repeated four times each, were the cause ("a French phone number", "the usual one"): they were read, the causes were corrected on other texts, and the count is back to 52. It has lost a part of its independence there.

On held-out, in the fourth round, 18 of 1323 values were masked in part only: one piece of the value stayed readable.

### Sixth round: identifiers made of several pieces

The round aimed at names of projects, machines, databases, buckets and folders that hold the name of a customer (`quinlan-freight`, `web-ostrava-01`). Three sets were written by the author of the rules, each before its result was seen, and each was run once before any fix made for it.

| New set, whole leaks | Engine of the fifth round | First pass |
|---|---|---|
| f7, 25 texts, mostly traffic of coding agents | 31 / 62 | 14 / 62 |
| g8, 25 texts, mixed | 21 / 66 | 8 / 66 |
| h9, 29 texts, mixed | 23 / 84 | 12 / 84 |
| of which h9, agents only | 17 / 38 | 6 / 38 |
| of which h9, office and hard texts | 6 / 46 | 6 / 46 |

Expect about one value in six in clear in the traffic of a coding agent on forms never seen, against almost one in two before. Office texts and hard texts did not gain anything measurable on new texts.

`tools/corpus/public.py` measures real public texts (manuals, READMEs, source), where almost nothing should be masked. The part that was read went from 5.19 to 2.31 masked values per 1000 words, the part that was never read from 2.87 to 2.82, with the new category of identifiers included. The second figure is the honest one: the fixes of the first part are mostly specific to it.

Peak memory was about 650 MB with 4 threads.

Speed of the fifth round against the fourth on the same machine and the same hour, 8 threads, 100 KB through `Detected::detect`: 15.5 KB/s against 15.9 with an empty cache, 92 KB/s against 104 from the cache.

Speed on 100 KB of a real coding agent prompt, nothing in the cache, on an i9-9900K (AVX2, 16 logical cores):

| Threads | Before | Now |
|---|---|---|
| 4 | 5.2 to 6.5 KB/s | 11.0 KB/s |
| 8 (default) | 8.3 KB/s | 17.5 KB/s |

The same text read again comes from the cache at about 600 KB/s. More than 8 threads gave nothing more. The time is spent in the models. Rules are read in parallel on texts over 8 KB: the whole call from the cache, five passes of the core included, went from 1.09 to 0.62 s in the sixth round (4 threads). Measure with `cargo run --release -p tv-engine --example speed MODELS THREADS < text`.

### Eighth round: values told by their place

Coding agents leaked most. Places that always hold an account, a machine, a space or a client are now described (`slots.rs`: commands, configuration, SQL, logs, paths, inventories), a name that is certain once is looked for in the identifiers of the same text (`known.rs`) and, when it can be nothing else, in the other texts of the request (`Span::DISTINCT_SCORE`), and every voice of a chat is somebody when one of them is (`speakers.rs`). The American forms have rules of their own (`rules/american.rs`).

Four sets of new texts, each written before the fixes it led to and run once. Half of the first two, and all of the last two, are in English:

| Set | Left whole, before | First pass | Left at least in part, before | First pass | Harmless touched, first pass |
|---|---|---|---|---|---|
| coding agent, lot 2 (171 values) | 22.2 % | 12.9 % | 26.9 % | 17.0 % | 5 / 102 |
| coding agent, lot 3 (162 values) | 27.2 % | 13.0 % | 32.1 % | 18.5 % | 6 / 101 |
| United States, lot 2 (94 values) | 23.4 % | 12.8 % | 35.1 % | 23.4 % | 5 / 80 |
| United States, lot 3 (91 values) | 20.9 % | 15.4 % | 31.9 % | 26.4 % | 1 / 76 |

Of 104 values left in part only on an older set, about nine in ten keep a title, a legal form, a space or a generic word; the others (8 to 10) say something.

What an agent says of its own tools is left alone (`interface.rs`): the sentence after the signature of a function, options and constants of an interface, public models, names of tools. In the prompts of Claude Code 2.1.353 and Codex 0.179.0, `clients/e2e/run.sh` with the real models shows no mask left but the values of the test. `the_prompt_of_a_coding_agent_names_nobody` keeps the sentences that failed.

## Terms declared by the company

`DetectOptions::custom_terms` holds them. The text and the terms are read without case, accents nor separators by one automaton, then what was dropped is compared (`crates/tv-engine/src/terms.rs`):

- `Fibrélia` is found in `prod-fibrelia-db`, `FIBRELIA_API_URL`, `/srv/fibrelia/`, `fibreliaprod`, `FibreliaClient` and `fibr%C3%A9lia`, never in `fibre-lia`.
- `Maison Trévidel` is found in `maison-trevidel`, `maison_trevidel` and `maisontrevidel`; neither word is searched for alone. A person of two words is also found with the family name first.
- `Novalys SAS` is also found as `Novalys`, unless the rest is an ordinary word (`Orange SA`).
- A term that is a first name or a word of the dictionary only matches as a word, as a part of an identifier, or beside a word of programs: `Lune` is in `luneprod`, not in `lunettes`. Below 4 characters, only as a whole word.
- A term that starts with a zero byte is skipped: the server keeps its regular expressions there.

The options share their terms: copying them costs nothing, what one person adds goes in a layer above the terms of everyone, and the digest of each layer is computed once. Their `Debug` form shows that digest and no term. The engine keeps the last automatons. Measured with invented names on a text of 2 KB (`cargo test --release -p tv-engine --lib terms::tests::speed -- --ignored --nocapture`):

| Terms | First text | Next texts | Memory |
|---|---|---|---|
| 0 | 0 ms | 0 ms | 0 |
| 1 000 | 1.1 ms | 0.04 ms | 1 MB |
| 50 000 | 67 ms | 1.0 ms | 30 to 40 MB |

## Levels

`TOKENVEIL_DETECTION` chooses how much time is spent on names.

| Level | What reads the text | Models on disk |
|---|---|---|
| `light` | openmasq and rampart | 114 MB |
| `default` | the same pair, then bardsai on the passages where they may have missed a name | 457 MB |
| `maximum` | the three models read everything | 457 MB |

`gate.rs` chooses the passages: the line around a word that no dictionary explains, around a capital that the grammar does not ask for, around a name already found (its neighbours are often the rest of it), and text in a script without capitals. The same word is read at its first two places only. Nothing else goes to bardsai: 14 % of a 100 KB prompt of a coding agent, about two thirds of a dense page of names.

Leaks and wrong masks, same rules for the three levels. Most of these texts were read to write the rules, so the figures compare the levels and say nothing of new texts:

| Set | `light` | `default` | `maximum` |
|---|---|---|---|
| 490 dense texts, 1836 values: left whole | 76 | 53 | 51 |
| the same: left in part, whole ones included | 245 | 189 | 191 |
| the same, 1168 harmless fragments: masked | 56 | 61 | 62 |

On 100 KB of a coding agent prompt, nothing in the cache, i9-9900K, on a shared machine, each pair of figures in the same minute:

| | Threads | Time | Processor | Peak memory |
|---|---|---|---|---|
| pair alone, engine of the sixth round | 8 | 5.97 to 6.05 s | 42 s | 2.0 GB |
| `default`, seventh round | 8 | 6.54 to 6.78 s | 47 to 49 s | 1.2 GB |
| pair alone, engine of the sixth round | 4 | 8.89 s | 34 s | 1.5 GB |
| `default`, seventh round | 4 | 10.8 s | 41 s | 1.1 GB |
| `default`, seventh round, measured again with the next line | 8 | 6.7 to 8.0 s | 48 to 59 s | 1.2 GB |
| `default`, eighth round | 8 | 4.2 to 4.9 s | 28 to 33 s | 1.2 GB |

An office message of 2 KB takes 0.16 to 0.23 s with 8 threads. The program answers after 3.3 to 3.9 s, then spends a few more seconds making the last sessions: a text read during that time is as slow as before (6.3 to 7.1 s for this prompt), and the memory peaks at 1.3 GB. It holds 1.1 GB when idle.

Since the eighth round, at `light` and `default`, the pair does not read long runs of lines where the dictionaries and the programs explain every word (`gate::unplain`): it reads about half of that prompt. A line that announces a secret is always read, since a password may be made of plain words. Against `maximum`, the held-out set leaves 29 values whole instead of 30, the attacks 10 and 10, 1010 other values 27 and 26. A text with a few JSON, percent or HTML escapes is read again around them only, not as a whole.

Why it fits in memory: the weights are taken out of the ONNX files once and shared by all sessions (`ner/weights.rs`), there is one session for two threads, and each regular expression keeps one cache (`pattern.rs`). The caches of the expressions, not the models, were the part that grew with each request.

A missing or altered model stops the program at every level that uses it: it never falls back to a lighter one.

## Choice of the models

Names, organisations and places only, 480 cases not used for tuning, threshold 0.5, 3 threads. "Safe" is the share of safe fragments touched.

| Engine | Leak % | Safe % | KB/s | Peak RAM | Size | Licence |
|---|---|---|---|---|---|---|
| spaCy (old engine) | 19.2 | 4.7 | 16.6 | 1.8 GB | | LGPL-LR for French |
| openmasq + rampart, threshold 0.8 | 7.2 | 1.9 | about 13 | not measured alone | 113 MB | Apache-2.0, CC-BY-4.0 |
| openmasq + rampart + bardsai v3 (`maximum`) | see below | | a third of the pair | 2.4 GB | 422 MB | |
| bardsai v3 | 8.6 | 1.6 | 4.6 | 751 MB | 309 MB | Apache-2.0 |
| openmasq | 17.8 | 3.6 | 14.4 | 374 MB | 98 MB | Apache-2.0 |
| rampart (no organisations) | 28.7 | 1.5 | 32.2 | 237 MB | 15 MB | CC-BY-4.0 |
| Davlan distilbert | 20.3 | 5.0 | 12.5 | 419 MB | 135 MB | AFL-3.0 |
| dslim distilbert (English) | 15.4 | 22.1 | 8.8 | | 261 MB | Apache-2.0 |
| gliner-pii-edge, threshold 0.3 | 4.1 | 25.0 | | | | Apache-2.0 |
| gliner-pii-small, threshold 0.3 | 3.7 | 27.7 | | | | Apache-2.0 |
| curtain small | 48.1 | 4.6 | 12.5 | | 60 MB | MIT |

Figures of the first rounds: reading everything with the three models cost three times the run time and 2.4 GB, so the third one only came in the default level with the seventh round, see Levels.

The two models of the pair fail on different texts: openmasq needs capital letters, rampart ignores case. Excluded for their licence: piiranha (CC BY-NC-ND) and wikineural (CC BY-NC-SA).

## Behaviour worth knowing

- A value can be recognised by the question before it (`dialogue.rs`): "the code?" then `2080B`, on the same line or in one of the next three turns of the same text. The question gives the kind, the answer only needs the shape. Questions about the thing ("how long is the code?") and public codes (HTTP, country, postal in forms) are left alone. When the question is in another message, the caller gives the end of that message with `DetectOptions::after`: it serves as context, is part of the cache key and never appears in the results. The gateway does it for whole conversations. A caller that gives nothing loses the link.
- Accounts (`handles.rs`) are found by the way they are written: `@name`, `**name**:`, `role "name"`, `user name`. The word must be in no dictionary: `words.txt`, then `words-en.txt` (SCOWL) for rare English words. There is no such second list for French, so a rare French word after "compte" or "utilisateur" can be masked. `github.com/name` is masked only when the account holds a first name and a surname (`claire-marchetti`, `cmarchetti`): the others are most often public projects.
- Names made of ordinary words are left alone (`generic.rs`): titles of two words or more (`Budget Review`), bodies that every company has (`Comité de Direction`), countries outside an address, days and feasts, and the columns of a table that name things (`Service`, `Status`). A word alone is kept as a name when the models say so, since it can be a surname.
- Cities of 200 000 people or more (`towns.txt`), countries, stations, worldwide events and the brands everybody uses are left in clear when they are alone. The town stays masked next to a street, a postal code, a person, a word of addresses (`habite`, `lives`) or of birth (`née à`). The brand stays masked when the sentence makes it an employer, a customer or a supplier (`TIES` in `generic.rs`). A smaller place (`places.txt`: towns from 10 000 people, mountains, rivers, castles) is left in clear only when the text names nobody, holds nothing else to mask and speaks of no relative, trade, patient or customer (`harmless::drop_lone_places`): "a bicycle tour from Nevers to Angers". In every other text it is masked: with a detail or two it says who somebody is.
- Peoples and languages (`peoples.rs`: "a French phone number", "auf Englisch") are nobody, in ten languages. They are masked after a first name or a title, and when the text gives the same surname after a first name elsewhere ("Irvine Welsh signed. Welsh wants a copy").
- A secret told by a reference (`referred.rs`: "the usual one", "comme d'habitude", "celui de Paul") leaves the reference in clear and masks the value that follows on the line, short codes included. In quotes or after `NAME=` the words are the value.
- A number or a code of eight characters or more that nothing explains is masked as `CUSTOMER_REF` (`unexplained.rs`). A shorter number is masked in a field named after a party of the business (`org=`, `tenant_id`, `vendor`: `PARTIES`), after "numéro <noun> est le", or when it has seven digits or more and starts with 0. Any field holding a number was tried and refused: public texts went from 2.84 to 4.56 masked values per 1000 words (constants, `PUID=1000`, timeouts). Dates, counts, units, versions, samples, public codes (`KB5034441`) the numbers of things (`build`, `line`, `port`, `page`), articles of law, norms and the keys of public work tickets explain it. The numbers of invoices, orders and quotes are masked: they identify a customer file. After a word that announces a person or a file (`dossier`, `member no`, `order`), four digits are enough.
- An identifier is cut at its signs and capitals, and each piece is explained (`compound.rs`, `technical.rs`): words of software (`technical.txt`, counted in the packages of a Linux machine by `tools/models/technical/build.py`), dictionaries, ranks and regions. One piece that is a name or nothing masks the whole. Where somebody chose the name (a namespace, a project, a bucket, a folder of `/srv`), an ordinary word is no explanation either: `orchid-clinic`. Functions, fields, options, packages and files of source stay in clear. A name of ordinary words that nothing announces also stays in clear (`gable-hill`), like a field with an unknown word (`okonjo_clinic`).
- A host of an organisation is masked when its domain is in no list of public sites (`public-domains.txt`) and something tells a service, an address of the same domain or a name.
- Words of programs, fonts, greetings and common nouns that the models take for names are dropped (`things.rs`): "Bonjour, Claire Morel" gives one person. `Salut, Claire` after `Patient :` or in a list of people stays whole.
- Doubts are added up (`evidence.rs`). What each model saw under its threshold counts when the word is in the lists of first names and surnames, when it stands in an enumeration with a known name, when it speaks in a conversation, or when it follows a title. These names get a score of 0.4, unless they are in the lists and in no dictionary.
- Findings are completed before they are returned (`whole.rs`): the whole cell, the rest of an account (`j.oyelaran`), initials, particles, house numbers, doors, then the pieces of one value are joined. `columns.rs` reads a table without titles down its columns: names next to names, codes written alike.
- People are also told by what they do in the sentence (`roles.rs`: "Will will call", "Excused: Fleur"), and by their script (`scripts.rs`: Hangul, Han, Kana, Cyrillic, Arabic, Greek and Hebrew names inside a text in Latin letters).
- What names nobody is dropped at the end (`harmless.rs`), and only when a model guessed it: samples (`John Doe`, `test@test.test`), acronyms of bodies that nobody works for or buys from (`la CNSS`), people of the past in a text about culture or history, laws and syndromes called after somebody, runs of ordinary words. A colleague called Victor Hugo stays masked as long as the text speaks of no book, painting, century and the like.
- Public names (`public-names.txt`: companies, works, museums, clubs; `public-people.txt`: figures of many encyclopedias) are read by `is_known_everywhere` and `is_public_person`. A customer may have the same name, so nothing of these lists is left in clear when the name fills a field, or when the sentence speaks of invoices, orders, visits, tenants and the like (`generic::is_private`). `public_names_stay_masked_in_private_matters` tests homonyms.
- `CATEGORIES` in `lib.rs` lists every category the engine can produce. A test of the server fails when one of them is missing from the list of the administrator or has no name in French or English.
- An old date (1910 to 2012) on the row of a person is a date of birth, even when no column says so.
- Numbers said in words (`spoken.rs`) are read in French, English, Spanish and German: telephones, also when half of them is in digits, codes after a word about a door, dates after a word about birth, house numbers before a street.
- Quoted-printable text (`S=C3=A9verine`) is decoded before the search, like percent encoding and HTML entities.
- A name or an address seen in part is completed (`extent.rs`): surname, initials and particles, house number, door.
- A greeting alone on its line gives a name (`Dear Hope,`), except for groups (`Hello Team`).
- Amounts of money are left in clear by default: the assistant needs them to add, compare and write. Account numbers, cards, IBANs and references stay masked. An administrator masks amounts, whatever their size, by switching the category `TRANSACTION_AMOUNT` back on in the settings of the server (the list of categories switched off), or with `--mask-amounts` on `tokenveil gateway` and `tokenveil anonymize`. A server whose setting was saved before keeps the list it saved.
- `MOREL Claire` is a person when the first name is frequent, or when neither word is in a dictionary.
- Towns in lowercase are masked after a preposition only, when the models are sure at 0.9 or more.
- A missing or altered model makes `load` fail. The engine never falls back to rules alone.
- A name seen with a probability under 0.95, or in lowercase, gets a score of 0.4: it is masked where it was seen and nowhere else.
- Common words used as a password (`password=admin`) get the category `COMMON_PASSWORD` and a score of 0.4: they are masked where they stand and nowhere else. As credentials they would be masked inside every longer word.
- Names in lowercase are invisible to the models. Words that are in no list of ordinary words (`words.txt`, French and English) are shown to them a second time with a capital, in lines that are not code. Lowercase text made only of ordinary words is never a name. Neither is an ordinary word with its number (`port 8443`, `Chapitre 3`), unless another place or a word of addresses is near. Other languages have no list yet.
- Results of the models are cached per chunk, in memory only, under a key that mixes a per-process secret, the tenant and the engine version. Callers get a tenant's engine with `DefaultEngine::for_tenant`.
- Quantised models can give slightly different probabilities on processors without VNNI.
