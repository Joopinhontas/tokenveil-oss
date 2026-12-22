# Test image for the client suite. The clients themselves are mounted read-only at run time.
FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl git iproute2 nftables openssl procps python3 python3-zstandard ripgrep util-linux \
 && useradd --uid 1000 --create-home dev \
 && useradd --uid 1001 --create-home gateway
USER dev
WORKDIR /home/dev
