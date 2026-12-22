# Contributing

Thank you for helping. The project is small, so a short note before a large change (an issue) saves everyone time. Security problems do not go in issues: see [SECURITY.md](SECURITY.md).

**Never put real data in an issue, a test or a commit.** No real names, numbers, keys, addresses or company text. Invent them. The repository is scanned for secrets, and a real one would have to be removed from the history.

## Build and test

You need Rust (the version in the `Dockerfile`), a C++ compiler, and for the web interface Node 24.

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny check                         # licences, advisories, origin of crates
tools/ci/program-dependencies.sh         # ring is the only TLS library of the program
cd web && npm ci && npm run check && npm run lint && npm test
docker build -t tokenveil .              # everything, in a container
```

The tests that need the detection models are marked `ignored`. Fetch the models once, then:

```sh
tools/models/fetch.sh models
TV_MODELS=$PWD/models cargo test -p tv-engine --release -- --ignored
```

The same checks run on every pull request. A pull request that adds a dependency must keep `cargo deny check` green: the licence has to be on the list in `deny.toml`.

## Add a detection rule

Rules are declarative, in `crates/tv-engine/src/rules/`, one file per family. Each one holds a pattern, an optional check, and its own examples.

1. Pick the family (`credentials.rs`, `finance.rs`, `identity.rs`, `contact.rs`, `network.rs`...) and add a `Rule`.
2. Fill `finds`: texts with the exact value the rule must find. Fill `ignores`: look-alikes in which it must find nothing (an identifier, a version, a hash). Both are required, and `cargo test -p tv-engine` runs them.
3. Write values as made-up shapes, never real ones. `{w20}` stands for 20 generated letters and digits (see `crates/tv-engine/src/samples.rs`), so that the source holds no literal secret.
4. Measure. The corpus in `tools/corpus/` holds synthetic cases, sensitive values (`S(...)`) next to harmless text that must survive (`K(...)`). Add yours to a template in `tools/corpus/tune.py`, then:

   ```sh
   cargo build --release -p tv-engine --example detect
   python3 tools/corpus/gate.py --detect target/release/examples/detect --models models
   ```

   The gate fails when a count goes over its ceiling in `tools/corpus/thresholds.json`. A better engine lowers a ceiling. A ceiling is never raised to make a run pass. The `heldout` split is for measuring only: do not read its failures to write a rule.
5. How the engine decides, and the figures with their limits: [docs/detection.md](docs/detection.md).

## Add an interface language

Copy `web/src/lib/i18n/en.ts` to a new file, translate it (`fr.ts` is the master, the compiler refuses a missing or an unknown sentence), and add one line to `web/src/lib/i18n/languages.ts`. Nothing else. Details: [docs/web.md](docs/web.md).

## Pull requests

- One subject per pull request, with a title in the form `feat(engine): ...`, `fix(web): ...`, `docs: ...`.
- Tests with the change. A bug fix starts with a test that fails.
- Text of the project (code, comments, documentation, interface sources) is in English, short and plain.
- By contributing you agree that your work is under the [Apache License 2.0](LICENSE).

## Notices

Dependencies and models carry their own licences: [NOTICE](NOTICE), [tools/models/THIRD_PARTY.md](tools/models/THIRD_PARTY.md). `THIRD_PARTY_LICENSES.txt`, the texts of the Rust libraries, of the web packages and fonts, and of ONNX Runtime, is written at build time (`about.toml`, `about.hbs`, `cargo about`) and shipped in the image and in the release archives. A new model or word list goes in `NOTICE` with its licence.
