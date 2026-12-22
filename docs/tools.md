# Tools

In any conversation, inside or outside a project, the AI can search the web, run small Python programs, and use other services through [connectors](connectors.md). All are off until the administrator opens them, and off in each conversation until its user turns them on.

The model asks for a tool, TokenVeil answers it, and the model goes on. What a tool gives is the text of strangers: it is searched and masked with the mapping of the conversation **before** the model reads it. When it cannot be analysed, the reply ends there and nothing of it leaves.

## Open them

In the setup wizard, or later in **Administration > Tools**. The two switches are independent.

| Switch | What it needs |
|---|---|
| Web search | a SearXNG server of the company, or a company contract whose provider has its own search |
| Code | the Python files beside the server: see [Python files](#python-files) |

Each user then chooses in the menu next to the message field. The choice belongs to one person in one conversation. Tools are not offered:

- for a message sent in clear, nor to the editor extension;
- with GitHub Copilot, nor with a model that refused a request with tools. The page says it;
- while the administrator keeps them closed, whatever was chosen before.

## Web search

### With SearXNG

Give the address of the server, such as `https://search.example.com`. **Test** searches one harmless word. SearXNG must accept programs, in its `settings.yml`:

```yaml
search:
  formats:
    - html
    - json
```

TokenVeil only sends it the words of the search, in the body of the request and not in its address, so that they stay out of the access logs. It never opens a page of the web. Redirects are refused, an answer stops at 10 seconds and 2 MB, and the model reads six results at most: title, address, extract.

Only an administrator gives this address. It may be on the private network, since that is where such a server lives.

### With the provider

**Search of the provider** uses the tool of Claude, Vertex AI or Gemini, under the company contract only, never under a personal account. It has priority over SearXNG. The provider reads the results itself: TokenVeil shows the words and the sources, and cannot mask what came back before the model reads it. These are public pages, read outside, on words that only held tokens.

Gemini does not accept its own search together with other tools. When code is on too, the search goes through SearXNG, or is not offered if there is none.

### What leaves

The words leave as the model wrote them, with tokens: `news about <ORGANIZATION_1>`. A real value is never put back, and the page says that the search ran without the hidden value, so the results may be poor. When only the real name would do, search for it outside TokenVeil.

Sources are listed under the reply. Only `http` and `https` addresses without credentials are kept. They open in another tab, without telling where the reader comes from.

## Code

The program runs in the browser of the person who asked, never on the server. They see it first, with the real values, and accept, refuse, or accept all those of this conversation.

- **Reads** the documents of the project (the first 50, as text) and what was attached from this page, in `/data`.
- **Writes** files in `/output`: 20 at most, 20 MB each. They can be downloaded in the page that ran the program, and are kept nowhere else. The model and the other readers only get their names and sizes.
- **Gives back** what it prints, 60,000 characters at most. The model reads 10,000 of them.
- **Stops** after 60 seconds, at 1 GB of memory, or at once with the button. The whole worker goes away, so that an endless loop ends too.

Python comes with its standard library only: no `numpy`, no `pandas`, no spreadsheet. A program cannot install anything.

Real values are written inside string literals, escaped, so that a value cannot add code, in a formatted string either: its braces are written `\x7b` and `\x7d`. Write tokens inside strings only: elsewhere the value would not be Python.

What runs is what is shown. Lines end where the page shows it, and a program that holds invisible characters or marks of direction is refused: the model has to write them as escapes.

Accepting all the programs of a conversation ends by itself when a document is added to it or to its project, when another member writes, and when a connector has answered: the next program asks again.

Once a conversation holds what a program gave, each web search first shows the exact words that would leave, and waits for an agreement, for every member and each time. The search of the provider, which cannot wait, is then replaced by SearXNG, or not offered without one.

With several people, the program runs at the place of who asked, and the others see that it waits, then what it gave. When that person closes the page or leaves the conversation, the call ends, the model is told, and the reply goes on. A page that says nothing for 75 seconds counts as closed. A call lasts 15 minutes at most, consent included.

### Python files

13 MB of [Pyodide](https://pyodide.org), which TokenVeil serves itself: no CDN. The Docker image has them. Elsewhere:

```sh
tools/python/fetch.sh /opt/tokenveil/python      # needs curl, jq, tar
```

Then set [`TOKENVEIL_PYTHON_DIR`](configuration.md), or name the directory `python` and put it next to the program. On a closed network, run the script elsewhere and copy the directory. Version and checksums are in `crates/tv-server/python.json`: the script checks them, and the server checks them again each time it serves a file. While one is missing or different, code is unavailable and the administration page says it.

A browser loads them at the first program only, then keeps them.

### The walls

1. **A frame without origin** (`sandbox="allow-scripts"`): no cookie, no session, no storage, no access to the page.
2. **A policy of its own**: `default-src 'none'; connect-src 'none'`. That of the application does not change.
3. **A worker stripped before Python starts**: every global that is not on a short list is deleted, network ones first. This is the second lock where a browser forgets the policy: Firefox 150 does not apply it to `EventSource` and `FontFace` in such a worker.
4. **The report is foreign text**: output, errors and file names are cleaned, bounded, searched and masked like a message.

## Limits of one reply

8 rounds and 12 calls, those of the search of the provider included, and 60,000 characters of results. After that the model has to answer with what it has. The stop button ends the reply in the middle of a call.

## Threats

A document, a web page or a colleague may hold orders for the model. This is what they can reach.

| Path | What stops it |
|---|---|
| A value in the words of a search | the model only knows tokens, and none is restored |
| A value in an address | the server opens no page, and the address of the search server is fixed |
| A value printed by a program | the output is masked before the model reads it |
| A value printed backwards, spelled out, in another case, without its accents, in other shapes of letters, in base64, hexadecimal, ROT13, as escapes (`%c3`, `\xc3`, `\u00e9`, `&#233;`) or as a list of character codes | the whole output is withheld, and both the user and the model are told |
| A program that shows one thing and runs another | lines end as shown, invisible characters are refused |
| A search made with what a program or a connector gave | the person sees the exact words and agrees, each time |
| A value in an error or in the name of a file | same treatment as the output |
| A program that calls the network, the page or the storage | the walls above |
| Orders in a search result | it stays data: masked, marked as foreign, bounded, shown to the user |
| A link in the results | `http` and `https` only, opened by a click and nothing else |
| A changed Python file | refused by its checksum |

### What remains

**A program written to deceive can still get a value through.** It can use its own cipher, replace each letter by a word, or print a value in pieces over several calls. Values of less than 6 characters, or of less than 8 digits, are not looked for in disguise, because chance would find them everywhere. What gets through goes to the AI provider, and could then go to the search engine, within the limits above.

What bounds it: a person reads the program before it runs, every output is shown as the AI read it, and nothing goes out to a search or a connector without the exact text being shown first.

Do not accept a program that transforms values without a reason, and keep "accept all" for conversations without foreign documents. A company that cannot take this risk leaves the code closed.

A web search also tells the search engines what the company is interested in, even with tokens.

## API

Session cookie, errors and dates as in [Projects](projects.md).

| Route | |
|---|---|
| `GET`, `POST /api/admin/tools` | `{"web", "web_address", "web_provider", "code"}`, plus `code_ready` in the answer. Audited as `tools.change` |
| `POST /api/admin/tools/test-search` `{"address"}` | `{"results": 10}`, or 502 with one of the search codes below |
| `GET`, `PUT /api/conversations/{id}/tools` | `{"web", "code", "trusted", "connectors"}`, the choice of who asks. `PUT` changes only the fields it has |
| `POST /api/conversations/{id}/calls/{step}` | what the page says of a program, or of a text that waits to leave: `{"page", "state", ...}` |
| `GET /api/python/frame` | the isolated document |
| `GET /api/python/{version}/{file}` | one Python file |

`GET /api/features` has `tools`: `{"web", "code", "connectors", "python": {"version", "files"}}`. Each entry of `GET /api/models` has `tools` and `web`.

`page` is a name that the page gives itself, to tell two windows apart: the first to report takes the call, the other one gets 409. `state` is `waiting`, `running`, `done` (`output`, `error`, `files`), `refused`, `stopped`, `failed` (`reason`: `timeout`, `memory`, `load`) or `closed`. For a search or a connector that waits, `allowed` lets it leave. Say `waiting` or `running` again at least every minute. 410 means that nobody waits for this call any more.

### Steps

Messages, the answer of a send and its stream have `steps`, in order:

```json
[{
  "id": 7, "tool": "search_web", "by_provider": false, "status": "done", "error": null,
  "input": "news about Acme", "input_anonymized": "news about <ORGANIZATION_1>",
  "output": "...", "output_anonymized": "...",
  "sources": [{ "title": "...", "url": "https://..." }], "files": [],
  "trusted": false, "leaves": "news about <ORGANIZATION_1>", "via": null
}]
```

`tool` is `search_web`, `run_code` or the name of a tool of a connector. `via` then says which: `{"connector", "name", "host", "tool", "title", "reads", "real_values"}`. `leaves` is the exact text that goes out. `trusted` tells the page that this program starts without asking. `status` is `waiting`, `running`, `done` or `failed`. `error` is a stable identifier: `refused`, `stopped`, `timeout`, `memory`, `load`, `closed`, `disguised`, `search_unreachable`, `search_timeout`, `search_redirected`, `search_json_refused`, `search_refused`, `search_unexpected`, or the code of an analysis that failed. Nothing in the format belongs to one tool: a new one shows up with its own name.

Steps are stored with the conversation, sealed like its messages and with tokens in place of values. They are deleted with it. Later questions tell the model the beginning of each one, so that it can build on it.
