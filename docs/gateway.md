# Gateway

Claude Code and Codex use the gateway as their base URL. Every sensitive value
found in a request becomes a token such as `<EMAIL_1>` before it leaves, and the
reply gets the real values back. Crate: `tv-gateway`.

```rust
let state = GatewayState::new(engine, sessions, activity, GatewayConfig::default())?
    .with_options(|| read_detection_options())      // read again for each request
    .with_accounts(keys, credentials)               // company server only
    .with_usage(|usage| save(usage));               // tokens per user, model, connection
let app: axum::Router = tv_gateway::router(state);
```

Try it against a mock provider, with a demonstration engine that knows a few
patterns only:

```sh
cargo run -p tv-gateway --example local -- --listen 127.0.0.1:8610 \
    --anthropic http://127.0.0.1:8611 --openai http://127.0.0.1:8611 --term "Some Name"
```

## Routes

| Base URL for the client | Forwarded |
|---|---|
| `/anthropic` | `POST /v1/messages`, `POST /v1/messages/count_tokens`, `GET /v1/models` |
| `/openai/v1` | `POST /responses`, `/responses/compact`, `/chat/completions`, `GET /models` |
| `/chatgpt` | `POST /responses`, `/responses/compact`, `GET /models`, for Codex signed in with a ChatGPT plan |

`GET /modes`, with a TokenVeil key, lists the accounts its owner may use:
`{"anthropic": ["company", "personal"], "openai": ["company"]}`. Any other address
is refused. The company server mounts all of this under `/gateway`, so there the
address is `GET /gateway/modes`.

## What is guaranteed

- **The whole request is analysed**: system prompt, messages, files, command
  output, tool definitions, arguments and results, JSON inside strings, unknown
  fields, long numbers, object keys. A field stays as it is only if it is on the
  list in `src/outbound.rs` *and* its value has the expected shape.
- **Doubt blocks.** Failing engine, session store, activity log or settings,
  malformed JSON, duplicate keys, unknown compression: nothing is sent.
- **Images, PDF files, audio and remote files are blocked**, because they are not
  analysed. `allow_media` forwards their binary content unchecked. Names,
  addresses and text around it are still analysed.
- **Headers and query strings** go through a short list. The rest is dropped
  (headers) or refused (query).
- **History is stable.** A text keeps the bytes it was first sent with, and what
  the model wrote goes back exactly as it wrote it. Prompt caching and signed
  reasoning keep working.
- **Replies are streamed**, event by event. Only the beginning of a possible token
  waits for its end. A client that leaves stops the provider.
- **Refusals** use status 400 and the error format of the client, with the reason
  and never the value. Codex retries other codes silently, and both clients take
  401 as a problem with their login. Only a network failure answers 502, which is
  worth a retry. Errors of the provider pass with their status and retry headers.
  The activity log keeps a stable name (`model_not_allowed`, `cannot_mask_there`…,
  `src/refusal.rs`), which the administration page translates, not the sentence.

## Where credentials are restored

A web page or a file can contain instructions that make the model write
`<API_SECRET_1>` in a command. Restoring it there would send the secret.

| Destination | `API_SECRET`, `PASSWORD`, `PRIVATE_KEY` | Other categories |
|---|---|---|
| Text shown to the user | restored | restored |
| `Edit`, `MultiEdit`, `Write`, `NotebookEdit` of Claude Code, `apply_patch` of Codex when it is a tool of its own | restored | restored |
| Any other tool, MCP tools included | token kept | restored |

A shell command with such a token is replaced by one that prints the reason and
fails. Left in place, the token would be a redirection, or would overwrite the
real credential in a file. The model sees its own command again in the next
request.

Recent versions of Codex (0.163 at the latest) have no editing tool: patches and
commands are calls inside a JavaScript program, the argument of `functions.exec`.
A program is something a machine executes, so a credential never goes back in it,
not even in the patch it holds. The whole program is replaced by one that shows the
reason in the terminal, as a command, and gives it to the model as an error. Nothing
runs and no file changes. The message says what works: leave the line out of the
patch, or copy the value with a command that reads the file. Other values go back
inside the strings of the program only, escaped for the quotes around them
(`src/program.rs`); a program that cannot be read and holds a token is refused.

The name of an editing tool is not enough. The request must define it once, with
the parameters of the real one (`file_path` and `content` for `Write`): a tool
of another client or of an MCP server that borrows the name is in the third row.

`restore_in_commands` changes the third row. `InCommands::Everything` restores
everything everywhere. `InCommands::Nothing` is the strict option: no real value
at all goes to a command, a web request or an MCP server, so a command on a path
or a name that is masked fails with the same explanation.

Content of a type the gateway does not know is treated like the third row.

## Names and protocol fields

Tool names, names of schema properties and fields, protocol values such as `mode`,
the model name and the forwarded headers cannot hold a token: the provider would
refuse it. They are analysed like the rest, and the request is refused if one of
them holds sensitive data, with the place and the category in the message.

- Detection: the engine must find the value in the name alone, with the certainty
  that makes a session remember a value. A doubtful hit is ignored.
- Values known to the session are searched too. Short values made of letters only,
  places and organisations are accepted there: `postgres` can be a password and an
  MCP server, and refusing every request of the conversation would protect nothing.

## Accounts

A single developer uses his own credential, which only goes to the official host
of its provider. On a company server each request needs a TokenVeil key:

- **Company contract**: the key takes the place of the provider key
  (`x-api-key` or bearer). Every credential of the client is dropped and the one
  of the connection is added.
- **Personal account**: the key goes in `x-tokenveil-key`, next to the user's own
  credential, which is forwarded without the key.

`UpstreamCredentials` decides, on every request. There is no fallback from one to
the other. The company credential never reaches the client: a reply that quotes it
is refused, and a 401 from the provider becomes a message to contact the
administrator.

A connection can have its own address if it speaks the format of the client over
HTTPS: Azure OpenAI v1, Claude on Azure, an OpenAI-compatible server.

## Limits

- The gateway hides what the engine finds, no more.
- Not analysed: identifiers that have the shape of an identifier (`toolu_...`, a
  UUID). A number of less than six characters is analysed only if its field names
  a code (`pin`, `cvv`, `otp`, `security_code`): the others are lines, ports and
  sizes that tools need exact. In a text, every number is analysed.
- More than 100 objects or lists inside each other, or 4 levels of JSON written
  in strings of the client metadata: refused.
- Encrypted blocks of the provider are recognised by their field and their shape
  (long base64 that is not text), not by their content.
- A value discovered late is masked from then on. Earlier messages that contained
  it already left, and are sent again unchanged.
- Names, addresses and other categories are restored in commands: an injected
  instruction can still send those.
- A credential written by an editing tool is on the disk. A later command can send
  that file without showing any token.
- Tools other than a shell receive the token as plain text. One that stores its
  arguments stores the token. So does a sub-agent that gets it in its prompt.
- After a restart, or beyond 96 MB of recent messages, the gateway no longer knows
  what the model wrote. The history is analysed again: nothing leaks, but the
  prompt cache can be lost. Signed reasoning is kept.
- Without any conversation identifier, two conversations of one user that start
  with the same message share their tokens.
- Vertex and the `bedrock-runtime` endpoint use another format and are refused. So
  are Copilot contracts: GitHub documents no HTTP interface for them. They work in
  the chat.
- A self-hosted model server needs HTTPS, unless it is on the same machine.
- The activity record does not say which account was used, for lack of a field in
  `tv-core`. The usage report does.

## Checks

```sh
cargo test -p tv-gateway
cargo test --release -p tv-gateway --test latency -- --ignored --nocapture
```

`tests/oracle.rs` hides secrets in every position of recorded requests and looks
for them, in nine encodings, in all that leaves and in the logs. `clients/e2e`
repeats the check with the real Claude Code and Codex.

Time added on this project's development server (400 KB of history, detection
excluded, shared machine): 24 to 27 ms for the first request, 8 to 10 ms for the
next ones, 23 to 28 ms with 8000 different values.
