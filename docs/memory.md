# Memory

TokenVeil can remember what a person said that will still be useful in another conversation: how they like to be answered, the context of their work, what they decided. They see every line, correct it, or erase it. It is off until two people turn it on: the administrator for the company (**Administration, Memory**), then each person for themselves (**Settings, Memory**).

## What it is

- **Short lines**, not a profile: 300 characters at most, 50 lines in one memory, each with its date and a link to the conversation it comes from.
- **One memory for each person in each project**, and one more for the conversations outside projects. They never mix.
- **Never shared.** No route of the server takes the name of somebody else: neither the members of a project, nor its owner, nor an administrator can read it. The audit log records that the administrator opened or closed the feature, and never a line.

## How a line comes in

Nothing is added in silence. Lines are proposed, and the person keeps or discards them:

1. They write "Remember that..." ("Retiens que...") in a message: the line is proposed with the reply.
2. Three minutes after a conversation goes quiet, TokenVeil asks the AI of the company what is worth keeping, five lines at most. The question waits as one quiet line above the message field, and hides while the person writes.
3. They type a line themselves in the settings.

Once 20 lines wait for an answer in one memory, nothing more is looked for. Nothing is looked for either when the person is signed in nowhere.

A proposal only comes from **what the person typed**. The following is never read for it: attached files (recognised by the server, with or without their header: see [Documents](documents.md#the-header-gives-no-right)), quotations (`>`), blocks of code, a pasted text, a message longer than 2,000 characters, the texts of a project, the result of a tool, the message of a colleague, and any reply of the AI. Without this rule, a trapped document could get its orders written once and have them read in every conversation that follows.

A password, a key, the name of an account or a card number never becomes a line, even when the administrator does not have that category masked.

### The summary

- It goes to a contract of the company, the one the conversation used when it is one. A personal account is never used for it: somebody who only has one still has "Remember that..." and the settings.
- The text that leaves is masked like any message. Tokens that the answer invents are thrown away with their line.
- It counts in the usage of the person, and shows in the activity as **Memory**.
- A provider that fails loses nothing and blocks nothing: TokenVeil tries again after 15 minutes, then less and less often, once a day at the slowest.

## How it is used

The lines that were kept go with each message, after the instructions and documents of the project, always in the same order, so that the cache of the provider still works. They are masked again in each conversation, with the mapping of that conversation. A value that was known to be sensitive where it was said stays masked, also when the line alone would not reveal it.

If a line cannot be analysed, the message does not leave and the page names the line.

- **Under a reply**, "Memory: 3 lines" says that the AI received them, and opens the memory. A reload keeps this mark. Others never see it.
- **Without it**: turn off **My memory** in the tools of the message field, before the first message or later. Nothing is then read or proposed in that conversation.
- **Several people**: as soon as a conversation is open to the members of its project, or holds messages of several people, the memory of nobody is used in it.

## What erases it

| What happens | What becomes of the lines |
|---|---|
| A line is erased | gone, also from the mapping of the conversations where no message uses its values |
| A conversation is deleted | its proposals go; the page offers to erase the lines that came from it |
| The person turns the memory off, or the administrator closes it | kept, used nowhere; everything can still be erased |
| The person loses access to a project, or leaves it | closed: not used, not shown, only counted; erasable, and back with the access |
| The project is deleted | erased |
| The person leaves the company, and the [directory](install/ldap.md#when-somebody-leaves) says so | kept with the account, used nowhere |
| The account is deleted | erased |

A copy of the database keeps what it held: erased lines stay in the backups made before.

## Storage, backup, download

Lines are sealed in the database with the same key as the conversations, with their real values, and a rotation of the key seals them again. They are never written to a log. The [backup](operations.md) holds them, like everything else. **Download** in the settings gives a person their lines as a text file, with the real values.

## HTTP interface

All these routes speak of the person who is signed in, and of nobody else.

| Route | Effect |
|---|---|
| `GET /api/memory` | `{"allowed", "on", "places": [{"project_id", "project", "lines", "proposed"}], "closed", "limits": {"lines": 50, "characters": 300}}`. `project_id` is `null` outside projects |
| `PUT /api/memory` `{"on": true}` | turns it on or off. 403 `memory_off` while the administrator keeps it closed |
| `DELETE /api/memory` | erases everything, or with `?closed=true` only the lines of lost projects. Answers `{"erased": 4}` |
| `POST /api/memory/lines` `{"text", "project_id"}` | adds a line |
| `PATCH /api/memory/lines/{id}` `{"text"}` | corrects one, kept or proposed |
| `DELETE /api/memory/lines/{id}` | erases one |
| `POST /api/memory/answer` `{"keep": [1], "drop": [2]}` | answers proposals |
| `GET /api/conversations/{id}/memory` | `{"used": 3, "without": false, "proposed": [], "kept": 1}`. `used` is `null` where the memory is not used |
| `POST /api/conversations/{id}/memory` | looks for proposals now |
| `GET`, `POST /api/admin/memory-policy` `{"allowed": true}` | administrator only |

A line is `{"id", "project_id", "conversation_id", "created_at", "updated_at", "text"}`.

Codes: `memory_empty`, `memory_too_long`, `memory_secret`, 403 `memory_off`, 409 `memory_full`, and 409 `memory_changed` when the memory changed while a message was being prepared. A message blocked by a line carries `memory_line` with its number.

Conversations take `"memory": false` at their creation, in `PATCH`, and in the preview of conversation 0. `DELETE /api/conversations/{id}?memory=true` also erases what came from it. A message takes `"pasted": true` when a part of it was pasted. A reply carries `memory`, the number of lines it was given, and `remember` when "Remember that..." was understood: `{"proposed": [], "refused": "memory_secret"}`, where `refused` is also `memory_known` for a line that is already there. `GET /api/features` says `"memory": true` when the administrator allows it.

## Limits

- The page says that a text was pasted: more than 80 characters, at once or piece by piece, or several lines. Another client that does not say so is only stopped by the 2,000 characters. Either way the person still decides, line by line.
- A short sentence that somebody copies by hand is theirs, as far as a program can tell.
- The masking has [the limits of the detection](detection.md): what it does not find in a message, it does not find in a line.
- The lines are context for the AI, not a rule: it can ignore one.
