# Closed network

TokenVeil needs no Internet access. Detection, OCR and the interface are in the image. Only the AI provider is contacted, and it can be a model running inside.

## Bring the image in

On a machine with Internet access:

```sh
docker pull ghcr.io/joopinhontas/tokenveil:latest
docker save ghcr.io/joopinhontas/tokenveil:latest | gzip > tokenveil.tar.gz
```

Copy `tokenveil.tar.gz` and `docker-compose.yml`, then on the server:

```sh
docker load -i tokenveil.tar.gz
docker compose up -d
docker compose logs tokenveil      # shows the setup code
```

An upgrade is the same: load the new image, then `docker compose up -d`.

## Use a model running inside

Any server with the OpenAI chat interface works: vLLM, Ollama, LM Studio, llama.cpp. In the second step of the wizard, choose **Local model** and enter its address, for example `http://llm.example.lan:8000/v1`.

For an automated installation, the same thing in a file ([how to mount it](company-contract.md#without-a-click)):

```json
{"provider": "local", "base_url": "http://llm.example.lan:8000/v1", "name": "Internal model"}
```

When the model runs on the same machine, outside Docker, `localhost` means the container itself. Add this to the `tokenveil` service, and use `http://host.docker.internal:11434/v1`:

```yaml
    extra_hosts: ["host.docker.internal:host-gateway"]
```

The model must then listen on an address that containers can reach, not on 127.0.0.1 alone.

## Through a corporate proxy

When the provider is outside and only a proxy may go out:

```yaml
    environment:
      HTTPS_PROXY: http://proxy.example.lan:3128
      NO_PROXY: llm.example.lan,localhost
```

When the proxy opens TLS connections with its own authority, TokenVeil must trust that authority. Mount its certificate and name it:

```yaml
    environment:
      SSL_CERT_FILE: /run/secrets/authority
    secrets: [authority]

secrets:
  authority: { file: ./bundle.pem }
```

That file replaces the system list: it must hold every authority needed.
