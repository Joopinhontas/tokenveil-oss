# The web application

The source is in `web/` (Svelte 5, TypeScript, Vite). It is compiled to static files, and the server embeds them in its binary: nothing else has to be served or installed. The look and the words follow [the design reference](design.md).

## Build

`docker build .` does everything: one stage compiles the application with a pinned Node, the next one embeds the result.

| Wanted | Command |
|---|---|
| Image | `docker build -t tokenveil .` |
| Image with the labelled demonstration at `#/demo` | `docker build --build-arg VITE_DEMO=1 -t tokenveil:demo .` |
| Only the static files, in `web/dist` | `docker build --target web --output web/dist .` |
| Checks of the application | `docker build --target check-web .` |

Without Docker, with Node 20.19 or later:

```sh
cd web && npm ci && npm run build      # writes web/dist
cd .. && cargo build -p tokenveil      # embeds web/dist
```

`cargo build` takes another directory from `TOKENVEIL_WEB_DIST`. Without any, the server has its API and a page that says so.

## Develop

```sh
cd web && TOKENVEIL_BACKEND=http://127.0.0.1:8500 npm run dev
```

The page reloads by itself and its requests go to that server. `npm run check`, `npm run lint` and `npm test` must pass. `npm run size` refuses more than 150 KB of compressed JavaScript at first paint.

### End-to-end tests

They drive a browser against the real server, whose AI is a pretend one: no account, no network, fictitious data only. With a new data folder, from `web/`:

```sh
VITE_DEMO=1 npm run build
node demo/provider.mjs 18605 &                                   # the pretend AI
node demo/connector.mjs 18610 &                                  # two pretend services, also on 18611
../tools/python/fetch.sh /tmp/python                             # the Python of the browsers
TOKENVEIL_PYTHON_DIR=/tmp/python \
TOKENVEIL_DATA_DIR=$(mktemp -d) TOKENVEIL_LISTEN=127.0.0.1:8500 cargo run -p tokenveil serve
export SEED_USER=camille SEED_PASSWORD='a long fictitious sentence'
SETUP_CODE=... node demo/seed.mjs http://127.0.0.1:8500          # the code printed by the server
npm run e2e
```

`together.spec.ts` opens two accounts at the same time, each with its own browser, in one conversation.

`tools.spec.ts` runs real programs, hostile ones included, and searches through the pretend AI, which also plays SearXNG. Give its address in `E2E_AI` when it is not `http://127.0.0.1:18605`.

`memory.spec.ts` gives a memory to several accounts, and pastes a trapped text. The server accepts a limited number of sign-ins from one address: sign a colleague in with `enter()` of `support.ts`, which gives each an address of their own, as a reverse proxy does. The pretend AI plays the summary: it picks the sentences that begin with "Je préfère" or "On a décidé".

`connectors.spec.ts` adds two pretend services, signs two people in there, and reads a trapped document. Give the address of the first one in `E2E_CONNECTOR` when it is not `http://localhost:18610`. `localhost` and not `127.0.0.1`: the sign-in then really comes back from another site.

`files.spec.ts` masks the Office files of `crates/tv-docs/tests/files/office`, downloads the copies, looks for every name in them and gives them back.

`chat-files.spec.ts` joins a Word file and a PDF of the same folder to a message, checks what the page shows before sending, and asks the pretend AI what it received: no name of `manifest.json` may be there. Give its address in `E2E_AI` when it is not `http://127.0.0.1:18605`.

`E2E_FIREFOX=1 npm run e2e -- --project=firefox` runs all but the phone in Firefox, after `npx playwright install firefox`. It drops what is sent while its last page closes, so say such things with `sendLast()` of `client.ts`.

They cover the accessibility of every page (axe, light and dark) and the phone. `node scripts/captures.mjs http://127.0.0.1:8500 /tmp/captures` takes a picture of every screen.

## Add a language

1. Copy `web/src/lib/i18n/en.ts` to a new file, for example `de.ts`, and translate it. `fr.ts` is the master: the compiler refuses a missing or an unknown sentence.
2. Add one line to `web/src/lib/i18n/languages.ts`: its name, its locale for dates and numbers, and its quotation marks.
3. Give the AI the name of the language in `system_prompt` of `crates/tv-server/src/chat.rs`: today it knows English and French only, and answers any other language in French.

Nothing else: the choice in the settings, the dates and the numbers follow that list. A page opens in the first language of the browser that the list has, then in the one the person chose. A component never holds a sentence of its own, and a test checks it.
