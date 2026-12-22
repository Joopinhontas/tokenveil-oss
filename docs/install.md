# Install TokenVeil

You need a machine with Docker and 2 GB of free memory at least, 3 GB recommended. Nothing has to be configured by hand.

Memory: the detection models take about 1.2 GB once loaded, and each large text being analysed adds a few hundred megabytes. Large analyses (128 KiB of new text or more, in a chat, a file or through the gateway) take turns: one for four processors, at most four at the same time. Beyond, a request waits up to a minute, then is refused with 503 and `Retry-After`, and nothing is sent. Change it with `heavy_analyses` and `heavy_analysis_bytes` ([Configuration](configuration.md)). A container limited below 2 GB is stopped by the kernel.

```sh
mkdir tokenveil && cd tokenveil
curl -fsSLO https://raw.githubusercontent.com/Joopinhontas/tokenveil-oss/master/docker-compose.yml
docker compose up -d
docker compose logs tokenveil      # shows the setup code
```

Open `http://<this machine>:8500`, enter the setup code, and follow the five steps: administrator account, AI provider, sign-in for employees, tools, final check.

That is all. The detection model is in the image, so only the connection to the AI provider needs a network.

**Save the master key now.** It was generated in the volume. Without it, a backup cannot be read:

```sh
docker compose cp tokenveil:/data/master.key ./master.key
```

Put that file in your password manager or your vault, then delete the copy.

## Your situation

| You have | Read |
|---|---|
| A reverse proxy already, or a certificate, or nothing yet for HTTPS | [HTTPS](install/https.md) |
| Active Directory or LDAP | [Directory](install/ldap.md) |
| Entra ID, Google, Okta, Keycloak, or another OpenID Connect provider | [Single sign-on](install/sso.md) |
| One AI contract for the whole company | [Company contract](install/company-contract.md) |
| No Internet access, and a model running inside | [Closed network](install/closed-network.md) |
| A vault, or a rule that keys stay away from data | [Central key](install/central-key.md) |

Backup, upgrade and diagnosis take one command each: [Operations](operations.md). Automated deployments can set everything from the environment or a file: [Configuration](configuration.md).

## Without Docker

The binary runs on any recent Linux with glibc 2.34 or later (Debian 12, Ubuntu 22.04, RHEL 9). Documents need `tesseract` with its `eng` and `fra` languages for scanned pages.

```sh
sudo install -m 755 tokenveil /usr/local/bin/
sudo install -m 644 deploy/tokenveil.service /etc/systemd/system/
sudo systemctl enable --now tokenveil
journalctl -u tokenveil            # shows the setup code
```

The service listens on `127.0.0.1:8500`, behind your reverse proxy. Set `TOKENVEIL_LISTEN=0.0.0.0:8500` in `/etc/tokenveil/tokenveil.env` to open it to the network.
