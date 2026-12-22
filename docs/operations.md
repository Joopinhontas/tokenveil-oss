# Operations

Commands are given for Docker. With the systemd service, drop `docker compose exec tokenveil` and run them as root with `systemd-run` (last section).

## Check

```sh
docker compose exec tokenveil tokenveil doctor
```

One line per check, with the fix when something is wrong. The output holds no sensitive value and can be sent to a colleague.

`directory_accounts` tells whether people who leave the company lose their access: see [LDAP and Active Directory](install/ldap.md#when-somebody-leaves).

For monitoring, `GET /healthz` says that the process answers, and `GET /readyz` that it can serve: database and detection model included.

## Back up

```sh
docker compose exec -T tokenveil tokenveil backup --output - > tokenveil-backup.tar.gz
```

The copy is consistent while the server runs. The whole instance is in this file, the memories of people included, except the master key: save the key once, somewhere else ([Central key](install/central-key.md)). With `--include-key`, the key goes in the file too, and the file then opens every conversation.

## Restore

In a directory holding `docker-compose.yml`:

```sh
docker compose stop tokenveil
docker compose run --rm -T tokenveil restore - < tokenveil-backup.tar.gz
docker compose up -d
```

On a new machine, put the key in place first, unless the backup holds it:

```sh
docker compose run --rm -T --entrypoint sh tokenveil -c 'umask 077 && cat > /data/master.key' < master.key
```

The restore checks the file, the database and the key before it changes anything. On an instance that already holds data it stops, unless you add `--replace`, which first keeps a copy of the present database in `/data/backups`.

## Upgrade

```sh
docker compose pull && docker compose up -d
```

When the database format changes, the server first copies the database to `/data/backups`, then migrates. A failed migration puts the copy back and stops with an error: start the previous image again, nothing is lost.

To go back to the previous version after a successful migration, set its image in `docker-compose.yml`, then restore the copy made before the upgrade. What was written since is lost:

```sh
docker compose stop tokenveil
docker compose run --rm --entrypoint ls tokenveil /data/backups
docker compose run --rm tokenveil restore --replace /data/backups/before-upgrade-<date>-v<n>.db
docker compose up -d
```

## Logs

`docker compose logs tokenveil`. Set `TOKENVEIL_LOG_FORMAT=json` for a collector. No level prints a real value, a credential or the content of a message.

## Stop

A stop lets running replies finish for up to eight seconds.

## Commands with the systemd service

The service runs under a temporary user, so the commands must join it:

```sh
sudo systemd-run --pipe --wait -p DynamicUser=yes -p User=tokenveil -p StateDirectory=tokenveil \
    -E TOKENVEIL_DATA_DIR=/var/lib/tokenveil tokenveil doctor
```
