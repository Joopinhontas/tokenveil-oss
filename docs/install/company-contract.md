# One AI contract for the whole company

An administrator connects the contract once. Employees sign in and chat: they have no key to create, and never see the company's.

## In the administration

The second step of the installation wizard does it: choose the provider, paste the credential, wait for the live test. Later, the same form is under **Administration, Company contract**, where you can add other contracts, limit the models, or reserve a contract for some groups.

Which credential to ask for, at each provider, and what its terms allow: [Company contracts](../company-contracts.md).

## Without a click

Write the connection to a file, readable by TokenVeil only:

```json
{
  "provider": "mistral",
  "api_key": "...",
  "name": "Company contract",
  "allowed_models": ["mistral-large-latest"]
}
```

`name`, `allowed_models` and `groups` are optional. The other fields depend on the provider, see [Accounts](../providers.md#accounts).

```yaml
services:
  tokenveil:
    environment:
      TOKENVEIL_COMPANY_CONNECTION_FILE: /run/secrets/company_connection
      TOKENVEIL_PERSONAL_ACCOUNTS: none
    secrets: [company_connection]

secrets:
  company_connection: { file: ./connection.json }
```

```sh
sudo chown 10001 connection.json && sudo chmod 400 connection.json
docker compose up -d
```

To replace the credential, change the file and restart. With `TOKENVEIL_ADMIN_USERNAME` and `TOKENVEIL_ADMIN_PASSWORD_FILE`, the whole installation runs without opening a browser.

## Personal accounts

Off by default: the server refuses an employee's own credential, in the chat and in the gateway. An administrator can allow them provider by provider, for everyone or for some groups.

From the configuration, `TOKENVEIL_PERSONAL_ACCOUNTS` takes a list such as `claude,openai`, or `none`. The administration then shows the choice as locked.

## Claude Code and Codex

Each employee creates a TokenVeil key on their own page and runs one command, see [Claude Code](../claude-code.md) and [Codex](../codex.md). The server replaces that key with the company credential, which never reaches a workstation.

## Check

```sh
docker compose exec tokenveil tokenveil doctor
```

It reports whether the contract answers, and warns when there is neither a contract nor an allowed personal provider, since nobody could chat. It shows no credential.
