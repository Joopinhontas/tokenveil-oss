# Lockdown for companies

The command of the page protects people who want to be protected. This page is for the case where nobody should be able to leave, by mistake or on purpose.

1. **Managed settings**: the clients refuse any other address. Ten minutes, no side effect. Do this everywhere.
2. **Network**: the provider hosts cannot be reached from workstations, except by the TokenVeil server. This is what makes it true for every program.
3. **Check**, from a workstation:

```sh
clients/lockdown/check.sh https://tokenveil.example.com
```

```
ok      https://tokenveil.example.com answers
ok      17 provider and internet addresses are closed
```

It must run as the account that runs the agents. It exits with 1 and names each open path otherwise. It sends nothing but connection attempts to the providers listed in the script; add your own.

## 1. Managed settings

In TokenVeil, open Administration, Workstations. The page gives the two files with the address of your server already in them. Install them, owned by the administrator of the machine, with your usual tool (Ansible, Intune, Jamf):

| System | Claude Code | Codex |
|---|---|---|
| Linux | `/etc/claude-code/managed-settings.json` | `/etc/codex/managed_config.toml` |
| macOS | `/Library/Application Support/ClaudeCode/managed-settings.json` | `/etc/codex/managed_config.toml` |
| Windows | `C:\Program Files\ClaudeCode\managed-settings.json` | `%USERPROFILE%\.codex\managed_config.toml`, which each person can change: only the network holds there |

They contain no key. Each employee still pastes the command of his page once, to store his own.

They also stop the automatic updates of Claude Code, as [the page on Claude Code](claude-code.md#versions-and-updates) explains: deploy its versions too.

| Attempt | Without | With managed settings |
|---|---|---|
| Claude Code: address in a repository's settings | leaves | goes through TokenVeil |
| Claude Code: address given with `--settings` | leaves | goes through TokenVeil |
| Claude Code: Bedrock variables | leaves | refused, with the reason |
| Codex: `-c model_provider=...` or `-c ...base_url=...` | leaves | goes through TokenVeil |
| Codex: profile, or own `config.toml` | leaves | goes through TokenVeil |

Claude Code needs 2.1.285 or later for `allowedProviders`. In Codex 0.142.0, `requirements.toml` cannot impose a provider: `managed_config.toml` does. Newer versions document other ways, so run the test below before you upgrade.

Managed settings do not stop someone who runs a modified client, or a plain `curl`. The network does.

## 2. Network

**At the company firewall or proxy (recommended).** Deny the hosts listed in `check.sh` to workstations and allow them to the TokenVeil server. Block by name at a proxy that inspects the requested host, not by DNS alone: the providers are reachable by address. A relay on the open internet remains possible as long as workstations have general internet access.

**One Linux account.** [`clients/lockdown/nftables.conf`](../clients/lockdown/nftables.conf) lets the account `agent` reach TokenVeil and the machine itself, and nothing else. Other accounts are not affected. Set the account and the server address at the top, name the server in `/etc/hosts` because DNS is closed too, then:

```sh
sudo nft -f nftables.conf
sudo -u agent ./check.sh https://tokenveil.example.com
```

To keep it after a restart, include it from `/etc/nftables.conf`. The account must have no `sudo` rights and must not be in the `docker` group. It also loses package registries and Git servers: add an `accept` line for your internal mirrors.

**A container.** [`clients/lockdown/compose.yaml`](../clients/lockdown/compose.yaml) runs both clients on a network with no way out. A second container forwards one address, with TLS intact from end to end.

```sh
cd clients/lockdown
TOKENVEIL_HOST=tokenveil.example.com PROJECT=~/my-project docker compose run agent
tokenveil-check https://tokenveil.example.com    # inside
```

## What was tested

`clients/lockdown/test.sh` runs the real Claude Code 2.1.351 and Codex 0.142.0 against a fake internet, in a container without network. It covers every line of the table above, each attempt with and without managed settings, then the nftables rules and `check.sh`, open and closed.

Not tested: `compose.yaml` was only validated, never started; macOS and Windows, whose paths come from the documentation of the two clients; deployment through an MDM; IPv6 rules; a real company firewall.

## Limits

- Root, or a member of the `docker` group, can undo all of this.
- What an agent sends to an allowed host (a Git server, a package mirror) is not analysed by TokenVeil.
- Other AI tools on the workstation, such as editor extensions and browsers, are covered by the network rules only.
