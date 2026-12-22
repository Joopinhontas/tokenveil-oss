# Security policy

## Report a vulnerability

Use the private report of this repository: the **Security** tab, then **Report a vulnerability**. It is visible to the maintainers only. Please do not open a public issue for something in the list below.

Never include real personal data, real keys or a real company's data in a report. Invent them: a made-up name, a made-up card number, a made-up key with the right shape is enough to show the problem.

We answer within a week, say whether we agree it is a vulnerability, and tell you when a fix is out. We credit you in the release notes if you wish. TokenVeil is maintained on a best-effort basis: there is no bounty and no fixed deadline for fixes.

Only the latest release is supported.

## What counts as a vulnerability

- A real value reaching the AI provider in clear, when TokenVeil was installed as documented and the value is of a kind it claims to hide. Every such leak is a security problem, even when it comes from a gap in detection.
- A way around the sign-in, the roles, the per-person separation of conversations or the company contract.
- Data readable on disk, in logs, in backups or in error messages that should have been encrypted or masked.
- Keys, tokens or the master key exposed, guessable or kept longer than documented.
- A request that makes the server contact a place it must not (server-side request forgery), or run code it must not.
- A hole in the lockdown of the Claude Code and Codex clients (`docs/lockdown.md`) that lets a user remove the gateway.
- A flaw in a release: an image or a binary that does not match its checksum or provenance.

## What the project does not promise

- **No promise of zero leaks.** Detection is a set of rules and two small language models. They miss values, above all names written in lowercase, rare formats and languages that have no rules yet. The measured figures, and their limits, are in [docs/detection.md](docs/detection.md). TokenVeil lowers the risk of a leak, it does not remove it. Do not send data that the law forbids you to send.
- A value that the detection does not recognise, because its format is unusual, is a gap to improve, not a break of the product. If you can make the example up, use the "Leak or wrong masking" issue form. If you cannot, report it privately as above.
- Masking a harmless word (over-masking) is a bug, not a vulnerability.
- Attacks that need an administrator who already controls the server, or the machine of the person using it.
- The AI provider's own behaviour once it receives masked text.
