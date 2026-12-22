# Central key

The master key encrypts conversations, mappings, provider credentials and secrets in the database. By default it is generated in the data volume, next to the database.

What each choice protects:

| Key location | A copied database or backup | The whole volume is stolen | Root on the server |
|---|---|---|---|
| In the volume (default) | protected | **not protected** | not protected |
| Docker or Kubernetes secret, vault agent | protected | protected | not protected |

To keep the key elsewhere, create it, store it in your vault, and give it to the container as a secret:

```sh
openssl rand -base64 32 > master.key
sudo chown 10001 master.key && sudo chmod 400 master.key
```

```yaml
services:
  tokenveil:
    environment:
      TOKENVEIL_MASTER_KEY_FILE: /run/secrets/master_key
    secrets: [master_key]

secrets:
  master_key: { file: ./master.key }
```

With a vault, let its agent write the file in a memory-backed directory and mount that file instead. TokenVeil reads it once, at start.

To move an existing instance, copy `/data/master.key` to its new place, set the variable, restart, check with `docker compose exec tokenveil tokenveil doctor`, then remove `/data/master.key`.

A missing or wrong key stops the start with a clear error. It is never replaced silently.
