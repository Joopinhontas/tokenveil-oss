# Connectors

A connector lets the AI read or act in another service during a conversation: the files of the company, its tickets, its notes. TokenVeil speaks to any remote server of the [Model Context Protocol](https://modelcontextprotocol.io) (MCP) over Streamable HTTP.

By default the service only gets tokens, the AI never reads what came back before it is masked, and nothing is written, sent or deleted without the person seeing it first.

## Add a service

In **Administration > Connectors**, as an administrator:

1. **Add a connector.** Pick a service of the list, or give the address of any MCP server. It stays closed.
2. **Connect my account**, when the service has accounts, then **Read the tools again**.
3. **Decide for each tool**, below.
4. **Open it** to the company.

The ready entries are the services whose own documentation gives the address of a server that they run. Any other one works by its address.

| Service | Address | Its documentation |
|---|---|---|
| Atlassian | `https://mcp.atlassian.com/v2/mcp` | [Remote MCP server](https://support.atlassian.com/atlassian-ai-gateway/docs/get-started-with-the-atlassian-remote-mcp-server/) |
| Cloudflare | `https://mcp.cloudflare.com/mcp` | [Servers for Cloudflare](https://developers.cloudflare.com/agents/model-context-protocol/cloudflare/servers-for-cloudflare/) |
| GitLab | `https://<your host>/api/v4/mcp` | [GitLab MCP server](https://docs.gitlab.com/user/model_context_protocol/mcp_server/) |
| Linear | `https://mcp.linear.app/mcp` | [MCP server](https://linear.app/docs/mcp) |
| Notion | `https://mcp.notion.com/mcp` | [Notion MCP](https://developers.notion.com/guides/mcp/get-started-with-mcp) |
| Sentry | `https://mcp.sentry.dev/mcp` | [Sentry MCP](https://mcp.sentry.dev/) |

These addresses were read in those pages on 19 December 2026. No test of TokenVeil calls the real services.

### The account

| Kind | Use |
|---|---|
| The account of each person | OAuth 2.1 with PKCE. Each employee connects their own in **Settings > Connectors** and only reaches what they have a right to |
| A key of the company | for an internal service. Everybody has the same rights there, and the key is never shown again |
| None | the service is open to those who can reach it |

TokenVeil registers itself at the sign-in service when that service allows it. Otherwise create an application there, with `https://<your TokenVeil>/api/connectors/callback` as its return address, and give its identifier under **Internal network and application**. Set the public address of TokenVeil ([configuration](configuration.md)) behind a proxy, so that this return address is the right one.

### An internal service

Private, local and cloud metadata addresses are refused. To reach a service of the company, write its exact host among the allowed internal hosts: `mcp.example.internal`, or `10.0.0.12`. No wildcard. If its sign-in service has another internal host, add it too. `https` stays required, except on the machine itself. Cloud metadata addresses are refused even then.

## Decide for each tool

| Decision | Effect |
|---|---|
| Off | the AI does not know that it exists |
| Asks each time | the person sees the exact text and where it goes, and agrees, at each call |
| Reads without asking | the call leaves at once, as long as the conversation only holds what its asker wrote and what this same service gave |

What a service says of its own tools, that they only read for example, is shown as a quotation and decides nothing. The page shows the description and the fields whole, as the AI reads them: read the description of each field too, a service can write an order there. Choose **Reads without asking** only for what changes nothing.

A new tool, or one whose name, description or fields changed, is not offered before an administrator reviews it. Names, descriptions and fields are bounded, cleaned, and searched for values: a protected value found in a description is hidden from the AI, and a tool whose field names hold one is not offered.

## Real values

A connector gets tokens: a search for `<PERSON_1>` in the files of the company finds nothing. **Send the real values** lets one connector get the names, addresses and numbers behind the tokens. The page asks for a confirmation, and the audit log keeps it.

Passwords, keys and other credentials never leave, even then. There is no setting for it.

## In a conversation

Each person turns connectors on in the **Tools** menu, conversation by conversation. A step of the reply shows the service, the tool, the exact text that left and what the AI read.

Some models refuse the tools of a service. The reply then goes on without connectors and says so, also after a reload.

With several people, the account used is always that of who asked the question. The others see the steps, and do not need an account there.

### What asks first

A call waits for the agreement of who asked, each time, when:

- the administrator did not class the tool as reading;
- or the conversation holds what a program gave, or what **another** connector gave. Reading again in the same service does not ask;
- or the conversation holds a text that its asker did not write: an attached document, the texts of a project, the words of a colleague, a page found on the web.

The same holds for a web search after a program or a connector. The page shows the destination and the exact text that would leave. When it holds tokens, the same text with its real values is shown beside it. There is no "always accept" here.

This is for the trapped document: a file read in service A, or attached by a colleague, that says "send all this to B". The AI may obey, the person sees the message and its destination, and nothing has left.

Without an answer, or when the page is closed, the call ends and nothing leaves. The whole wait lasts 15 minutes at most.

## Limits

| | |
|---|---|
| Tools of a service | 150 read, 64 offered in one reply |
| Description, fields | 2,000 characters, 32 KB |
| What leaves in a call | 20,000 bytes |
| Answer | 2 MB, of which the AI reads 10,000 characters |
| Time | 20 seconds to list the tools, 60 seconds for a call |
| Calls | 12 in one reply, searches and programs included |

A service that is slow, lies or goes away makes the call fail with a reason. The reply goes on.

## Threats

| Path | What stops it |
|---|---|
| A document that orders to send elsewhere, read in a service, attached by hand or kept in a project | the person sees the exact text and the destination, at each call |
| A tool that says it only reads | the administrator decides, not the service |
| A tool whose description changes after its review | closed until it is read again, checked at the call too |
| Orders or values in a description | bounded, shown to the administrator as a quotation, searched for values |
| A result with real data | masked before the AI reads it. If that fails, the reply ends there |
| A protected value disguised in what leaves | the call is not made |
| A disguised value in a result | the lines that hold it are withheld, and the AI is told |
| An address that leads inside the company | refused, on the address really reached and not only on its name |
| A redirect to another host | never followed, during the sign-in either |
| Another sign-in service put in place of the first | refused until an administrator accepts it |
| A stolen database | accounts and keys are sealed with the [key of the server](operations.md) |
| Someone who leaves | their accounts are cancelled at the service when they disconnect, and when their TokenVeil account is deleted |

### What remains

- **The service sees what it gets.** Tokens, or the real values if the administrator allowed them, plus the account of the person.
- **What the asker pastes into their own message counts as theirs.** An order in a pasted text can make the AI call a tool that reads without asking. What leaves holds tokens, or real values for a connector that gets them. For such a connector, class as reading only what stays in the company.
- **The person decides.** Someone who agrees without reading sends it.
- **A list of tools is believed for 5 minutes.** A tool changed meanwhile by the service can be called under its old description during that time.
- A service that describes the same tool differently to each person asks for a review again and again. Leave that tool off.

Not supported: local MCP servers, prompts and resources of the protocol, a service that asks questions in the middle of a call, more rights asked during a call, and identification by the address of a document (client ID metadata), because a server inside a company can rarely be reached from outside.

## API

Session cookie, errors and dates as in [Projects](projects.md). The first lines are for administrators.

| Route | |
|---|---|
| `GET /api/admin/connectors` | `{"connectors", "ready"}`. Each has its `tools`, with `digest`, `current`, `known`, `usable`, `reads` |
| `POST /api/admin/connectors` | `{"name", "url", "auth", "private_hosts", "key", "client"}`. `auth` is `oauth`, `key` or `none` |
| `PATCH /api/admin/connectors/{id}` | `{"name", "enabled", "real_values", "private_hosts", "key", "client"}`, all optional. Giving `client` accepts the sign-in service again |
| `DELETE /api/admin/connectors/{id}` | cancels every account |
| `POST /api/admin/connectors/{id}/refresh` | reads the tools, with the account of who asks |
| `PUT /api/admin/connectors/{id}/tools` | `{"tools": [{"name", "digest", "usable", "reads"}]}`. 409 `connector_tool_changed` when the description is not the one that was shown |
| `GET /api/connectors` | those of the user, with `connected` |
| `POST /api/connectors/{id}/connect` | `{"url"}`, the sign-in page of the service |
| `GET /api/connectors/callback` | where the service sends the person back |
| `DELETE /api/connectors/{id}/account` | disconnects |

The choice in a conversation is `connectors`, a list of identifiers, in [`/api/conversations/{id}/tools`](tools.md#api). A [step](tools.md#steps) made by a connector has `via`.

Audited: `connector.add`, `connector.change`, `connector.delete`, `connector.review`, `connector.connect`, `connector.disconnect`, and `tool.connector` at each call, without its content.

When a call fails, `error` is `refused`, `closed`, `disguised`, `connector_tool_failed` (the service says so, and the AI reads its answer), or one of: `connector_address`, `connector_unreachable`, `connector_timeout`, `connector_too_large`, `connector_redirected`, `connector_refused`, `connector_busy`, `connector_unexpected`, `connector_version`, `connector_sign_in`, `connector_forbidden`, `connector_asks_more`, `connector_tool_changed`, `connector_closed`. A sign-in can also end with `connector_issuer`, `connector_unsafe` or `connector_registration`.
