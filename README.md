<!-- Drawings come from tools/readme/build.py, captures (shot-*.webp) from web/scripts/captures.mjs on a demo instance -->

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/hero-en-dark-small.svg">
  <source media="(max-width: 600px)" srcset="docs/images/hero-en-light-small.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-en-dark.svg">
  <img src="docs/images/hero-en-light.svg" width="100%" alt="TokenVeil. Write normally. You write: Claire Morel (claire.morel@vauban.example) cannot log in to 10.24.8.31 since her password became Tulipe!47. The AI receives PERSON_1, EMAIL_ADDRESS_1, IP_INTERNAL_1 and PASSWORD_1 instead.">
</picture>

<p align="center">
  <a href="#install"><b>Install</b></a> &nbsp;·&nbsp;
  <a href="#claude-code-and-codex"><b>Claude Code and Codex</b></a> &nbsp;·&nbsp;
  <a href="#for-a-whole-company"><b>Companies</b></a> &nbsp;·&nbsp;
  <a href="#how-much-gets-through"><b>Measured leaks</b></a> &nbsp;·&nbsp;
  <a href="docs/"><b>Documentation</b></a> &nbsp;·&nbsp;
  <a href="README.fr.md"><b>Français</b></a>
</p>

TokenVeil sits between your team and the AI. It finds names, secrets and account numbers in what people send, swaps each one for a token, and puts the real values back in the answer. You host it. The detection runs on your machine, without a graphics card and without calling anyone.

## Install

You need Docker and 2 GB of free memory at least, 3 GB recommended: the detection models take about 1.2 GB once loaded, and each large text being analysed adds a few hundred megabytes. Large analyses take turns, see `heavy_analyses` in [Configuration](docs/configuration.md).

```sh
curl -fsSLO https://raw.githubusercontent.com/Joopinhontas/tokenveil-oss/master/docker-compose.yml
docker compose up -d
docker compose logs tokenveil      # shows your setup code
```

Open `http://localhost:8500` and enter the code. Five steps follow: your account, your AI provider, how employees sign in, the tools the AI may use, and a final check that shows the detection working. There is no file to edit.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-chat-en-dark.webp">
  <img src="docs/images/shot-chat-en-light.webp" width="100%" alt="The chat, with demo data: every value the AI never sees is marked in the conversation.">
</picture>

## How it works

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/flow-en-dark-small.svg">
  <source media="(max-width: 600px)" srcset="docs/images/flow-en-light-small.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/flow-en-dark.svg">
  <img src="docs/images/flow-en-light.svg" width="100%" alt="Your team sends Claire Morel to TokenVeil, inside your network. TokenVeil sends PERSON_1 to the AI provider, outside. The answer takes the same path back.">
</picture>

The same value always gets the same token within a conversation, so the AI can still follow who did what. One click shows you exactly what it received.

| You write | The AI receives |
|---|---|
| `Claire Morel, 14 rue des Acacias, 1050 Ixelles` | `<PERSON_1>, <LOCATION_1>, <LOCATION_2>` |
| `IBAN BE71 0961 2345 6769` | `IBAN <IBAN_CODE_1>` |
| `call +44 20 7946 0958 or 0470 12 34 56` | `call <PHONE_NUMBER_1> or <PHONE_NUMBER_2>` |
| `SSN 536-90-4399, born on 20/11/2001` | `SSN <NATIONAL_ID_1>, born on <DATE_OF_BIRTH_1>` |
| `Server 10.24.8.31, password: Tulipe!47` | `Server <IP_INTERNAL_1>, password: <PASSWORD_1>` |

Rules and checksums handle numbers and keys. Three small language models find names, companies and places. Formats from French-speaking and English-speaking countries are covered first, and [the list by country](docs/detection-countries.md) says what each one needs. Project names, code words or anything else of your own go in **Protected terms**.

## Claude Code and Codex

Both keep working as before. Their traffic goes through TokenVeil, including the files they read and the output of the commands they run.

```sh
curl -fsSL https://tokenveil.example.com/connect/claude-code.sh | sh
curl -fsSL https://tokenveil.example.com/connect/codex.sh | sh
```

Your own server gives these commands, with nothing to install, and one for Windows. `disconnect` instead of `connect` puts your settings back as they were. For yourself, without a server, run `tokenveil gateway`, then `tokenveil setup claude-code`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-claude-code-en-dark.webp">
  <img src="docs/images/shot-claude-code-en-light.webp" width="100%" alt="The Claude Code and Codex page: one command sends the tool through TokenVeil.">
</picture>

A secret comes back on your screen, never inside a command the AI wants to run. Otherwise a booby-trapped web page could ask the AI to send `<PASSWORD_1>` somewhere, and TokenVeil would fill in the password.

## For a whole company

<table>
<tr>
<td width="50%" valign="top">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-contract-en-dark.webp">
  <img src="docs/images/shot-contract-en-light.webp" width="100%" alt="Administration page of the company contract, with demo data.">
</picture>

**One contract, everyone covered.** Connect your company's AI contract once. Employees sign in and write. The provider key never reaches a workstation.

</td>
<td width="50%" valign="top">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-usage-en-dark.webp">
  <img src="docs/images/shot-usage-en-light.webp" width="100%" alt="Usage page, per person, with demo data.">
</picture>

**Usage without spying.** Tokens per person, model and connection, with CSV export. The content of messages is not shown to administrators.

</td>
</tr>
</table>

- **Sign-in:** local accounts, LDAP or Active Directory, and single sign-on with OpenID Connect (Entra ID, Google, Okta, Keycloak).
- **Personal AI accounts** are off until an administrator allows them, provider by provider.
- **Storage:** conversations and real values are encrypted on your disk. One container, one volume, one command to back up.
- **Closed networks:** with a model running inside, nothing needs the Internet.

| Provider | How it connects |
|---|---|
| Anthropic, OpenAI, Mistral, Gemini (paid) | Organisation key |
| Azure OpenAI | Entra ID application or resource key |
| Amazon Bedrock | IAM key, STS role or Bedrock key |
| Google Vertex AI | Service account |
| GitHub Copilot Business, Enterprise | GitHub App of your organisation |
| Ollama, vLLM, LM Studio | Address of your server |

[What each provider's terms allow](docs/company-contracts.md), with sources.

## When in doubt, it blocks

If the detection fails, the database is locked or a file cannot be read, the message does not leave. You get an error that says why. No code path sends the original text as a fallback.

TokenVeil has no telemetry and loads nothing from a third party.

## How much gets through

Some sensitive values will get past any detector, this one included. So we measure it, on texts the authors of the rules had never seen.

205 texts with 941 sensitive values, written by someone who did not write the rules, and never read by anybody while the engine was tuned:

| Blind test | Values that got through whole | Ordinary text masked by mistake |
|---|---|---|
| Everyday office texts (mails, contracts, minutes) | 3.8 % (9 of 236) | 8.4 % |
| Difficult cases (dictated speech, logs, tickets) | 5.8 % (26 of 449) | 2.4 % |
| What a coding agent sends (terminal, configuration, `git log`) | 9.4 % (24 of 256) | 4.9 % |

**Against other open-source detectors**, on the same texts, each with its default settings, in a container without network:

| Tool | Values that got through whole | Ordinary text masked by mistake |
|---|---|---|
| **TokenVeil** | **6.3 %** | 5.2 % |
| pii-roundtrip | 14.7 % | 26.0 % |
| PrivAiTe | 29.6 % | 10.9 % |
| Presidio, language detected per text | 33.3 % | 30.0 % |
| PII Guard | 34.1 % | 3.6 % |
| Presidio in English (the LiteLLM default) | 44.0 % | 23.9 % |
| maskwire (rules only, no names) | 90.3 % | 0 % |

Read this table for what it is: our test, on our ground. The texts cover what TokenVeil was built for (French formats, logs, coding agents), and the engine was tuned on another half of the same set. [The texts, the judge and the container of each tool are in `bench/`](bench/): run them and tell us where we are wrong.

[The method and the other tests](docs/detection.md).

**What it does not do**

- It hides values, not meaning. "The only dentist in our village" still points to someone.
- It reads French and English best. Other languages get formats and names, with more misses.
- Images cannot be searched. They are blocked in the gateway and greyed out in masked copies of documents.
- It is not an anonymisation in the legal sense of the GDPR: you keep the key, so the data remain personal data.

For a text that matters, read the preview before you send it.

## Projects

*In development.* Shared instructions and files, conversations with several people, code execution, web search and connectors, with the same veil on everything that leaves.

## Documentation

| To | Read |
|---|---|
| Set up HTTPS, LDAP, single sign-on or a closed network | [Installation](docs/install.md) |
| Back up, upgrade, diagnose | [Operations](docs/operations.md) |
| Set everything from files or the environment | [Configuration](docs/configuration.md) |
| Let the AI search the web and run code, and know the risks | [Tools](docs/tools.md) |
| Let the AI read and act in other services, with the account of each person | [Connectors](docs/connectors.md) |
| Let each person keep a memory from one conversation to the next | [Memory](docs/memory.md) |
| Protect the names of your customers, projects and employees | [Protected terms](docs/protected-terms.md) |
| Stop developers from going around the gateway | [Lockdown](docs/lockdown.md) |
| Understand the guarantees and the code | [Architecture and contracts](docs/CONTRACTS.md) |

Built in Rust and Svelte, shipped as one program. To build it yourself: `cargo build --release`, then `tools/models/fetch.sh models`.

## Licence

[Apache 2.0](LICENSE). No paid edition, no seat limit.

The models are [openmasq ner-multilingual](https://huggingface.co/openmasq/ner-multilingual) (Apache-2.0), [eu-pii-anonimization-multilang-v3](https://huggingface.co/bardsai/eu-pii-anonimization-multilang-v3) by bards.ai (Apache-2.0) and [rampart](https://huggingface.co/nationaldesignstudio/rampart) by National Design Studio ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). TokenVeil is not affiliated with any AI provider named here.
