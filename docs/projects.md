# Projects

A project gives the same instructions and the same knowledge to every conversation placed in it. It
is private to its owner until they share it.

All routes use the session cookie, like the rest of the web API. Errors are
`{"detail": "...", "code": "..."}`. Dates are seconds since 1970. Identifiers are numbers.

## Rights

| Role | May |
|---|---|
| `use` | read everything in the project, chat in it, star it |
| `edit` | also change name, description, instructions, archive, knowledge |
| `owner` | also share, give to somebody else and delete |

For anybody else, administrators included, every route below answers 404 `not_found`, exactly as for
a project that does not exist. A member without the needed role gets 403 `not_allowed`. A lost right
stops working with the next request. A conversation is private to its author until they open it to
the members: see [Conversations with several people](#conversations-with-several-people).

## Project routes

`GET /api/projects` answers a list, last changed first, archived ones included:

```json
[{
  "id": 3, "name": "Acme migration", "description": "", "owner": "alice", "role": "owner",
  "shared": false, "starred": true, "archived": false, "items": 2, "tokens": 1840,
  "created_at": 1797600000.0, "updated_at": 1797600000.0
}]
```

`items` counts the knowledge and `tokens` estimates its size (one token for three characters).
`starred` belongs to the user who asks. `shared` is false while the administrator keeps sharing off.

- `POST /api/projects` `{"name", "description"?, "instructions"?}` answers the project in detail.
- `GET /api/projects/{id}` answers the same fields plus `"instructions": "..."` and
  `"knowledge_tokens": 50000`, the size up to which the knowledge is sent whole. The share in use is
  `tokens / knowledge_tokens`.
- `PATCH /api/projects/{id}` takes any of `name`, `description`, `instructions`, `archived`,
  `starred`, and answers the project in detail. `starred` alone only needs `use`.
- `DELETE /api/projects/{id}` answers `{"ok": true}`. The conversations stay with their authors, out
  of any project.

Limits: name 80 characters, description 500, instructions 20,000. Codes: 400 `empty_name`,
`field_too_long`; 409 `project_full` beyond 1,000 projects for one user.

`archived` is only a mark for the lists: an archived project keeps working.

## Knowledge

`GET /api/projects/{id}/items` answers a list, oldest first:

```json
[{
  "id": 12, "kind": "text", "name": "Meeting notes", "size": 5310, "tokens": 1770,
  "created_by": "alice", "created_at": 1797600000.0
}]
```

- `POST /api/projects/{id}/items` `{"name", "content"}` adds a pasted text and answers the item.
- `POST /api/projects/{id}/files`, a `multipart/form-data` form with the file in the field `file`,
  adds the text of a file. It answers the item, with `kind: "file"` and `notes`. One file for each
  request.
- `GET /api/projects/{id}/items/{item}` answers the item plus `"content": "..."`.
- `DELETE /api/projects/{id}/items/{item}` answers `{"ok": true}`.
- `PATCH /api/projects/{id}/items/{item}` takes `name`, `content` or both, and answers the item,
  which keeps its number and its `kind`. `size` is then the size of the new text.

Limits: name 200 characters, 2 MiB of
text for one item, 200 items and 10 MiB for one project. Codes: 400 `empty_name`, `field_too_long`,
`empty_item`; 409 `project_full`; 413 `too_large`.

`notes` is a list, possibly empty, of what the user should know about the file, such as
`{"note": "links_not_read", "pages": [1, 4]}`. They are not stored: show them after the upload.

| `note` | `pages` | Meaning |
|---|---|---|
| `recognised` | yes | text read from a picture, so possibly wrong |
| `pictures_not_read` | yes | what a picture shows was not read |
| `links_not_read` | yes | the address behind a link was not read |
| `files_not_read` | yes | files, sounds or films inside, or links to other files |
| `deletions_not_read` | no | text deleted with tracked changes is still in the file |
| `formulas_not_read` | no | cells with a formula but no stored result |
| `parts_not_read` | no | a sheet, a slide, a drawing or the printed header of a sheet |

`pages` is empty for an Office file, which has no page numbers. Expect new notes.

Files: docx, xlsx, pptx, pdf, txt, md, log, csv, tsv, json; png and jpg where text recognition is
installed. At most 20 MiB, read in a process of its own, two at a time for the server and one for
each user: the next ones wait. Only the text is kept, never the file: [Documents](documents.md) says
what is read. Hidden sheets and slides are, so show the text of an item to whoever adds it. Codes:
400 `file_unsupported`, `file_protected` (password or old Office format), `file_macros`,
`file_damaged`, `file_empty`, `file_scanned` (text recognition is missing or failed), `file_limit`;
413 `too_large`; 503 `files_unavailable`, `files_not_isolated` (the system does not
confine the reader: the state of the installation says what to do), `reader_failed`.

## Sharing

`GET /api/projects/{id}/members` (any member) and `PUT` (owner) use the same form:

```json
{ "everyone": "use", "members": [{ "username": "bob", "role": "edit" }] }
```

`everyone` is `null`, `"use"` or `"edit"` and covers every account of the server. The better of the
two rights applies. `PUT` replaces the whole list, at most 500 members, and answers it. The owner is
not listed and is ignored when sent.

Codes: 400 `unknown_user` when a name has no account (nothing is changed), `too_many_members`; 403
`sharing_off`; 422 for another role; 429 `too_many_requests` with `Retry-After` after 20 unknown
names in 15 minutes, for the same user and whatever the project. A list that only holds people who
are already in it is always accepted, so closing a project never waits.

- `POST /api/projects/{id}/leave` takes the user off the list and answers `{"ok": true}`. Their
  conversations stay in the project, closed, until they move them out, and so does their
  [memory](memory.md) of it. 409 `owner_cannot_leave`;
  409 `shared_with_everyone`, as leaving would change nothing.
- `PUT /api/projects/{id}/owner` `{"username": "bob"}` (owner) gives the project away and answers
  `{"ok": true, "lost_terms": 2}`. The old owner stays as a member with `edit`. Codes: 400
  `unknown_user`, 403 `sharing_off`, 409 `project_full`, 429 as above.

`lost_terms` counts the personal terms of the old owner. They protected the project whoever sent it
and do not any more: from now on the terms of the new owner do. When it is not 0, tell the user to
check the knowledge, or to have an administrator declare those terms for everyone.

## Conversations in a project

- `GET /api/projects/{id}/chats` answers the conversations of the user who asks and the shared ones,
  in the form of `GET /api/conversations`. Never the private ones of other members.
- `POST /api/conversations` also takes `"project_id": 3` and answers
  `{"id", "title", "project_id"}`.
- `PATCH /api/conversations/{id}` also takes `"project_id": 3`, or `null` to leave the project.
  Without the field, nothing moves. 404 when the project is not open to the user.

- `POST /api/conversations/{id}/anonymize-preview` `{"content", "project_id"?}` answers
  `{"anonymized"}`: the text that sending would send, with the same numbers. `project_id` is only
  read for conversation 0, which stands for the one about to be created. It fails where sending
  would fail, with the same codes, and stores nothing.

`project_id` in `GET /api/conversations` stays set after the user lost the project. The messages can
still be read, but sending answers 409 `project_unavailable` until the conversation is moved out.

## Conversations with several people

A conversation is private. Its author can open it to the members of its project, and close it again.
Opening shows every message with its real values, those already there included.

Who may do what, checked at each request and for as long as a stream is open:

| | Private | Shared |
|---|---|---|
| Read, be told what happens | author | every member of the project, the author as long as they are one |
| Write | author, if the project is open to them | the same |
| Rename, move, open, close, delete | author | author, or the owner of the project once the author has lost it |
| Stop a reply | author | who asked for it, or who may close the conversation |

Anybody else gets 404 `not_found`, as if there were none. `favorite` belongs to the author.

`GET /api/conversations` lists the conversations of the user, and the shared ones in which they wrote.
Each one has `author`, `shared` and `unread`: somebody else wrote since the user last read it.

- `PATCH /api/conversations/{id}` `{"shared": true}` or `false`. Codes: 409 `project_not_shared` when
  nobody else can open the project, `reply_in_progress`, 403 `sharing_off`. A conversation in which
  several people wrote cannot go to another project: 409 `conversation_shared`. It can leave its
  project once closed.
- `GET /api/conversations/{id}/messages` gives each message its `id` and its `author`.
  `author_anonymized` is the token that stands for the author.
- `POST /api/conversations/{id}/messages` with `"wait": false` answers as soon as the message is
  stored: `{"id", "user_message_anonymized"}`. The reply comes to everybody by the events below, and
  goes on when the page is closed.
- `POST .../stop`, `POST .../typing`, `POST .../read` `{"up_to": 12}`. "Is writing" lasts 6 seconds:
  say it again while it is true.

One reply at a time for each conversation: a message sent meanwhile gets 409 `reply_in_progress` and
is not stored.

### Events

`GET /api/conversations/{id}/events?after=12` is a stream of server-sent events. It also accepts
`Last-Event-ID`.

| `event` | `data` |
|---|---|
| `conversation` | `title`, `author`, `project_id`, `shared`, `joint` (several people wrote, or may), `keeper` (may close it). First, then when one changes |
| `message` | a message after `after`, as in the list. `truncated` when the reply was cut |
| `ready` | every stored message was sent |
| `writing` | `{"asker", "question", "text"}` when a reply starts, `{"more"}` for what follows, `null` at its end. Both have `steps`, all of them, when a [tool](tools.md#steps) is called |
| `failed` | `{"error", "code"}`, only for who asked |
| `typing` | names of those who are writing |

The `id` of each event is the last message received: coming back with it loses nothing and repeats
nothing. The stream ends without a word when the right to read is lost: the next request answers 404,
or 401. Rights are checked again before each event once one changed, and every 15 seconds, for a
session that expires.

At most 10 streams for one user and 1,000 for the server: 429 `too_many_streams`. A client that does
not take an event for 10 seconds is cut. Nothing waits for it in memory but one event.

### What the AI gets

- Each message starts with `[From <PERSON_2>]`: the name of who writes is always masked there. A message
  sent in clear leaves as it was typed, names included.
- One mapping for each conversation, as everywhere. No value of another conversation enters it.
- The protected terms are those of the company, of the owner of the project and of who writes. To
  anybody else, a personal term shows the neutral category `CUSTOM_TERM`, not its own label or whose it
  is. Messages sent before the conversation was opened keep theirs: see [Known limits](#known-limits).
- The contract is that of who writes. A personal account never answers where several people write,
  also once the conversation is closed: 403 `personal_in_shared`.
- A message sent in clear, where that is allowed, has `clear: true` for everybody.

### When somebody leaves

- What a member wrote stays, with their name. They cannot read anything any more, at once. The
  mapping stays whole with the conversation: without it nobody could read what they wrote, and the
  one who left can ask for none of it. It loses the values of the project in the cases listed in
  [What is stored](#what-is-stored).
- The author leaves the project: the conversation stays open to the members, and the owner of the
  project may close it. Whoever closes it becomes its author.
- The account of the author is deleted: the conversation goes to the owner of the project.
- The project is deleted: the conversation becomes private again, for its author, or for the owner of
  the project if the author had lost it.

The audit log records `conversation.share` and `conversation.close`, with the number only.

## Answers

The answer of `POST .../messages`, the last event of `.../messages/stream` and each reply in
`GET .../messages` hold `knowledge`: what the model could read. It is `null` outside a project or
without knowledge.

```json
{ "mode": "extracts", "items": [{ "id": 12, "name": "Meeting notes", "extracts": 3 }] }
```

- `whole`: every item was sent. Each one is listed, with `extracts: 1`.
- `extracts`: the knowledge is over the limit. Only the listed items were used, with the number of
  passages taken from each. An empty list means that nothing matched the question.
- `name` is `null`, in old messages, once the item is deleted or the project is closed to the user.

Errors when sending, before any event of the stream. Nothing was sent in any of these cases:

| Status | Code | Meaning |
|---|---|---|
| 409 | `project_unavailable` | the project is not open to the user any more |
| 409 | `project_changed` | it changed while the message was being prepared: send again |
| 503 | `detection_failed` | a text cannot be analysed. `item` holds the number of the item, or `"instructions"`. Absent when the message itself is the problem |
| 503 | `knowledge_search_failed` | the search failed |

`item` is a number and not a name, because errors never hold user text.

## Take over the project of somebody who left

A project belongs to one person. When they leave the company, it goes on working for the members,
but nobody can share it, change who uses it, or delete it any more. An administrator can give it to
another account. They give it without seeing it: its name, its knowledge and its conversations stay
closed to them.

- **Before deleting an account**, give away its shared projects: until then the server refuses, with
  "This account owns shared projects". The projects that nobody else uses are deleted with the
  account, so give those that must survive as well.
- An account that the directory or the SSO provider closed is kept, with its projects: nothing
  presses.

In **Administration > Projects**, find the project in the list and press **Give**. Only its number, its
owner, its size and the date are shown. Ask a member which one it is: the number is at the end of its
address (`#/projects/3`). What changes:

- The new owner has the project at once, with all its knowledge, and the conversations opened to its
  members. Nobody asks them first: tell them. The private conversations of the others stay private.
- The old owner stays as a member who can edit, as long as the account exists. The new owner can take
  them off the list, and deleting the account does it too.
- The protected terms of the old owner stop protecting the project, and those of the new owner do
  instead. The page says how many. Declare those that matter for everyone
  ([Protected terms](protected-terms.md)) before the project is used again.
- You cannot give a project to yourself, and the gift is in the audit log (`project.transfer`), with
  the number of the project only.

## Administration

`GET|POST /api/admin/projects-policy` `{"sharing": true, "knowledge_tokens": 50000}`. Each field of
the `POST` is optional, and it answers the new rules.

- `sharing: false` closes every project to everybody but its owner, at once. What was shared is kept
  and works again when sharing is turned back on. Meanwhile an owner can only empty the list, and
  cannot give the project away.
- `knowledge_tokens`, from 1,000 to 1,000,000: lower it for a local model with a small context. Over
  it, extracts fill at most one fifth of it.

`GET /api/admin/projects` lists every project without saying what it is about:

```json
[{
  "id": 3, "owner": "alice", "shared": true, "members": 2, "items": 5,
  "created_at": 1797600000.0, "updated_at": 1797600000.0
}]
```

`members` counts the named ones. `shared` is also true for a project open to everyone, and while
sharing is off.

`PUT /api/admin/projects/{id}/owner` `{"username": "bob"}` gives a project to an account, also while
sharing is off, with the same answer as for the owner. The administrator gets no right in it and
cannot name themselves. Codes: 400 `unknown_user`, `own_account`, 404, 409 `project_full`.

`DELETE /api/admin/users/{username}` answers 409 `shared_projects` with `"projects": 2` while the
account owns projects that others can use, archived ones and those closed by `sharing: false`
included. Nothing is deleted. Give them away or have them closed first. Projects that nobody else
uses are deleted with the account.

The audit log records `project.delete`, `project.share`, `project.leave`, `project.transfer`,
`project.item.add`, `project.item.change`, `project.item.delete` and `projects.policy`, with the
number of the project and never its name. A refused attempt is recorded as `project.share.refused`
and so on, never as done. Attempts stopped by a 429 are not recorded.

## What leaves the server

- The instructions, then for each item its name and its text. The name and the description of the
  project never leave.
- They are masked before the conversation, in this order, in the mapping of that conversation. So
  the same project gives the same tokens in every new conversation, and no mapping is ever shared. A
  message sent in clear does not change this.
- The personal terms of the owner protect the project whoever sends it.
- Every item is analysed before each message, also those that are not used. The positions found are
  kept in memory. One failure blocks the message. A new item is analysed ahead, in the background:
  two texts at a time for the server, one for each user.
- The search runs on an index built in memory for one question, then dropped. Extracts keep the
  ranges found in their whole document, so a cut cannot hide a value.
- A document can tell the model anything, but the values are put back by the server from the mapping
  of the conversation alone. Token-shaped text in a document restores to itself.

Each member may have [a memory](memory.md) in the project. Nobody else reads it, and it is used in
none of the conversations that the members share.

## What is stored

Names, descriptions, instructions and texts are encrypted with the master key, and covered by its
rotation. Numbers, sizes, dates, user names and roles are not.

A conversation in a project knows all the values it was sent, quoted or not. They are taken out of
its mapping, except those that its messages use, when it leaves the project, when the instructions
or an item change, when an item is deleted, when its author loses the project (taken off the list,
not shared with everyone any more, left, given away or closed by the administrator) and when the
project or its owner is deleted. It happens in the same transaction. Values still in the project
then get new numbers with the next message. Automatic backups made before an upgrade keep what they
held.

## Known limits

- What a personal term of the author was called before the conversation was opened stays visible in
  the messages already sent: it is what the AI received.
- A member can see that a word is masked as `CUSTOM_TERM`, so that somebody protects it. Not who.
- A message whose answer is lost by the network may have been stored: sending it again repeats it.
- Only one fixed limit for all models: the size of the context of a model is not known here.
- The search matches words and beginnings of words, not meanings.
- Whoever shares a project learns whether an account name exists, 20 wrong names at a time.
- A project is given without asking the new owner.
- The personal terms of the old owner do not follow a project that is given away.
