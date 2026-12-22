# What Claude Code and Codex really send

Recorded with the real clients, Claude Code 2.1.351 and Codex 0.142.0 on Linux, in a container without network, against `clients/e2e/mock`. Anything not seen there is marked as taken from the documentation. `clients/e2e/run.sh --direct` records the same sessions again, without a gateway.

## Claude Code

`ANTHROPIC_BASE_URL` may contain a path prefix: it is kept, and every request below goes under it.

| Request | When |
|---|---|
| `HEAD /api/hello` | once per start, no credential |
| `POST /v1/messages?beta=true` | every model call, always streamed (SSE) |
| `POST /v1/messages/count_tokens` | documented, not seen in these sessions |
| `GET /v1/models` | only with `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1` (documented) |

- **Conversation:** header `X-Claude-Code-Session-Id`, stable across `--resume` and compaction. Subagents share it and add `X-Claude-Code-Agent-Id`. `metadata.user_id` is a JSON string that contains the same session id.
- **Headers to forward:** `anthropic-version`, `anthropic-beta` (open list, changes with each release), `x-app`, `X-Stainless-*`.
- **Bodies:** plain JSON, 50 to 70 kB for the first message. `Accept-Encoding: gzip, deflate, br, zstd`, so the provider may compress its reply.
- **Places that carry user content:** `system[]` text, `messages[]` with roles `user`, `assistant` and also `system`, `tool_use.input`, `tool_result.content` (a string or blocks), `tool_reference` blocks, tool descriptions from MCP servers. The `# Environment` message holds the working directory, and the git context holds the branch, the user name and recent commit subjects.
- **Cache marks:** a message marked with `cache_control` is a list of one block. Once the mark moves on, the same message is sent as a plain string.
- **First system block:** `x-anthropic-billing-header: ...` must stay exact.
- **Thinking blocks** come back with a signature. The mock refuses a modified one with a 400, like the real API.
- **Deferred tools:** MCP tools are announced by name, then loaded by a `ToolSearch` call whose result is a `tool_reference`.
- **Compaction** (`/compact` and automatic) is an ordinary `/v1/messages` call that ends with a request for a `<summary>`. The next request starts from that summary.

### Outside the base URL

| Host | Path | Content |
|---|---|---|
| `api.anthropic.com` | `/api/event_logging/v2/batch` | usage events, over 200 kB per session |
| `api.anthropic.com` | `/api/eval/...`, `/api/claude_cli/bootstrap`, `/api/claude_code_penguin_mode`, `/api/oauth/profile`, `/api/directory/server-urls`, `/mcp-registry/...` | feature flags, account settings, MCP directory |
| `raw.githubusercontent.com` | `CHANGELOG.md` | interactive start |

None of the 26 planted values was found there. If a personal claude.ai login is still on the machine, **its token is sent to these addresses even when a gateway key is configured**. **The output of `apiKeyHelper` can go there too**: 2.1.285 sends it as `x-api-key` to `/api/claude_cli/bootstrap` when a conversation is resumed. 2.1.133, 2.1.220, 2.1.341 and 2.1.353 did not in the same sessions. `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` removed every direct call in all five versions, so the setup sets it whenever the key comes from the helper. `DISABLE_TELEMETRY=1` removes the event and flag requests; the others need the network rules of [lockdown](../docs/lockdown.md).

Not exercised, from the documentation: `/feedback` uploads the conversation as it is on disk, with real values. `DISABLE_FEEDBACK_COMMAND=1` removes it.

## Codex

| Configuration | Transport |
|---|---|
| custom `model_providers` entry | `POST <base_url>/responses`, SSE, full history each time |
| built-in provider with `openai_base_url` | WebSocket on `GET <base_url>/responses`, one message per call |
| provider with `auth.command`, or ChatGPT login | also `GET <base_url>/models?client_version=...`, three attempts. Expects `{"models": [...]}`; an OpenAI style list is logged as an error and ignored |

- **Conversation:** headers `session-id` and `thread-id`, body `prompt_cache_key`. A subagent shares the `session-id` of its parent, has its own `thread-id`, and adds `x-openai-subagent` and `x-codex-parent-thread-id`.
- **WebSocket:** the first message is a warm-up with `"generate": false`. Later ones hold only the new items plus `previous_response_id`. The upgrade offers `permessage-deflate`. Prefer the custom provider: plain SSE, nothing hidden in connection state.
- **Places that carry user content:** `instructions`, `input[]` messages (roles `developer` and `user`, with `AGENTS.md` and `<environment_context>`), `function_call.arguments` (JSON inside a string), `custom_tool_call.input` (a raw patch), both `*_output` items, `tool_search_output.tools`, `reasoning.summary`, and `x-codex-turn-metadata`, which exists **as a header and in the body**.
- **Compaction:** custom provider: an ordinary call with a summary prompt. Built-in provider: the input ends with `{"type": "compaction_trigger"}`, the reply must be exactly one `{"type": "compaction", "encrypted_content": ...}` item, sent back as is afterwards.
- **From 0.163** (seen up to 0.179.0): the tools are in a first `additional_tools` item of `input`, subagents are `collaboration.spawn_agent`, and their task arrives in an `agent_message` item whose `encrypted_content` holds whatever the model wrote, in clear if the provider did not encrypt it. The gateway sends it back as the provider wrote it, or refuses it.
- **Tools:** `exec_command` and MCP tools use JSON arguments, `apply_patch` is a freeform tool, subagents are `multi_agent_v1.spawn_agent` and `wait_agent`, deferred tools use `tool_search_call`. `web_search` runs at the provider, with the query the model wrote.

### Outside the base URL

| Host | Content |
|---|---|
| `ab.chatgpt.com/otlp/v1/metrics` | metrics, about 150 kB. Stopped by `analytics.enabled = false` |
| `chatgpt.com/backend-api/plugins/...`, `/ps/plugins/...`, `/ps/mcp` | plugin catalogue. With a leftover ChatGPT login its token is sent |
| `chatgpt.com/backend-api/codex/analytics-events` | usage events, with a ChatGPT login |
| `api.github.com`, `github.com`, `raw.githubusercontent.com` | plugin list, update check, announcements |

None of the planted values was found there.

## Which credential is sent

`K` is the employee's TokenVeil key. All cases run with the real clients.

| Claude Code configuration | Leftover on the machine | Sent to the base URL |
|---|---|---|
| `apiKeyHelper` prints `K` | none, or a claude.ai login | `Authorization: Bearer K` and `x-api-key: K` |
| `apiKeyHelper` prints `K` | `ANTHROPIC_AUTH_TOKEN` in the shell | **the personal token**, and `x-api-key: K` |
| `apiKeyHelper` prints `K` | `ANTHROPIC_API_KEY` in the shell | `Authorization: Bearer K`, and **the personal key** in `x-api-key` |
| same, and both variables set to `""` in the settings `env` | all of them | `K` only |
| `ANTHROPIC_AUTH_TOKEN=K` in the settings `env` | `ANTHROPIC_API_KEY` in the shell | `K`, and **the personal key** in `x-api-key` |
| `customHeadersHelper` adds `X-TokenVeil-Key: K` (2.1.341 or later, ignored before) | personal API key | `x-api-key` personal, plus the header |
| `customHeadersHelper` adds `X-TokenVeil-Key: K` | claude.ai login | `Authorization` personal, plus the header |

| Codex provider | Leftover on the machine | Sent to the base URL |
|---|---|---|
| `auth.command` prints `K` | ChatGPT login, API key login, `OPENAI_API_KEY`, `CODEX_API_KEY` | `Authorization: Bearer K` only |
| `requires_openai_auth = true`, `http_headers` adds `K` | ChatGPT login | personal `Authorization` and `ChatGPT-Account-ID`, plus the header |
| `requires_openai_auth = true`, `http_headers` adds `K` | API key login | personal `Authorization`, plus the header |

No login screen appears in an interactive first start when the credential comes from `apiKeyHelper` or `auth.command`.

## Who can redirect the traffic

- **Claude Code:** a repository's `.claude/settings.json` **overrides** the base URL of the user's own settings. In `claude -p` this happens without any question, and the key and the unmasked conversation go to the other address. Only managed settings prevent it.
- **Codex 0.142.0:** a project's `.codex/config.toml` cannot change the provider, even in a trusted project.
- **Both:** when the gateway is stopped, neither falls back to the provider. Codex reports it after 30 seconds, Claude Code retries for several minutes.

## How a refusal is shown

| Status | Claude Code | Codex |
|---|---|---|
| 400 | message at once | message at once, as raw JSON |
| 401 | with `apiKeyHelper`: retries for more than 90 s | tries to renew the login, the message is lost |
| 402, 403, 422 | message at once | five retries, then the message |

So a gateway should answer 400 to everything it refuses. `x-should-retry: false` has no effect on Codex.

## Tools, and where their arguments go

| | Claude Code | Codex |
|---|---|---|
| only writes files | `Edit`, `Write`, `NotebookEdit` | `apply_patch` (custom tool, raw patch) |
| runs or sends | `Bash`, `Monitor`, `WebFetch`, `Agent`, `Skill`, `Workflow`, `mcp__<server>__<tool>`, and the rest | `exec_command {cmd}`, `write_stdin {chars}`, MCP tools as `name` plus `namespace: "mcp__<server>"`, and the rest |

- An MCP server can name a tool `apply_patch`: only the `namespace` tells it apart.
- Codex also applies a patch sent as `exec_command {"cmd": "apply_patch <<'EOF' ..."}`.
