# AI providers

`tv-providers` sends anonymised conversations to an AI provider and streams the
reply. It knows nothing about users, storage or restoration of real values.

Which contracts a company may use, and what each vendor allows, is in
[company-contracts.md](company-contracts.md).

## Use

```rust
let client = Client::new(Timeouts::default())?;              // one per process
let account = Account::from_json(form)?;                     // connection form
let provider = account.connect(&client, Owner::Company)?;    // or Owner::Person
provider.verify().await?;                                    // before saving it
let stored = account.to_plaintext_json();                    // encrypt this

let request = ChatRequest::new(model, system, turns)?;
let mut stream = provider.stream_chat(request).await?;
```

- **Only safe text goes out.** Messages are `SafeText`, made from
  `tv_core::Anonymized`. The two other constructors have names that stand out in
  a review: `assume_already_anonymized` and `from_source_code`.
- **A stream ends once**, with `ChatEvent::Done { reason, usage }` or an error.
  A connection cut in the middle is an error, never a short reply.
- **Dropping the stream cancels the chat.**
- **`Usage`** has one meaning everywhere: `input` is every input token, `cached`
  is the part of it read from a cache, `output` includes hidden reasoning. It is
  `None` when a server does not count, and unknown when a chat is cancelled.
- **Errors** are `ProviderError`. `code()` is stable, for translation. Messages
  never repeat what the provider wrote, because providers quote keys and prompts
  there: only identifiers such as `invalid_value temperature` are kept.
- **Credentials** are `tv_core::Secret`, which never prints itself.
  `Account::hint()` gives what may be shown.

## The same accounts for the gateway

The gateway builds its own requests and only needs a credential:

```rust
CompanyCredential {
    connection: id,
    base_url: provider.base_url().map(str::to_owned),
    auth: provider.upstream_auth().await?,
}
```

`upstream_auth()` returns a `tv_core::UpstreamAuth`: a key with its header, a
short-lived token that is already renewed, or a `RequestSigner` for AWS
(Signature Version 4). The chat uses the very same values. Ask again for each
request: tokens and temporary keys expire. It is asynchronous because a renewal
calls the identity provider, whereas `UpstreamCredentials::resolve` is not: call
it there with `Handle::block_on`, from a blocking thread.

A self-hosted server without a key gets the bearer token `none`, which it
ignores. Copilot has no API to forward to and returns an error.

## Accounts

The JSON form has a `provider` field and the fields below.

| `provider` | Fields | Service identity |
|---|---|---|
| `claude`, `openai`, `gemini`, `mistral` | `api_key` | no |
| `azure` | `endpoint`, `deployment`, then `api_key` or `tenant_id`, `client_id`, `client_secret` | Entra application |
| `bedrock` | `aws_region`, then `api_key` or `aws_access_key`, `aws_secret_key`, and optionally `aws_role_arn`, `aws_external_id` | IAM role through STS |
| `vertex` | `project_id`, `region`, `service_account_json` | Google service account |
| `copilot` | `runtime`, `app_id`, `installation_id`, `private_key`, optional `runtime_token` | GitHub App |
| `local` | `base_url`, optional `api_key` | no |

The same `Provider` trait serves company and personal accounts. `copilot` and
`local` are refused for `Owner::Person`: they name an address, and an employee
could otherwise make the server call any machine of the internal network.

Service identities are exchanged for short-lived tokens. The `Client` keeps each
token in memory, renews it five minutes before it expires, and lets concurrent
chats wait for a single renewal. A refused token is forgotten.

There is no account type for a Claude or ChatGPT subscription login. The vendors
do not allow it in a web chat run by an employer.

## How an account is verified

| Provider | `verify()` | Cost |
|---|---|---|
| Claude, OpenAI, Gemini, Mistral, local | lists the models | none |
| Bedrock | lists the models, or sends `ping` when the account may only chat | none, or a few tokens |
| Azure, Vertex | sends `ping` with a very small output limit | a few tokens |
| Copilot | lists the models the organisation allows | none |

## Models

`list_models()` asks the provider and never invents a list. `ModelCache` adds
what a menu needs: answers are kept 30 minutes, and after a failure it returns
the last known list, or a short built-in one, with the `problem` that occurred and its `problem_code`.
The built-in names were checked on 2026-12-18. Azure lists its one deployment.

## GitHub Copilot

GitHub has no HTTP API for company use. The supported path is its Copilot
runtime, a program the administrator runs next to TokenVeil:

```sh
COPILOT_CONNECTION_TOKEN=... COPILOT_HOME=/var/lib/copilot \
  copilot-runtime --server --host 0.0.0.0 --port 4321 --session-idle-timeout 600
```

1. The organisation creates a GitHub App with the organisation permission
   "Copilot Requests: read", and installs it on itself.
2. The administrator enters the app id, the installation id, the private key,
   the address of the runtime and its connection token.

The protocol between TokenVeil and the runtime is not encrypted, so addresses
outside loopback and private networks are refused. Every chat opens a session
without tools, memory, files or telemetry, and deletes it at the end, even when
the user leaves. The runtime writes the (anonymised) session to its disk in the
meantime.

The protocol takes one message per request: earlier turns are quoted in front of
the new one as JSON lines.

## Network

- TLS is rustls with `ring`, trusting the certificates of the system.
- Redirects are never followed.
- Cloud providers are reached over HTTPS only, through `HTTPS_PROXY` if set.
- `local` ignores proxies, so that the address filter sees the real address.
- Cloud metadata services and link-local addresses are refused in every
  notation, both in the URL and after name resolution, with the same lookup that
  is used to connect.
- `Timeouts` sets four limits: connection, first byte, silence inside a reply,
  and short calls.

## Limits

- No provider was tested live: requests and replies were checked against the
  official documentation, published test vectors and local mock servers. The
  Copilot client was written from GitHub's public documentation and the public
  source of its SDK (protocol version 4). It is checked only against our mock,
  never against GitHub's software. Try each account type once before relying
  on it.
- Text only: no images, files or tools.
- Vertex serves Claude models only. Its model list comes from Google's publisher
  catalogue, which may contain models the project has not enabled.
- Bedrock does not read ambient AWS credentials (instance or container roles),
  and application inference profiles do not appear in its list. Their ARN works
  as a model name.
- Copilot works with github.com, not with GitHub Enterprise Server or a
  `ghe.com` tenant.
