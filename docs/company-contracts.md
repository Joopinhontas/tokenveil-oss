# Company contracts and personal accounts

Which official interface lets TokenVeil, a server application hosted by the customer, serve employees of that customer? This page answers for each provider, first for the company's own contract, then for an employee's personal account.

Everything below was read on 2026-12-18 in the provider's own documentation or terms. "Effective" or "published" is the date the provider prints on the page; when a page shows none, only the reading date applies. This is an engineering reading, not legal advice: a signed order form or an enterprise agreement takes precedence over public terms.

## Summary

| Provider | Company contract | Credential TokenVeil uses |
|---|---|---|
| Anthropic | Yes | Organisation API key |
| OpenAI | Yes | Project service account key |
| Azure OpenAI | Yes | Entra ID application, or resource key |
| Amazon Bedrock | Yes | IAM access key, role assumed through STS, or Bedrock API key |
| Google Vertex AI | Yes | Service account |
| Gemini API | Yes, paid tier | Auth key bound to a service account |
| Mistral | Yes | Workspace API key |
| GitHub Copilot Business or Enterprise | Yes, since December 2026. Our client is checked only against a mock and public documentation | GitHub App installed on the organisation, through the Copilot runtime |
| GitHub Models | **No**, the service was closed on 2026-07-30 | None |
| GitLab Duo | **No** | None |
| Self-hosted models (Ollama, vLLM, LM Studio) | Yes | Optional key of the server |

| Personal account | In the TokenVeil web chat | In the provider's own client, through the gateway |
|---|---|---|
| Personal API key, any provider | Allowed | Allowed |
| Claude Free, Pro, Max, Ultra login | **Forbidden** | Documented by Anthropic for Claude Code, pass-through only |
| ChatGPT login | **Forbidden** for a server run by the employer | Documented by OpenAI for Codex, pass-through only; personal plans unclear |
| GitHub Copilot seat of the employee | Possible through a GitHub OAuth sign-in, not built | Not studied |

## GitHub Copilot Business and Enterprise

There is an official route, and it is recent.

**Organisation credential.** A GitHub App installed on the organisation makes Copilot requests with its own installation token. "No signed-in user is required." "Usage is attributed and billed to the organization where the app is installed."

- Available: public preview in October 2026, general availability [published 2026-12-03](https://blog.github.com/changelog/2026-12-03-github-copilot-server-to-server-authentication-is-now-generally-available/). The [administration page](https://docs.github.com/en/copilot/how-tos/administer-copilot/manage-for-organization/manage-app-copilot-access) still carries the preview label.
- Credential: the GitHub App's id and private key, plus the installation id. The App needs the organisation permission **Copilot Requests**, read-only. TokenVeil signs a short JWT and exchanges it for a token restricted to `organization_copilot_requests`, valid one hour ([guide](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/server-to-server-tokens)).
- Who can create it: an organisation owner installs or approves the App. Personal and enterprise-level installations do not work, only an installation on an organisation.
- Billing: the organisation's AI credits. Its model policies and budgets apply. No budget can be set for a single App, so the spending limit is the organisation's, and it blocks only if "Stop usage when budget limit is reached" is on. Usage appears under `app_client_id` in the CSV report.
- Interface: GitHub documents no plain HTTP inference endpoint. The supported path is the Copilot SDK (general availability 2026-06-02), which drives the Copilot runtime, a program of its own, over JSON-RPC. The runtime's licence allows redistributing it unmodified inside a larger product ([LICENSE](https://github.com/github/copilot-cli/blob/main/LICENSE.md)). Calling `api.githubcopilot.com` the way editors do is a private interface and is excluded.

**Not checked against GitHub's software.** TokenVeil's Copilot client was written from GitHub's public documentation and the public source of its SDK, and it is tested only against our own mock of the runtime. It has never exchanged a message with GitHub's runtime or service. Until an administrator has run the connection test with a real GitHub App, treat this connection as unproven.

**Open point: seats.** GitHub's [licence page](https://docs.github.com/en/billing/concepts/product-billing/github-copilot-licenses) says "Copilot licenses are required for each user who uses Copilot". The server-to-server pages require no seat and no signed-in user, but do not say whether the employees behind the App need one. We found no text that settles it. A customer should get a written answer from GitHub before opening this connection to employees without a seat. Purchases made through Microsoft follow the [Microsoft Product Terms](https://www.microsoft.com/licensing/terms) instead.

**Alternative with one identity per employee.** Each employee signs in to a company-approved GitHub App or OAuth App, and their own seat is used. GitHub recommends this for multi-user applications, and "Copilot usage is billed to each user's subscription" ([guide](https://docs.github.com/en/copilot/how-tos/copilot-sdk/set-up-copilot-sdk/github-oauth)). It is the right fallback if GitHub answers that seats are needed. It needs a GitHub sign-in in the server and is not built.

**Excluded:** one person's token or seat used for everybody.

## GitHub Models

[Closed on 2026-07-30](https://blog.github.com/changelog/2026-07-30-github-models-is-now-retired/) for all customers: playground, catalogue, inference API and bring-your-own-key. GitHub points to Microsoft Foundry or GitHub Copilot.

## GitLab Duo

"GitLab Copilot" does not exist: the GitLab product is GitLab Duo. It has no interface that would let TokenVeil serve a chat.

- The [chat API](https://docs.gitlab.com/api/chat/) says "On GitLab.com, this API is for internal use only" and "You must be a GitLab team member". On a self-managed server it sits behind a feature flag described as internal-only.
- The [Flows API](https://docs.gitlab.com/api/duo_agent_platform_flows/) is official (general availability in GitLab 19.5) but starts development tasks in a GitLab project, on behalf of the token's user. It is not a model endpoint.
- The [Duo AI terms](https://handbook.gitlab.com/handbook/legal/ai-functionality-terms/) (version of 2025-11-13) cover Duo's own features and grant no model access to other applications.

**Closest official route:** connect the model provider directly (Anthropic, Vertex, Bedrock, Azure and others).

## Anthropic

- Credential: an API key of the organisation's Claude Console workspace, created by a Console member with that right, ideally attached to a service account. [Workload identity federation](https://platform.claude.com/docs/en/manage-claude/workload-identity-federation) replaces the key with short-lived tokens when the customer runs an OpenID Connect issuer; TokenVeil does not use it yet.
- Billing: per token, to the organisation that owns the key.
- Allowed: keys "for use by the customer's own authorized users", "provided the resulting usage is billed to the key owner" ([legal page](https://code.claude.com/docs/en/legal-and-compliance)).
- Forbidden: reselling the service or using it to build a competing one ([Commercial Terms](https://www.anthropic.com/legal/commercial-terms), effective 2025-06-17, D.4). A Claude Team or Enterprise seat is not an API credential: the same legal page reserves account logins to Anthropic's own applications.

## OpenAI

- Credential: a key of a project [service account](https://help.openai.com/en/articles/9186755-managing-projects-in-the-api-platform), which "provides system access rather than representing an individual user". Organisation and project owners create it. Federation exists as well and is not used yet.
- Billing: per token, to the API organisation. A ChatGPT Business or Enterprise workspace does not pay for API calls.
- Allowed: integrating the API in "Customer Applications" and making them "available to End Users" ([Services Agreement](https://openai.com/policies/services-agreement/), effective 2026-01-01, 2.2).
- Forbidden: sharing individual logins between users, reselling or leasing access to the account (3.1).

## Azure OpenAI (Microsoft Foundry)

- Credential: an Entra ID application (tenant id, client id, client secret) holding the role Cognitive Services OpenAI User on the resource, exchanged for a token of about one hour with scope `https://ai.azure.com/.default` ([Entra ID guide](https://learn.microsoft.com/en-us/azure/ai-foundry/openai/how-to/managed-identity)). The resource key also works. The application is created by an Entra administrator, the role is given by an owner of the resource.
- Billing: the Azure subscription of the resource.
- Terms: Microsoft Product Terms and the customer's agreement. The model is the customer's own deployment.

## Amazon Bedrock

- Credential, in order of preference: a role assumed through [STS](https://docs.aws.amazon.com/STS/latest/APIReference/API_AssumeRole.html) with temporary credentials, an IAM access key limited to the Bedrock invoke actions, or a [Bedrock API key](https://docs.aws.amazon.com/bedrock/latest/userguide/api-keys.html). AWS recommends long-term Bedrock keys "only for exploration". All are created by an IAM administrator of the account.
- Billing: the AWS account.
- Terms: the AWS agreement, plus the end-user terms of each model's publisher.

## Google Vertex AI

- Credential: a service account with the role `roles/aiplatform.user`, created by a project IAM administrator. TokenVeil signs a JWT and exchanges it for a token of one hour.
- Billing: the Google Cloud project. Partner models such as Claude must first be enabled in Model Garden, where their terms are accepted.

## Gemini API

- Credential: an API key from Google AI Studio. Since 2026-05-28 new keys are "auth keys", bound to a service account; unrestricted older keys are rejected ([key guide](https://ai.google.dev/gemini-api/docs/api-key)).
- Billing: the Google Cloud project of the key.
- Terms ([effective 2026-03-23](https://ai.google.dev/gemini-api/terms)): on the unpaid tier Google uses the content to improve its products, except in the European Economic Area, Switzerland and the United Kingdom, where the paid data terms always apply. Applications offered to users in those regions must use the paid services. **A company must use a billed project.**

## Mistral

- Credential: an API key of the company's workspace, created by a workspace administrator.
- Billing: the workspace.
- Terms ([effective 2026-09-25](https://legal.mistral.ai/terms/commercial-terms-of-service)): use by the customer's end users is licensed (2.1). Forbidden: to "buy, sell, or transfer API keys" to a third party (2.2 h), or to give third parties access without authorisation (2.2 i). Employees are end users, not third parties.

## Personal accounts

### Personal API keys

Allowed for every provider: the employee uses their own developer account and pays for it. Two limits follow from the terms. The key serves its owner only: Anthropic's [Consumer Terms](https://www.anthropic.com/legal/consumer-terms) (effective 2025-10-08) forbid sharing an API key, and OpenAI forbids sharing credentials between users. And with a personal key the data is covered by the employee's contract, not the company's: this is for the administrator to accept when turning the option on. A personal Gemini key must come from a billed project too, for the regional reason given above.

### Claude Free, Pro, Max and Ultra

**In a third-party web chat: forbidden.** "Anthropic does not permit third-party developers to offer Claude.ai login into their own applications, or to route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users. Moreover, developers may not collect, store, or intermediate Claude.ai credentials or session tokens" ([legal page](https://code.claude.com/docs/en/legal-and-compliance)). TokenVeil does not offer it.

**In Claude Code, signed in with its native login, through a gateway: documented.** Anthropic's [gateway page](https://code.claude.com/docs/en/llm-gateway) describes exactly this case: when only `ANTHROPIC_BASE_URL` is set, "requests still route through the gateway, but a saved claude.ai login remains the active credential, so its usage limits and billing apply", and such gateways "must forward `Authorization`" and the OAuth capability in `anthropic-beta`. The legal page adds that nothing prevents "an end user from signing in to the unmodified Claude Code binary with their own Claude subscription".

What stays unclear: the word "intermediate" in the first quotation could be read against a commercial gateway. Our reading is that forwarding a header in transit, for the person who signed in, in a setup Anthropic documents, is allowed, while storing, reusing or replaying the token is not. A written confirmation from Anthropic is advisable before selling this as a feature.

### ChatGPT plans

**In a third-party web chat: forbidden for TokenVeil as it is deployed.** Since the autumn of 2026 "Sign in with ChatGPT" lets some applications use a person's plan, so this is no longer a blanket ban. But its [terms](https://openai.com/policies/sign-in-with-chatgpt-terms/) (effective 2026-11-04) require that requests "originate from the user's local runtime or a remote runtime only that user controls" (3.1), and that stored tokens be "local and under the user's control, not in a remote or managed environment" (1). A server run by the employer fails both. The documentation also limits self-service to "open-source and locally hosted apps" and sends paid or remotely hosted applications to an [interest form](https://developers.openai.com/siwc/token-sharing-open-source). Only a partnership with OpenAI would change the answer.

**In Codex, signed in with ChatGPT, through a gateway: documented.** [OpenAI's gateway page](https://learn.chatgpt.com/docs/enterprise/connect-to-a-gateway) sets the conditions: send requests only to `https://chatgpt.com/backend-api/codex`, forward the person's `Authorization` and `ChatGPT-Account-ID` unchanged, use another header for the gateway's own key, and redact credentials from logs. ChatGPT sign-in must not be used with another provider's models or with a project key.

What stays unclear: the page is written for organisations and their managed workspaces. It neither allows nor forbids personal Plus or Pro plans.

### Rules for the gateway

1. Forward the subscription credential of the request, to its own provider only, for that request only.
2. Never store it, log it, refresh it, or use it for another user or for the web chat.
3. If the administrator has turned personal accounts off, refuse the request before anything leaves.
4. Never replace it silently with the company credential, or the reverse.

## What the code does with this

`tv-providers` takes the same credential type for a company connection and for a personal API key. It has no type for a Claude or ChatGPT subscription login, so the web chat cannot use one by mistake. The pass-through for Claude Code and Codex belongs to the gateway.

## To confirm in writing

| Question | To |
|---|---|
| Do employees served through an organisation's GitHub App need a Copilot seat? | GitHub |
| May a commercial, self-hosted gateway forward a Claude subscription login in transit? | Anthropic |
| May personal Plus and Pro plans be used with Codex through a company gateway? | OpenAI |
