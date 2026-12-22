# LDAP and Active Directory

Employees sign in with their usual company password. Their TokenVeil account is created at the first sign-in.

## Prepare

- The address of a directory server, with LDAPS (port 636).
- A read account, for example `cn=tokenveil,ou=services,dc=example,dc=lan`, with no other right than searching for people.
- The place to search, for example `ou=people,dc=example,dc=lan`.
- Optionally, a group: only its members may sign in.

## Set

Third step of the installation wizard, or **Administration, Directory and SSO** later. The test button searches for a real account before anything is saved.

| Field | Active Directory | OpenLDAP |
|---|---|---|
| Server address | `dc1.example.lan` | `ldap.example.lan` |
| Search base | `dc=example,dc=lan` | `ou=people,dc=example,dc=lan` |
| User filter | `(sAMAccountName={username})` | `(uid={username})` |
| Read account | `tokenveil@example.lan` | `cn=tokenveil,ou=services,dc=example,dc=lan` |
| Required group | `cn=ai-users,ou=groups,dc=example,dc=lan` | same |

Keep the local administrator account: it is the way back in when the directory does not answer.

## When somebody leaves

With a read account, the server asks the directory about its users every 5 minutes. Somebody who is deleted, disabled, expired or out of the required group loses everything at the next check: sessions, open streams, API keys and connected services, whose sign-ins are deleted. The account and its conversations stay, marked as closed in **Administration, Users**. Once back in the directory, the person signs in again and the API keys work again. Their shared projects go on working for the others: see [Take over the project of somebody who left](../projects.md#take-over-the-project-of-somebody-who-left).

| Setting | JSON field | Default | Meaning |
|---|---|---|---|
| Check the accounts every | `check_minutes` | 5 | Longest time between a departure and its effect |
| Access kept when the directory stops answering | `max_silence_hours` | 4 | After that, nobody from the directory can enter until it answers |

- Without a read account (sign-in with a DN template only), nobody can be asked about: an access then lasts `max_silence_hours` after each sign-in. `tokenveil doctor` says so.
- When more than three people, and more than half of them, disappear at the same check, the server suspects a wrong setting rather than a wave of departures: it closes nobody, and the health check turns red. With three people or fewer, it does the same when the directory shows nobody at all. Their access still ends `max_silence_hours` after the last good answer.
- Two entries with the same user name close nobody either. When the identifier below tells which one is the person, nothing changes for them. When nothing tells it, their access ends `max_silence_hours` after the last good answer and the health check names them. Nobody can sign in with a name that two entries have.
- Locked after too many wrong passwords is not a departure.
- An account is known by its user name, and by the identifier that the directory gives to each entry (`entryUUID`, or `objectGUID` with Active Directory) when the read account or the user may read it. A name given to somebody else then closes the older account, and the newcomer cannot sign in until an administrator deletes it in **Administration, Users**, unless it is [the same person](#when-the-directory-is-made-again). A directory that gives no identifier cannot tell the two apart: delete the old account first.
- Local accounts, the administrator of the setup included, do not depend on the directory.

## When the directory is made again

A directory that is rebuilt, or replaced by another one, gives a new identifier to every entry. The server cannot tell this from names given to other people, so it asks. Meanwhile:

- with more than three people, nobody is closed and the health check turns red: there are `max_silence_hours` (4 hours by default) to answer;
- with three or fewer, the accounts close at the next check;
- in both cases nobody with a new identifier can sign in.

An administrator with a local account opens **Administration, Users**, presses **Check** and confirms the people, all at once or one by one. Nothing is deleted: everybody finds their account, conversations, projects and API keys again. Those who were still signed in stay so. Only the connected services of an account that had closed must be connected again.

Accounts that had closed before the change are not ticked: their people had left, and the name may belong to a newcomer who would read the older conversations. Delete such an account instead of confirming it.

What is confirmed is the entry that was shown. If the directory changes again in between, the confirmation is refused. The audit log records `user.same_person` with the name of each account.

With the API, `GET /api/admin/users` gives `new_identifier` (`{"id", "closed_before"}`, or null) and `POST /api/admin/users/same-person` confirms:

```json
{ "users": [{ "username": "ana", "id": "5f0c1c5e-0000-1040-8000-000000000000" }] }
```

It answers 409 `directory_changed` when one of them does not match, and then confirms nobody.

## Protect the names of the directory

See [Protected terms](../protected-terms.md#names-of-the-directory).

## Without a click

For an automated deployment, put the same settings in a JSON document, and name the file with `TOKENVEIL_LDAP_FILE`. The administration then shows them as locked. Fields that are not given are not used, and an unknown one stops the start.

```json
{
  "server": "ldaps://dc1.example.lan",
  "base_dn": "dc=example,dc=lan",
  "search_filter": "(sAMAccountName={username})",
  "bind_dn": "tokenveil@example.lan",
  "bind_password": "...",
  "require_group_dn": "cn=ai-users,ou=groups,dc=example,dc=lan"
}
```

## The certificate of the directory

Domain controllers usually have a certificate signed by the authority of the company. TokenVeil refuses it until it knows that authority. Mount the certificate of the authority, with the public ones if the AI provider is outside:

```sh
cat /etc/ssl/certs/ca-certificates.crt company-authority.pem > bundle.pem
```

```yaml
    environment:
      SSL_CERT_FILE: /run/secrets/authority
    secrets: [authority]

secrets:
  authority: { file: ./bundle.pem }
```

## Check

```sh
docker compose exec tokenveil tokenveil doctor
```
