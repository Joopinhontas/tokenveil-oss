# HTTPS

TokenVeil answers in plain HTTP on port 8500 by default. Passwords and real values travel on that connection: use HTTPS as soon as somebody connects from another machine.

## You already have a reverse proxy

Send the host name to port 8500. Two things matter: the original host and scheme, and no buffering, because replies are streamed.

Caddy:

```
ai.example.com {
    reverse_proxy 192.0.2.10:8500
}
```

nginx:

```nginx
server {
    listen 443 ssl;
    server_name ai.example.com;
    # ssl_certificate and ssl_certificate_key as usual

    client_max_body_size 50m;
    location / {
        proxy_pass http://192.0.2.10:8500;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $http_connection;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_buffering off;
        proxy_read_timeout 600s;
    }
}
```

TokenVeil believes what a proxy says about the visitor (`X-Forwarded-For`, `X-Forwarded-Proto`, `X-Forwarded-Host`) when the proxy is on the same machine or, with Docker, in a container of the same network. A proxy on another machine must be named, or TokenVeil sees plain HTTP and one single visitor:

```yaml
    environment:
      TOKENVEIL_TRUSTED_PROXIES: 192.0.2.20/32
```

Nobody else is believed: an employee who reaches port 8500 directly could otherwise write these headers himself and escape the limit on password guesses. With `network_mode: host`, Docker Desktop or rootless containers, every visitor seems to come from beside the container: set `TOKENVEIL_TRUSTED_PROXIES` to the address of the proxy there too.

When the proxy runs on the same machine, close the direct access by replacing the `ports` line of `docker-compose.yml` with `ports: ["127.0.0.1:8500:8500"]`.

## You have certificate files

```yaml
    environment:
      TOKENVEIL_TLS_CERT_FILE: /run/secrets/certificate
      TOKENVEIL_TLS_KEY_FILE: /run/secrets/certificate_key
    ports: ["443:8500"]
    secrets: [certificate, certificate_key]

secrets:
  certificate: { file: ./fullchain.pem }
  certificate_key: { file: ./privkey.pem }
```

The files must be readable by user 10001. Restart the container after each renewal: `docker compose restart tokenveil`.

## You have neither

On a machine whose ports 80 and 443 can be reached from the Internet under a public name, the `https` profile obtains and renews a certificate alone:

```sh
TOKENVEIL_DOMAIN=ai.example.com docker compose --profile https up -d
```
